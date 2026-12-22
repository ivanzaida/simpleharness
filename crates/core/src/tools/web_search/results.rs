//! What stands on the page of a search engine.
//!
//! Its classes and names change often, so a result is known by what it is: a heading that is a link, and the text beside it.

use std::iter;

use htmd::HtmlToMarkdown;
use htmd::node::{Node, NodeType};
use url::Url;

use crate::tools::web_fetch::markdown::nodes;

/// Of the text beside a result, in bytes.
const LONGEST_SUMMARY: usize = 500;
/// How many elements may be between a link and the heading around it.
const NEAR: usize = 4;

#[derive(Debug, PartialEq)]
pub struct Hit {
  pub title: String,
  pub address: Url,
  /// Where it leads, as the engine writes it, `docs.rs › tokio`. Only for a link that goes through the engine itself.
  pub place: Option<String>,
  pub summary: String,
}

/// The results on a page, in their order. `html` is that of a [`Snapshot`](crate::browser::Snapshot), and `search` the
/// address of the engine.
pub fn read(html: &str, search: &Url) -> Vec<Hit> {
  let Ok(tree) = HtmlToMarkdown::new().html_to_tree(html) else {
    return Vec::new();
  };
  let mut hits = Vec::<Hit>::new();
  for link in nodes(tree.root()).filter(|node| node.tag_name() == Some("a")) {
    let Some((link_to, title)) = address(&link).zip(heading_of(&link)) else {
      continue;
    };
    let around = around(&link, &title);
    let mut place = None;
    let address = if link_to.host() != search.host() {
      link_to.clone()
    } else if link_to.path() == search.path() {
      // Another search, not a result.
      continue;
    } else if let Some(to) = passes_on(&link_to) {
      to
    } else {
      // The engine's own pages are no results either, so a link through it has to say where it leads.
      // A site can be called like its host, so the fuller one of them counts.
      let places = lines(&around, |_| false).filter(|text| is_place(text));
      place = places.min_by_key(|text| !text.contains(['›', '/']));
      if place.is_none() {
        continue;
      }
      link_to.clone()
    };
    let named = one_line(lines(&title, |_| false));
    if named.is_empty() || hits.iter().any(|hit| hit.address == address) {
      continue;
    }
    // A link to somewhere else beside a result is a button, such as "Translate this page".
    let no_summary =
      |node: &Node| *node == link || *node == title || self::address(node).is_some_and(|other| other != link_to);
    let mut summary = one_line(lines(&around, no_summary).filter(|text| !is_place(text)));
    if summary.len() > LONGEST_SUMMARY {
      summary.truncate(summary.floor_char_boundary(LONGEST_SUMMARY));
      summary.push_str("...");
    }
    hits.push(Hit {
      title: named,
      address,
      place,
      summary: summary.trim_start_matches([' ', '·']).into(),
    });
  }
  hits
}

fn address(link: &Node) -> Option<Url> {
  Url::parse(&link.attr("href")?).ok()
}

/// Where a link through the engine leads, if it says so openly, as in `/url?q=https://docs.rs/`.
fn passes_on(link: &Url) -> Option<Url> {
  let named = link.query_pairs().filter_map(|(_, value)| Url::parse(&value).ok());
  let mut elsewhere = named.filter(|to| ["http", "https"].contains(&to.scheme()) && to.host() != link.host());
  elsewhere.next()
}

fn is_heading(node: &Node) -> bool {
  matches!(node.tag_name(), Some("h1" | "h2" | "h3" | "h4"))
}

/// In the link, or around it.
fn heading_of<'a>(link: &Node<'a>) -> Option<Node<'a>> {
  let around = iter::successors(link.parent(), Node::parent).take(NEAR);
  nodes(link.clone())
    .find(is_heading)
    .or_else(|| around.into_iter().find(is_heading))
}

/// The largest part of the page that has no heading but this one.
fn around<'a>(link: &Node<'a>, title: &Node<'a>) -> Node<'a> {
  let mut around = link.clone();
  while let Some(parent) = around.parent() {
    let page = matches!(parent.tag_name(), None | Some("html" | "body"));
    if page || nodes(parent.clone()).any(|node| is_heading(&node) && node != *title) {
      break;
    }
    around = parent;
  }
  around
}

/// What stands in a node, a line for each block of it, without what is in a node that is `left_out`.
fn lines<'a>(node: &Node<'a>, left_out: impl Fn(&Node<'a>) -> bool) -> impl Iterator<Item = String> {
  let mut lines = Vec::<(Option<Node>, String)>::new();
  for text in nodes(node.clone()).filter(|node| node.node_type() == NodeType::Text) {
    let mut way = iter::successors(
      Some(text.clone()),
      |part| if part == node { None } else { part.parent() },
    );
    if way.any(|part| left_out(&part)) {
      continue;
    }
    let block = iter::successors(text.parent(), Node::parent).find(|around| !is_inline(around));
    let text = text.text().map_or_else(String::new, |text| text.to_string());
    match lines.last_mut() {
      Some((before, line)) if *before == block => line.push_str(&text),
      _ => lines.push((block, text)),
    }
  }
  let lines = lines
    .into_iter()
    .map(|(_, line)| line.split_whitespace().collect::<Vec<_>>().join(" "));
  lines.filter(|line| !line.is_empty())
}

fn is_inline(node: &Node) -> bool {
  let inline = ["a", "b", "strong", "em", "i", "s", "del", "code"];
  node.tag_name().is_some_and(|tag| inline.contains(&tag))
}

fn one_line(lines: impl Iterator<Item = String>) -> String {
  lines.collect::<Vec<_>>().join(" ")
}

/// An address as engines write it: `https://docs.rs › tokio`, or without the first part.
fn is_place(text: &str) -> bool {
  let first = text.split([' ', '/', '›']).next().unwrap_or_default();
  let name = |part: &str| !part.is_empty() && part.chars().all(|letter| letter.is_alphanumeric() || letter == '-');
  let host = first.contains('.') && first.split('.').all(name);
  let rest = text[first.len()..].trim_start();
  let ends_there = rest.is_empty() || rest.starts_with(['›', '/']);
  text.starts_with("https://") || text.starts_with("http://") || (host && ends_there)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn search() -> Url {
    Url::parse("https://www.google.com/search?hl=en").unwrap()
  }

  /// Made with `snapshot.js` from the page that Google gave to a person's browser, and cut down. Its links through Google
  /// have other codes.
  #[test]
  fn web_results_of_google() {
    let page = include_str!("../../../tests/all/recordings/google-2026-12-22-results.html");
    let hits = read(page, &search());
    let titles: Vec<_> = hits.iter().map(|hit| hit.title.as_str()).collect();
    assert_eq!(
      titles,
      [
        "How to: Use Named Pipes for Network Interprocess ...",
        "Strange freezing behavior of unidirectional Windows ...",
        "windows: support custom completion port integrations #1047",
        "Named-Pipe — Rust network library / ...",
      ]
    );
    assert_eq!(
      hits[0].address.as_str(),
      "https://www.google.com/goto?url=CAESexample01"
    );
    let places: Vec<_> = hits.iter().map(|hit| hit.place.as_deref().unwrap()).collect();
    assert_eq!(places[0], "https://learn.microsoft.com › standard");
    assert_eq!(places[3], "https://lib.rs › Network programming");
    assert_eq!(
      hits[0].summary,
      "The following example demonstrates how to create a named pipe by using the NamedPipeServerStream class. In this \
       example, the server process creates four threads ..."
    );
    assert!(hits[1].summary.starts_with("5 Nov 2022 — This code spins inside"));
  }

  #[test]
  fn web_results_are_known_by_what_they_are() {
    let page = r#"<h1>Search</h1><a href="https://www.google.com/preferences"><h3>Settings</h3></a>
      <div><a href="https://www.google.com/search?q=other"><h3>Other search</h3></a></div>
      <div><h2><a href="https://docs.rs/tokio?a=1&amp;b=2">Tok<b>io</b></a></h2><p>docs.rs › tokio</p>
        <a href="https://docs.rs/tokio?a=1&amp;b=2">About pipes.</a> <a href="https://web.archive.org/x">Cached</a></div>
      <div><a href="https://www.google.com/url?sa=t&amp;q=https%3A%2F%2Flib.rs%2Fx%3Fy"><h3>Lib</h3></a><p>One.</p></div>
      <div><a href="https://docs.rs/tokio?a=1&amp;b=2"><h3>Tokio again</h3></a></div>
      <div><a href="https://a.b/"><h3><img src="https://a.b/c.png"></h3></a></div>
      <p><a href="https://a.b/without">without a heading</a></p>"#;
    let hit = |title: &str, address: &str, summary: &str| Hit {
      title: title.into(),
      address: Url::parse(address).unwrap(),
      place: None,
      summary: summary.into(),
    };
    assert_eq!(
      read(page, &search()),
      [
        hit("Tokio", "https://docs.rs/tokio?a=1&b=2", "About pipes."),
        hit("Lib", "https://lib.rs/x?y", "One."),
      ]
    );
    assert_eq!(read("<p>Nothing</p>", &search()), []);
    let long = format!(
      "<div><a href='https://a.b/'><h3>T</h3></a><p>{}</p></div>",
      "ж".repeat(1000)
    );
    assert_eq!(read(&long, &search())[0].summary.len(), LONGEST_SUMMARY + 3);
  }
}
