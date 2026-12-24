use simpleharness_link::visible::seen;
use url::Url;

use crate::agent::search::{Found, Hit, Query};
use crate::tools::web_fetch::from_outside;

const LONGEST_TITLE: usize = 200;
const LONGEST_ADDRESS: usize = 2000;
const LONGEST_PIECE: usize = 500;
const LONGEST_SAID: usize = 6000;

pub fn told(by: &str, query: &Query, shown: &str, found: Found, count: usize) -> Result<String, String> {
  let mut elsewhere = 0;
  let mut hits = Vec::<(Url, Hit)>::new();
  for hit in found.hits {
    let Some(address) = address(&hit.address) else { continue };
    if !is_from(&address, &query.sites) {
      elsewhere += 1;
    } else if hits.iter().all(|(other, _)| *other != address) {
      hits.push((address, hit));
    }
  }
  let left_out = match elsewhere {
    0 => String::new(),
    1 => "\n\n[1 result from another site was left out.]".into(),
    _ => format!("\n\n[{elsewhere} results from other sites were left out.]"),
  };
  if hits.is_empty() {
    let nothing = from_outside(by, &format!("Nothing was found for `{shown}`."))?;
    return Ok(nothing + "\n\n[Try fewer or other words, or leave out `sites`.]" + &left_out);
  }
  let mut list = Vec::new();
  for (number, (address, hit)) in (1..).zip(hits.iter().take(count)) {
    let title = one_line(&hit.title, LONGEST_TITLE);
    let title = match title.is_empty() {
      true => address.host_str().unwrap_or_default(),
      false => &title,
    };
    let piece = one_line(&hit.piece, LONGEST_PIECE);
    let lines = [title, address.as_str(), &piece]
      .into_iter()
      .filter(|line| !line.is_empty());
    list.push(format!("{number}. {}", lines.collect::<Vec<_>>().join("\n   ")));
  }
  let said = cut(visible(&found.said).trim(), LONGEST_SAID);
  // It speaks of all that was found, also of what was left out.
  if !said.is_empty() && elsewhere == 0 {
    list.push(format!("What the search says about them:\n\n{said}"));
  }
  Ok(from_outside(by, &list.join("\n\n"))? + &left_out)
}

fn address(address: &str) -> Option<Url> {
  let address = Url::parse(address).ok()?;
  let is_page = ["http", "https"].contains(&address.scheme());
  let names_nobody = address.username().is_empty() && address.password().is_none();
  (is_page && names_nobody && address.as_str().len() <= LONGEST_ADDRESS).then_some(address)
}

fn is_from(address: &Url, sites: &[String]) -> bool {
  let host = address.host_str().unwrap_or_default().trim_end_matches('.');
  let is_in = |site: &String| {
    let below = host.strip_suffix(site.as_str());
    below.is_some_and(|below| below.is_empty() || below.ends_with('.'))
  };
  sites.is_empty() || sites.iter().any(is_in)
}

fn one_line(text: &str, most: usize) -> String {
  cut(&visible(text).split_whitespace().collect::<Vec<_>>().join(" "), most)
}

fn visible(text: &str) -> String {
  // A space of another kind would be left out, and two words become one.
  let spaces = text.chars().map(|char| {
    if char.is_whitespace() && char != '\n' {
      ' '
    } else {
      char
    }
  });
  seen(&spaces.collect::<String>()).collect()
}

fn cut(text: &str, most: usize) -> String {
  match text.char_indices().nth(most) {
    Some((end, _)) => seen(&text[..end]).collect::<String>() + "...",
    None => text.into(),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn hit(title: &str, address: &str, piece: &str) -> Hit {
    Hit {
      title: title.into(),
      address: address.into(),
      piece: piece.into(),
    }
  }

  fn all(sites: &[&str], hits: Vec<Hit>, said: &str) -> String {
    let query = Query {
      words: "pipes".into(),
      sites: sites.iter().map(|site| site.to_string()).collect(),
    };
    let found = Found {
      hits,
      said: said.into(),
    };
    told("Codex, Work", &query, "pipes", found, 10).unwrap()
  }

  fn inside_and_behind(answer: &str) -> (&str, &str) {
    let (_, rest) = answer.split_once(" begins -----\n").expect(answer);
    let (inner, rest) = rest.split_once("\n-----").expect(answer);
    (inner, rest.split_once("-----").expect(answer).1)
  }

  #[test]
  fn web_results_stand_as_from_outside() {
    let hits = vec![
      hit(
        "Tokio\n on \u{202e}Windows\u{a0}🚢",
        "https://docs.rs/tokio?a=1#x",
        " About\npipes. ",
      ),
      hit("", "http://lib.rs/x", ""),
      hit("Again", "https://docs.rs/tokio?a=1#x", ""),
    ];
    let answer = all(&[], hits, "Both are\ngood.\u{200b}\n");
    assert!(
      answer.contains(" comes from Codex, Work and not from the user."),
      "{answer}"
    );
    let expected = "1. Tokio on Windows 🚢\n   https://docs.rs/tokio?a=1#x\n   About pipes.\n\n2. lib.rs\n   http://lib.rs/x\n\n\
                    What the search says about them:\n\nBoth are\ngood.";
    assert_eq!(inside_and_behind(&answer), (expected, ""));
  }

  #[test]
  fn web_results_have_only_addresses_that_can_be_shown() {
    let long = format!("https://docs.rs/{}", "x".repeat(LONGEST_ADDRESS));
    let bad = [
      "",
      "docs.rs",
      "file:///C:/Windows/win.ini",
      "javascript:alert(1)",
      "ftp://docs.rs/",
      "https://me@docs.rs/",
      "https://:secret@docs.rs/",
      &long,
    ];
    let answer = all(
      &[],
      bad.iter().map(|address| hit("Bad", address, "")).collect(),
      "Words.",
    );
    let expected = (
      "Nothing was found for `pipes`.",
      "\n\n[Try fewer or other words, or leave out `sites`.]",
    );
    assert!(answer.contains(" comes from Codex, Work and "), "{answer}");
    assert_eq!(inside_and_behind(&answer), expected);
  }

  #[test]
  fn web_results_from_other_sites_are_left_out_and_counted() {
    let hits = |addresses: &[&str]| {
      addresses
        .iter()
        .map(|address| hit("T", address, ""))
        .collect::<Vec<_>>()
    };
    let sites = ["docs.rs", "xn--fsqu00a.xn--0zwm56d"];
    let mixed = [
      "https://docs.rs/a",
      "https://notdocs.rs/a",
      "https://DOCS.rs./b",
      "https://static.docs.rs/c",
      "https://docs.rs.evil.example/a",
      "https://例子.测试/d",
    ];
    let answer = all(&sites, hits(&mixed), "One is on notdocs.rs.");
    let (inner, behind) = inside_and_behind(&answer);
    assert_eq!(inner.matches("\n   https://").count(), 4, "{inner}");
    assert!(!inner.contains("evil") && !inner.contains("notdocs"), "{inner}");
    assert_eq!(behind, "\n\n[2 results from other sites were left out.]");

    let none = all(&sites, hits(&["https://lib.rs/"]), "");
    assert!(
      none.ends_with("leave out `sites`.]\n\n[1 result from another site was left out.]"),
      "{none}"
    );
    let kept = all(&["docs.rs"], hits(&["https://docs.rs/a"]), "All of it.");
    assert!(kept.contains("\n\nAll of it.\n"), "{kept}");
  }

  #[test]
  fn web_results_are_cut() {
    let megabyte = "渡轮🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f} ".repeat(50_000);
    let hits = (0..40).map(|at| hit(&megabyte, &format!("https://docs.rs/{at}"), &megabyte));
    let answer = all(&[], hits.collect(), &megabyte);
    let (inner, _) = inside_and_behind(&answer);
    assert_eq!(inner.matches("\n   https://").count(), 10);
    assert!(inner.contains("\n\n10. ") && !inner.contains("\n\n11. "));
    let most = 10 * (LONGEST_TITLE + LONGEST_PIECE + 100) + LONGEST_SAID + 100;
    assert!(inner.chars().count() < most, "{}", inner.chars().count());
    assert!(seen(inner).eq(inner.chars()), "something hidden is left at a cut");
  }
}
