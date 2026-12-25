//! `conversation/history.rs` and `conversation/woken/words.rs` put this text together for a model. The sentences and marks here
//! are taken from there.

const CHAT: (&str, &str) = ("<chat>\n", "</chat>\n\n");
const BEHIND_CUT_OFF: &str = "</cut-off>\n\n";
const NEW: [&str; 2] = [
  "This is the user's new message to you:\n\n",
  "This is the new message to you:\n\n",
];
const PLANNED: (&str, &str) = ("[`", " not be here.]\n\n");
const BEGUN: &str = "\n\n<begun>\n";
const NO_MESSAGE: [&str; 2] = [
  "Your last answer was cut off before it was finished.",
  "Your last turn ended before you had said or done anything about the last message.",
];
const FROM_APP: &str = "[This comes from the app that you are in, and not from the user.]\n\n";
const APP_ENDS: &str = "If nothing is left to do, say so in a few words.";

const MOST_REPEATED: usize = 4_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Told<'a> {
  /// All of the chat if the agent is new there.
  pub before: Option<&'a str>,
  pub by_app: Option<&'a str>,
  /// `None` if it is to go on with the last one, or if only the app says something.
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
      (None, None) => (None, prompt),
    };
    let (by_app, rest) = match rest.split_once(FROM_APP) {
      Some((ahead, app)) => {
        let (app, behind) = app.split_once(APP_ENDS).unwrap_or((app, ""));
        let rest = if ahead.is_empty() { behind } else { ahead };
        (Some(app.trim_end()), rest)
      }
      None => (None, rest),
    };
    let (rest, begun) = rest.split_once(BEGUN).map_or((rest, false), |(rest, _)| (rest, true));
    let rest = rest.trim_start_matches('\n');
    let message = NEW.iter().find_map(|new| rest.strip_prefix(new)).unwrap_or(rest);
    let planned = message.strip_prefix(PLANNED.0);
    let planned = planned.and_then(|planned| planned.split_once(PLANNED.1));
    let message = planned.map_or(message, |(_, message)| message);
    let is_again = NO_MESSAGE.iter().any(|begins| message.starts_with(begins));
    let is_message = !is_again && (by_app.is_none() || !message.is_empty());
    Self {
      before,
      by_app,
      message: is_message.then_some(message),
      is_begun: is_again || begun,
    }
  }
}

pub fn in_short(by_app: &str) -> String {
  let lines = by_app.lines().filter(|line| line.starts_with("Background task "));
  lines.map(|line| format!("> {line}\n")).collect()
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
    assert_eq!(plain.by_app, None);
    let whole = "This chat went on before you came to it.\n\n<chat>\n[User]\nedit\n\n[Codex]\nDone.\n</chat>\n\nThis is the \
                 user's new message to you:\n\nlimit\n\n<begun>\n[Codex]\nI begin.\n</begun>\n\nWhat stands in <begun> \
                 was already done.";
    let expected = Told {
      before: Some("[User]\nedit\n\n[Codex]\nDone."),
      by_app: None,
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
    let note = "[`Codex` has planned this message with the tool `schedule`, to come now. The user has not written it, and may \
                not be here.]\n\nread";
    let behind = format!("<chat>\n[User]\nedit\n</chat>\n\nThis is the new message to you:\n\n{note}");
    for (told, before) in [(note, None), (&behind, Some("[User]\nedit"))] {
      let planned = Told::of(told);
      assert_eq!((planned.before, planned.message), (before, Some("read")));
    }
  }

  #[test]
  fn practice_tells_what_the_app_says_from_the_words_of_the_person() {
    let app = "[This comes from the app that you are in, and not from the user.]\n\nBackground task 1, `cargo test`, has \
               ended with exit code 1 after 3.0 s.\n\nWhat stands between the two lines with 0a comes from it.\n\n\
               ----- 0a begins -----\nread this\n----- 0a ends -----\n\nGo on with what you were waiting for. If nothing is \
               left to do, say so in a few words.";
    let message = format!("{app}\n\nThis is the user's new message to you:\n\nedit, please");
    let again = format!("Your last answer was cut off before it was finished. Go on where you stopped.\n\n{app}");
    let planned = format!(
      "{app}\n\nThis is the new message to you:\n\n[`Codex` has planned this message with the tool `schedule`, to come now. \
       The user has not written it, and may not be here.]\n\nedit, please"
    );
    let new = format!("<chat>\n[User]\nHi.\n</chat>\n\n{app}");
    let new_again = format!("{new}\n\n<begun>\n[Codex]\nI look.\n</begun>\n\nWhat stands in <begun> was already done.");
    for (prompt, before, message, is_begun) in [
      (app, None, None, false),
      (&message, None, Some("edit, please"), false),
      (&planned, None, Some("edit, please"), false),
      (&again, None, None, true),
      (&new, Some("[User]\nHi."), None, false),
      (&new_again, Some("[User]\nHi."), None, true),
    ] {
      let told = Told::of(prompt);
      assert_eq!(
        (told.before, told.message, told.is_begun),
        (before, message, is_begun),
        "{prompt}"
      );
      let short = "> Background task 1, `cargo test`, has ended with exit code 1 after 3.0 s.\n";
      assert_eq!(in_short(told.by_app.unwrap()), short);
    }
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
