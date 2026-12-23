//! What a page shows as Markdown, without its menus and other clutter where that can be told.

use std::iter;

use htmd::element_handler::{Context, HandlerResult, Handlers};
use htmd::node::{Node, NodeType, Tree};
use htmd::options::{BulletListMarker, HrStyle, NestingDepthLimit, Options};
use htmd::{Element, HtmlToMarkdown};

/// htmd 0.8.1 calls itself for each element in another. Without this a page would end the whole runner: a debug build has
/// used up its 2 MB of stack before 500. What the browser gives us stays below this, and nothing of it is lost.
const DEEPEST: usize = 100;
/// A main part with less text than this, and less than a quarter of all, is not taken for one.
const SOME_TEXT: usize = 200;

/// What a menu, a bar at the top or the bottom, or a question that lies over the page call themselves.
const CLUTTER: [&str; 7] = [
  "navigation",
  "banner",
  "contentinfo",
  "complementary",
  "search",
  "dialog",
  "alertdialog",
];

pub fn markdown(html: &str) -> String {
  let Ok(tree) = converter(Keep::All).html_to_tree(html) else {
    return String::new();
  };
  let whole = |keep| converter(keep).convert(&tree).unwrap_or_default();
  if let Some(main) = main_part(&tree) {
    return tidy(&converter(Keep::Main).convert(&main).unwrap_or_default());
  }
  let read = tidy(&whole(Keep::Content));
  // Sites that name nothing rightly put everything into one of those.
  if read.len() < SOME_TEXT {
    tidy(&whole(Keep::All))
  } else {
    read
  }
}

/// How much is left out.
#[derive(Clone, Copy, PartialEq)]
enum Keep {
  All,
  /// Of a whole page: no menus, bars and questions.
  Content,
  /// Of its main part: that has a header and asides of its own.
  Main,
}

fn converter(keep: Keep) -> HtmlToMarkdown {
  let options = Options {
    bullet_list_marker: BulletListMarker::Dash,
    ul_bullet_spacing: 1,
    ol_number_spacing: 1,
    hr_style: HrStyle::Dashes,
    // Room between columns is read, and paid for, like everything else.
    pad_table_cells: false,
    nesting_depth_limit: NestingDepthLimit::Omit(DEEPEST),
    ..Options::default()
  };
  let named = vec!["nav", "header", "footer", "aside", "div", "section", "main", "article"];
  HtmlToMarkdown::builder()
    .options(options)
    .add_handler(
      named,
      move |handlers: &dyn Handlers, element: &Element| -> Option<HandlerResult> {
        if is_clutter(element.node, keep) {
          None
        } else {
          handlers.fallback(element)
        }
      },
    )
    .add_handler(vec!["a"], link)
    .add_handler(vec!["img"], picture)
    .build()
}

/// htmd's own writes `&` in an address as `\&`, and a model takes the address from here to call it.
fn link(handlers: &dyn Handlers, element: &Element) -> Option<HandlerResult> {
  let address = attribute(element, "href");
  let shown = handlers.walk_children_content(element.node, Context::BLOCK);
  // Around a whole card with a heading and a text. A link is one line.
  let lines = shown
    .lines()
    .map(|line| line.trim().trim_start_matches('#').trim_start());
  let shown = lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
  Some(
    if shown.is_empty() {
      shown
    } else {
      format!("[{shown}]({})", in_brackets(&address))
    }
    .into(),
  )
}

fn picture(_: &dyn Handlers, element: &Element) -> Option<HandlerResult> {
  let shows = attribute(element, "alt").replace(['[', ']', '\n'], " ");
  Some(format!("![{shows}]({})", in_brackets(&attribute(element, "src"))).into())
}

fn attribute(element: &Element, name: &str) -> String {
  element
    .node
    .attr(name)
    .map_or_else(String::new, |value| value.to_string())
}

/// The snapshot gives whole addresses, in which everything else that would end one is already written as a number.
fn in_brackets(address: &str) -> String {
  address.replace('(', "%28").replace(')', "%29")
}

fn is_clutter(node: &Node, keep: Keep) -> bool {
  let tag = node.tag_name().unwrap_or_default();
  let role = node.attr("role");
  let role = role.as_deref().unwrap_or_default();
  match keep {
    Keep::All => false,
    Keep::Main => tag == "nav" || ["navigation", "search", "dialog", "alertdialog"].contains(&role),
    Keep::Content => {
      let bar = ["header", "footer", "aside"].contains(&tag);
      tag == "nav" || CLUTTER.contains(&role) || (bar && !in_article(node))
    }
  }
}

fn in_article(node: &Node) -> bool {
  let around = iter::successors(node.parent(), Node::parent);
  around.take(DEEPEST).any(|node| node.tag_name() == Some("article"))
}

/// The part that the page itself calls its main one, or its only long article.
fn main_part(tree: &Tree) -> Option<Node<'_>> {
  let all = letters(&tree.root());
  let enough = |found: &(usize, Node)| found.0 >= SOME_TEXT || found.0 * 4 >= all;
  let largest = |is: fn(&Node) -> bool| {
    let found = nodes(tree.root()).filter(is).map(|node| (letters(&node), node));
    found.max_by_key(|(letters, _)| *letters)
  };
  let main = largest(|node| node.tag_name() == Some("main") || node.attr("role").as_deref() == Some("main"));
  let article = || largest(|node| node.tag_name() == Some("article")).filter(|found| found.0 * 2 >= all);
  let found = main.filter(|found| found.0 > 0 && enough(found)).or_else(article);
  found.map(|(_, node)| node)
}

fn letters(node: &Node) -> usize {
  let texts = nodes(node.clone()).filter(|node| node.node_type() == NodeType::Text);
  texts.map(|text| text.text().map_or(0, |text| text.trim().len())).sum()
}

/// A node and everything in it, in the order of the page.
pub fn nodes(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
  let end = root.clone();
  iter::successors(Some(root), move |node| {
    if let Some(child) = node.first_child() {
      return Some(child);
    }
    let mut node = node.clone();
    while node != end {
      if let Some(next) = node.next_sibling() {
        return Some(next);
      }
      node = node.parent()?;
    }
    None
  })
}

/// No spaces at the end of lines and at most one empty line in a row, except in code.
fn tidy(markdown: &str) -> String {
  let mut tidied = String::with_capacity(markdown.len());
  let mut code = None;
  let mut empty = true;
  for line in markdown.lines() {
    let begin = line.trim_start();
    let fence = begin.bytes().take_while(|byte| *byte == b'`').count();
    match code {
      Some(length) if fence >= length && begin.trim_end().len() == fence => code = None,
      None if fence >= 3 => code = Some(fence),
      _ => {}
    }
    // Two spaces end a line within a paragraph. More say nothing.
    let kept = line.trim_end();
    if kept.is_empty() && empty && code.is_none() {
      continue;
    }
    empty = kept.is_empty();
    tidied.push_str(kept);
    if line.ends_with("  ") && !empty && code.is_none() {
      tidied.push_str("  ");
    }
    tidied.push('\n');
  }
  tidied.truncate(tidied.trim_end().len());
  tidied
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn web_markdown_keeps_what_a_page_is_made_of() {
    let html = r#"<h1>Pipes</h1><p>A <strong>named</strong> pipe, see <a href="https://a.b/c">here</a>.</p>
      <ul><li>one</li><li>two</li></ul><ol start="3"><li>three</li></ol>
      <pre><code class="language-rust">fn main() {
    let a = 1 &lt; 2;


}
</code></pre>
      <table><thead><tr><th>Name</th><th>Size</th></tr></thead><tbody><tr><td>a</td><td>1 | 2</td></tr></tbody></table>
      <table><thead><tr><th></th><th></th></tr></thead><tbody><tr><td>no</td><td>head</td></tr></tbody></table>
      <blockquote>said</blockquote><img src="https://a.b/p.png" alt="A pipe">"#;
    let expected = "# Pipes\n\nA **named** pipe, see [here](https://a.b/c).\n\n- one\n- two\n\n3. three\n\n\
      ```rust\nfn main() {\n    let a = 1 < 2;\n\n\n}\n```\n\n\
      | Name | Size |\n| - | - |\n| a | 1 \\| 2 |\n\n|   |   |\n| - | - |\n| no | head |\n\n> said\n\n![A pipe](https://a.b/p.png)";
    assert_eq!(markdown(html), expected);
  }

  #[test]
  fn web_markdown_leaves_out_menus_and_bars() {
    let long = "What this page is about. ".repeat(12);
    let bars = "<header>Logo</header><nav>Home</nav><div role=\"dialog\">We value your privacy</div>";
    let read = markdown(&format!(
      "{bars}<main><header><h1>T</h1></header><nav>On this page</nav><p>{long}</p></main><footer>Imprint</footer>"
    ));
    assert_eq!(read, format!("# T\n\n{}", long.trim()));
    let read = markdown(&format!(
      "{bars}<div><p>{long}</p></div><aside>Also read</aside><footer>Imprint</footer>"
    ));
    assert_eq!(read, long.trim());
    let read = markdown(&format!(
      "{bars}<p>Teaser</p><article><header><h2>T</h2></header><p>{long}</p></article>"
    ));
    assert_eq!(read, format!("## T\n\n{}", long.trim()));
    // A page that is all menu is better than none.
    assert_eq!(markdown("<nav><p>Home</p><p>Docs</p></nav>"), "Home\n\nDocs");
    assert_eq!(markdown(""), "");
  }

  #[test]
  fn web_markdown_gives_addresses_that_can_be_called() {
    let html = r#"<p>See <a href="https://a.b/c_(d)?e=1&amp;f_g=*">c_d &amp; <b>e</b></a>, <a href="https://a.b/"></a>end.</p>
      <a href="https://a.b/card"><h3>Title</h3><p>What it is.</p></a>
      <h2><a href="https://a.b/h">Head</a></h2><p><a href="https://a.b/i"><img src="https://a.b/i.png?a&amp;b" alt="An i"></a></p>"#;
    let expected = "See [c\\_d \\& **e**](https://a.b/c_%28d%29?e=1&f_g=*), end.\n\n\
      [Title What it is.](https://a.b/card)\n\n## [Head](https://a.b/h)\n\n\
      [![An i](https://a.b/i.png?a&b)](https://a.b/i)";
    assert_eq!(markdown(html), expected);
  }

  #[test]
  fn web_markdown_survives_deep_pages() {
    for tag in ["div", "b", "blockquote", "ul", "section"] {
      let html = format!("<p>before</p>{}deep", format!("<{tag}>").repeat(3000));
      assert!(markdown(&html).starts_with("before"), "{tag}");
    }
  }
}
