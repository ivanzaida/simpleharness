//! `conversation/history.rs` puts this text together for a model. The sentences and marks here are taken from there.

const CHAT: (&str, &str) = ("<chat>\n", "</chat>\n\nThis is the user's new message to you:\n\n");
const BEHIND_CUT_OFF: &str = "</cut-off>\n\nThis is the user's new message to you:\n\n";
const BEGUN: &str = "\n\n<begun>\n";
const NO_MESSAGE: [&str; 2] = [
  "Your last answer was cut off before it was finished.",
  "Your last turn ended before you had said or done anything about the user's last message.",
];

const MOST_REPEATED: usize = 4_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Told<'a> {
  /// All of the chat if the agent is new there.
  pub before: Option<&'a str>,
  /// `None` if it is to go on with the last one.
  pub message: Option<&'a str>,
  /// Also if it was another agent that began.
  pub is_begun: bool,
}

impl<'a> Told<'a> {
  pub fn of(prompt: &'a str) -> Self {
    let chat = prompt.split_once(CHAT.0);
    let chat = chat.and_then(|(_, chat)| chat.split_once(CHAT.1));
    let (before, rest) = match (chat, prompt.split_once(BEHIND_CUT_OFF)) {
      (Some((before, rest)), _) => (Some(before.trim_end()), rest),
      (None, Some((_, rest))) => (None, rest),
      (None, None) if NO_MESSAGE.iter().any(|begins| prompt.starts_with(begins)) => {
        return Self {
          before: None,
          message: None,
          is_begun: true,
        };
      }
      (None, None) => (None, prompt),
    };
    let begun = rest.split_once(BEGUN);
    Self {
      before,
      message: Some(begun.map_or(rest, |(message, _)| message)),
      is_begun: begun.is_some(),
    }
  }
}

/// `Read,` is `read`.
pub fn first_word(message: &str) -> String {
  let word = message.split_whitespace().next().unwrap_or_default();
  word
    .trim_matches(|letter: char| !letter.is_alphanumeric())
    .to_lowercase()
}

/// As a quotation, so that it cannot be taken for what the agent says itself.
pub fn repeated(before: &str) -> String {
  let count = before.chars().count();
  let part = |from: usize, letters: usize| before.chars().skip(from).take(letters).collect::<String>();
  let half = MOST_REPEATED / 2;
  let text = match count > MOST_REPEATED {
    true => format!(
      "{}\n\n(I know {} more letters that I leave out here.)\n\n{}",
      part(0, half),
      count - 2 * half,
      part(count - half, half)
    ),
    false => before.into(),
  };
  let lines = text.lines().map(|line| format!("> {line}").trim_end().to_owned());
  lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn practice_finds_the_message_in_what_it_is_told() {
    let plain = Told::of("read\nand more");
    assert_eq!(
      (plain.before, plain.message, plain.is_begun),
      (None, Some("read\nand more"), false)
    );
    let whole = "This chat went on before you came to it.\n\n<chat>\n[User]\nedit\n\n[Codex]\nDone.\n</chat>\n\nThis is the \
                 user's new message to you:\n\nlimit\n\n<begun>\n[Codex]\nI begin.\n</begun>\n\nWhat stands in <begun> \
                 was already done.";
    let expected = Told {
      before: Some("[User]\nedit\n\n[Codex]\nDone."),
      message: Some("limit"),
      is_begun: true,
    };
    assert_eq!(Told::of(whole), expected);
    let cut_off = Told::of("Your last answer was cut off before it was finished. Go on where you stopped.");
    assert_eq!((cut_off.message, cut_off.is_begun), (None, true));
    let new = "Your last answer was cut off before it was finished. Here is the last of it.\n\n<cut-off>\n[User]\nAnd \
               b.\n</cut-off>\n\nThis is the user's new message to you:\n\nread";
    let new = Told::of(new);
    assert_eq!((new.before, new.message, new.is_begun), (None, Some("read"), false));
  }

  #[test]
  fn practice_takes_the_first_word_as_somebody_writes_it() {
    for (message, word) in [("Read, please", "read"), ("\n  `plan`", "plan"), ("", ""), ("?!", "")] {
      assert_eq!(first_word(message), word);
    }
  }

  #[test]
  fn practice_repeats_a_long_chat_by_its_ends() {
    assert_eq!(repeated("[User]\n\nHi"), "> [User]\n>\n> Hi");
    let long = format!("begin{}end", "ü".repeat(MOST_REPEATED));
    let repeated = repeated(&long);
    assert!(repeated.starts_with("> begin") && repeated.ends_with("end"));
    assert!(repeated.contains("I know 8 more letters"), "{repeated}");
  }
}
