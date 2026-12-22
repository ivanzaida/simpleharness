//! The output of a program as it would stand in a terminal once it is over.

/// Without colours and other codes. Of a line that was written over again and again, like a progress bar, the last
/// state is left.
pub fn clean(text: &str) -> String {
  let mut clean = String::with_capacity(text.len());
  // Where the current line begins, and whether the next character goes there.
  let mut line = 0;
  let mut back = false;
  let mut rest = text.chars();
  while let Some(next) = rest.next() {
    match next {
      '\n' => {
        clean.push('\n');
        line = clean.len();
        back = false;
      }
      '\r' => back = true,
      '\u{8}' => {
        if clean.len() > line {
          clean.pop();
        }
      }
      '\u{1b}' => rest = after_code(rest),
      _ if next.is_control() && next != '\t' => {}
      _ => {
        if back {
          clean.truncate(line);
          back = false;
        }
        clean.push(next);
      }
    }
  }
  clean
}

/// What follows a code that began with an escape character.
fn after_code(mut rest: std::str::Chars) -> std::str::Chars {
  let whole = rest.clone();
  match rest.next() {
    // Colours, moving the cursor and the like: numbers, and a letter at the end.
    Some('[') => {
      rest.find(|next| !(' '..='?').contains(next));
      rest
    }
    // A title or a link: a text that ends with a bell or with an escape character and `\`. A lost end takes no more
    // than the line with it.
    Some(']' | 'P' | 'X' | '^' | '_') => {
      let text = rest.as_str();
      match text.find(['\u{7}', '\u{1b}', '\n']) {
        Some(end) if text[end..].starts_with('\n') => text[end..].chars(),
        Some(end) if text[end..].starts_with("\u{1b}\\") => text[end + 2..].chars(),
        Some(end) => text[end + 1..].chars(),
        None => "".chars(),
      }
    }
    Some(' '..='/') => {
      rest.find(|next| !(' '..='/').contains(next));
      rest
    }
    Some('0'..='~') => rest,
    _ => whole,
  }
}

#[cfg(test)]
mod tests {
  use super::clean;

  #[test]
  fn commands_are_shown_without_the_codes_of_a_terminal() {
    for (written, stands) in [
      ("\u{1b}[1;32m   Compiling\u{1b}[0m a\r\n", "   Compiling a\n"),
      ("\u{1b}[38;2;1;2;3mx\u{1b}[?25l\u{1b}[2Ky", "xy"),
      ("\u{1b}]0;a title\u{7}x", "x"),
      ("\u{1b}]8;;http://a\u{1b}\\link\u{1b}]8;;\u{1b}\\!", "link!"),
      ("\u{1b}]0;no end\nnext", "\nnext"),
      ("\u{1b}(Bx\u{1b}=y\u{1b}7z", "xyz"),
      ("cut \u{1b}[3", "cut "),
      ("cut \u{1b}", "cut "),
      ("10%\r50%\r100%\ndone", "100%\ndone"),
      ("10%\r\u{1b}[K50%\r", "50%"),
      ("one\r\r\ntwo", "one\ntwo"),
      ("ab\u{8}c\u{8}\u{8}\u{8}\u{8}d", "d"),
      ("a\tb\u{0}\u{7}\u{9b}c", "a\tbc"),
      ("ü€😀", "ü€😀"),
    ] {
      assert_eq!(clean(written), stands, "{written:?}");
    }
  }
}
