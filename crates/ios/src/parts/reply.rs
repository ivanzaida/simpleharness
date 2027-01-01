use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_ui::reply::{OnPress, Pressed, Reply as Written};

use super::ALL;
use super::code::code_card;

const FENCE: usize = 3;

/// What an agent has written, in Markdown. Its code stands in cards of the phone.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
  pub id: String,
  pub text: Arc<str>,
  pub grows: bool,
}

pub struct ReplyText {
  on_press: OnPress,
}

impl Component for ReplyText {
  type Props = Reply;

  fn create(ctx: &mut Ctx) -> Self {
    let app = ctx.app_ref().clone();
    Self {
      on_press: Arc::new(move |pressed| {
        // A file is one of the computer.
        let (Pressed::Page(page) | Pressed::PageBeside(page)) = pressed else {
          return;
        };
        if let Err(error) = app.open_url(page.as_str()) {
          tracing::warn!(%error, "a page can't be opened");
        }
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Reply { id, text, grows } = ctx.props::<Reply>().clone();
    let pieces = pieces(&text);
    let last = pieces.len().saturating_sub(1);
    let drawn = pieces.into_iter().enumerate().map(|(number, piece)| {
      let id = format!("{id}-{number}");
      match piece {
        Piece::Text(text) => Written {
          id: id.into(),
          text: text.into(),
          grows: grows && number == last,
          on_press: self.on_press.clone(),
        }
        .into(),
        Piece::Code { language, code } => code_card(ctx, &id, language, code),
      }
    });
    let drawn: Vec<Element> = drawn.collect();
    Column::new().width(ALL).spacing(12.0).with_children(drawn)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece<'a> {
  Text(&'a str),
  Code { language: &'a str, code: &'a str },
}

/// Only code that is indented by nothing is cut out: any other can belong to a list.
fn pieces(text: &str) -> Vec<Piece<'_>> {
  let mut pieces = Vec::new();
  let (mut text_begins, mut at) = (0, 0);
  let mut open: Option<(&str, &str, usize)> = None;
  for line in text.split_inclusive('\n') {
    let (begins, ends) = (at, at + line.len());
    at = ends;
    match open {
      None => {
        if let Some((fence, language)) = opens(line) {
          pieces.push(Piece::Text(&text[text_begins..begins]));
          open = Some((fence, language, ends));
        }
      }
      Some((fence, language, code_begins)) if closes(line, fence) => {
        let code = &text[code_begins..begins];
        pieces.push(Piece::Code { language, code });
        (open, text_begins) = (None, ends);
      }
      Some(_) => {}
    }
  }
  pieces.push(match open {
    Some((_, language, begins)) => Piece::Code {
      language,
      code: &text[begins..],
    },
    None => Piece::Text(&text[text_begins..]),
  });
  pieces.retain(|piece| !matches!(piece, Piece::Text(text) if text.trim().is_empty()));
  for piece in &mut pieces {
    if let Piece::Code { code, .. } = piece {
      *code = code.trim_end_matches(['\n', '\r']);
    }
  }
  pieces
}

fn opens(line: &str) -> Option<(&str, &str)> {
  let mark = line.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
  let rest = line.trim_start_matches(mark);
  let long = line.len() - rest.len();
  let says = rest.trim();
  // With another one in it, it is a word of code within a line.
  let is_one = long >= FENCE && !(mark == '`' && says.contains('`'));
  is_one.then(|| (&line[..long], says.split_whitespace().next().unwrap_or_default()))
}

fn closes(line: &str, fence: &str) -> bool {
  let line = line.trim();
  line.starts_with(fence) && line.trim_start_matches(&fence[..1]).is_empty()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn code_is_cut_out_of_a_reply() {
    let text = "Run this:\n\n```sh\ncargo test\n\n```\nThen `it` works.\n~~~~\n~~~\n~~~~\n";
    let all = [
      Piece::Text("Run this:\n\n"),
      Piece::Code {
        language: "sh",
        code: "cargo test",
      },
      Piece::Text("Then `it` works.\n"),
      Piece::Code {
        language: "",
        code: "~~~",
      },
    ];
    assert_eq!(pieces(text), all);
  }

  #[test]
  fn code_that_is_not_over_yet_is_code() {
    let code = |code| vec![Piece::Code { language: "rust", code }];
    assert_eq!(pieces("```rust"), code(""));
    assert_eq!(pieces("```rust\nfn main() {"), code("fn main() {"));
  }

  #[test]
  fn code_in_a_list_or_a_line_stays_where_it_is() {
    for text in ["- one:\n  ```\n  a\n  ```\n", "```a``` and ```b```\n", "``\n"] {
      assert_eq!(pieces(text), [Piece::Text(text)]);
    }
  }
}
