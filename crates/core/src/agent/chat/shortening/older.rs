use std::borrow::Cow;
use std::collections::HashMap;
use std::iter;

use super::room::{Room, TokensPerByte, Weight};
use crate::agent::chat::message::{Message, UNANSWERED, shown};
use crate::tools::Image;

/// What is cut first is worth least to the summary.
const MOST_OF_TOOLS_AND_OF_OTHERS: [(usize, usize); 8] = [
  (usize::MAX, usize::MAX),
  (20_000, usize::MAX),
  (4_000, usize::MAX),
  (1_000, usize::MAX),
  (1_000, 20_000),
  (1_000, 8_000),
  (300, 3_000),
  (100, 1_000),
];
const LONGEST_REPEATED: usize = 4_000;
/// What is refused even so is not refused for its length.
const LEAST_TOLD: usize = 4_000;

pub fn weight(messages: &[Message], sees: bool) -> Weight {
  messages.iter().map(|message| message.weight(sees)).sum()
}

/// At least the last message is in it, and never an answer without its call.
pub fn begin_of_newest(messages: &[Message], sees: bool, scale: TokensPerByte, most: u64) -> usize {
  let mut begins = messages.len();
  let mut tokens = 0;
  for (place, message) in messages.iter().enumerate().rev() {
    tokens += scale.tokens(message.weight(sees));
    let is_enough = begins < messages.len() && tokens > most;
    if is_enough || matches!(message, Message::Summary { .. }) {
      break;
    }
    if !matches!(message, Message::Tool { .. }) {
      begins = place;
    }
  }
  begins
}

/// `None` if the newest messages have one, for what is worked on is mostly the last.
pub fn last_said(older: &[Message], newest: &[Message], most: usize) -> Option<String> {
  if newest.iter().any(|message| matches!(message, Message::Person { .. })) {
    return None;
  }
  let said = older.iter().rev().find_map(|message| match message {
    Message::Person { text, .. } => Some(Some(text)),
    Message::Summary { last_said, .. } => Some(last_said.as_ref()),
    // It can have newer words of the person among those of others.
    Message::Told { .. } => Some(None),
    _ => None,
  });
  let said = said.flatten().filter(|said| !said.trim().is_empty());
  said.map(|said| cut(said, most.min(LONGEST_REPEATED), "").into_owned())
}

const HEADINGS: &str = prompt!("shortening/headings");

/// `None` if nothing can be told in so little room.
pub fn question(older: &[Message], most: usize, room: Room, code: &str) -> Option<String> {
  let told = told(older, most, code)?;
  let has_summary = older.iter().any(|message| matches!(message, Message::Summary { .. }));
  let before = match has_summary {
    true => format!(" {}", prompt!("shortening/begins-with-summary")),
    false => String::new(),
  };
  let has_told = older.iter().any(|message| matches!(message, Message::Told { .. }));
  let but = match has_told {
    true => format!(" {}", prompt!("shortening/told-before", code)),
    false => String::new(),
  };
  let words = room.words();
  Some(prompt!(
    "shortening/request",
    code,
    but,
    before,
    told,
    headings = HEADINGS,
    words
  ))
}

pub fn cut<'a>(text: &'a str, most: usize, why: &str) -> Cow<'a, str> {
  if text.len() <= most {
    return text.into();
  }
  let begin = text.floor_char_boundary(most * 3 / 4);
  let end = text.ceil_char_boundary(text.len() - most / 4);
  let count = text[begin..end].chars().count();
  format!(
    "{}\n[... {count} characters are left out here{why} ...]\n{}",
    &text[..begin],
    &text[end..]
  )
  .into()
}

fn told(older: &[Message], most: usize, code: &str) -> Option<String> {
  if most < LEAST_TOLD {
    return None;
  }
  let calls = older.iter().filter_map(|message| match message {
    Message::Model { calls, .. } => Some(calls),
    _ => None,
  });
  let tools = calls.flatten().map(|call| (&*call.id, &*call.tool)).collect();
  let mut text = String::new();
  for (of_tools, of_others) in MOST_OF_TOOLS_AND_OF_OTHERS {
    text = older
      .iter()
      .map(|message| part(message, &tools, of_tools, of_others, code))
      .collect();
    text.truncate(text.trim_end().len());
    if text.len() <= most {
      return Some(text);
    }
  }
  Some(cut(&text, most, "").into_owned())
}

fn part(message: &Message, tools: &HashMap<&str, &str>, of_tools: usize, of_others: usize, code: &str) -> String {
  let mut told = String::new();
  let mut add = |who: &str, text: &str, images: &[Image], most: usize| {
    let text = cut(text.trim(), most, "");
    let pictures = images
      .iter()
      .map(|image| format!("(a picture, {}, that you do not get here)", image.media_type));
    let parts: Vec<_> = iter::once(text.into_owned()).chain(pictures).collect();
    let parts = parts.join("\n");
    if !parts.is_empty() {
      told += &format!("[{code} {who}]\n{}\n\n", parts.trim_start());
    }
  };
  match message {
    Message::Summary { text, last_said } => {
      add("Your summary of what came before", text, &[], usize::MAX);
      add("User", last_said.as_deref().unwrap_or_default(), &[], of_others);
    }
    Message::Person { text, images } => add("User", text, images, of_others),
    Message::Told { text, images } => add("Told", text, images, of_others),
    Message::App { text } => add("The app", text, &[], of_others),
    Message::Model {
      text, reasoning, calls, ..
    } => {
      add(
        "You, to yourself",
        reasoning.as_deref().unwrap_or_default(),
        &[],
        of_tools,
      );
      add("You", text, &[], of_others);
      for call in calls {
        add(&format!("You called {}", call.tool), &call.arguments, &[], of_tools);
      }
    }
    Message::Tool {
      call,
      text,
      images,
      omitted,
    } => {
      let most = if text == UNANSWERED { usize::MAX } else { of_tools };
      let tool = tools.get(call.as_str()).unwrap_or(&"the call");
      let (marker, images) = shown(images, *omitted);
      let mut text = Cow::Borrowed(text.as_str());
      text += marker;
      add(&format!("What {tool} gave"), &text, images, most);
    }
  }
  told
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::agent::chat::stream::Call;

  fn person(text: &str) -> Message {
    Message::Person {
      text: text.into(),
      images: Vec::new(),
    }
  }

  fn calls(ids: &[&str]) -> Vec<Message> {
    let call = |id: &&str| Call {
      id: (*id).into(),
      tool: format!("tool_{id}"),
      arguments: "{}".into(),
    };
    let model = Message::Model {
      text: String::new(),
      reasoning: Some("Well.".into()),
      calls: ids.iter().map(call).collect(),
      tokens_so_far: None,
    };
    let answers = ids.iter().map(|id| Message::Tool {
      call: (*id).into(),
      text: format!("What {id} gave. ").repeat(20),
      images: Vec::new(),
      omitted: 0,
    });
    std::iter::once(model).chain(answers).collect()
  }

  fn summary(said: Option<&str>) -> Message {
    Message::Summary {
      text: "All is well.".into(),
      last_said: said.map(Into::into),
    }
  }

  const ROOM: Room = Room {
    window: 100_000,
    instructions_and_tools: 0,
  };

  #[test]
  fn shortening_never_parts_a_call_from_its_answers() {
    let messages = [
      vec![person("One?")],
      calls(&["a", "b", "c"]),
      calls(&["d"]),
      vec![person("Two?")],
    ]
    .concat();
    let begins = |most: u64| begin_of_newest(&messages, false, TokensPerByte::GUESS, most);
    let tokens = |from: usize| TokensPerByte::GUESS.tokens(weight(&messages[from..], false)) + 8;
    assert_eq!(begins(0), 7, "the last message stays, however long it is");
    assert_eq!(begins(tokens(7)), 7);
    assert_eq!(begins(tokens(6)), 7, "without its call the answer would be refused");
    assert_eq!(begins(tokens(5)), 5);
    for within in [4, 3, 2] {
      assert_eq!(begins(tokens(within)), 5);
    }
    assert_eq!(begins(tokens(1)), 1);
    assert_eq!(begins(u64::MAX), 0);
    assert_eq!(begin_of_newest(&messages[..5], false, TokensPerByte::GUESS, 0), 1);
    assert_eq!(begin_of_newest(&messages[..1], false, TokensPerByte::GUESS, 0), 0);
  }

  #[test]
  fn shortening_never_keeps_an_earlier_summary() {
    let messages = [vec![summary(None)], calls(&["a"]), vec![person("Go on.")]].concat();
    assert_eq!(begin_of_newest(&messages, false, TokensPerByte::GUESS, u64::MAX), 1);
  }

  #[test]
  fn shortening_repeats_the_last_words_of_the_person() {
    let older = [vec![person("One?"), person("Two?")], calls(&["a"])].concat();
    let newest = calls(&["b"]);
    assert_eq!(last_said(&older, &newest, 100).as_deref(), Some("Two?"));
    assert_eq!(last_said(&older, &[person("Three?")], 100), None);
    let twice = [vec![summary(Some("Two?"))], calls(&["a"])].concat();
    assert_eq!(last_said(&twice, &newest, 100).as_deref(), Some("Two?"));
    assert_eq!(last_said(&[summary(None)], &newest, 100), None);
    let from_app = |text: &str| Message::App { text: text.into() };
    let older = [older, vec![from_app("[User]\nThree?")]].concat();
    assert_eq!(
      last_said(&older, &[from_app("Four?")], 100).as_deref(),
      Some("Two?"),
      "the app is not the person"
    );
    let asked = question(&older, 100_000, ROOM, "c0de").unwrap();
    assert!(asked.contains("[c0de The app]\n[User]\nThree?"), "{asked}");
    let told = Message::Told {
      text: "[User]\nAnd this?".into(),
      images: Vec::new(),
    };
    let older = [older, vec![told, from_app("Four?")]].concat();
    assert_eq!(last_said(&older, &newest, 100), None, "somebody else has heard more");

    let long = [person(&format!("Begin. {} End.", "ü".repeat(9_000)))];
    let said = last_said(&long, &newest, usize::MAX).unwrap();
    assert!(said.starts_with("Begin.") && said.ends_with("End."), "{said}");
    assert!((4_000..4_100).contains(&said.len()), "{}", said.len());
  }

  #[test]
  fn shortening_tells_who_said_what() {
    let picture = Image {
      media_type: "image/png".into(),
      bytes: b"abc"[..].into(),
    };
    let shown = Message::Person {
      text: String::new(),
      images: vec![picture],
    };
    let older = [vec![summary(Some("Fix it.")), shown], calls(&["a"])].concat();
    let asked = question(&older, 100_000, ROOM, "c0de").unwrap();
    let told = "----- c0de begins -----\n[c0de Your summary of what came before]\nAll is well.\n\n[c0de User]\nFix it.\n\n\
                [c0de User]\n(a picture, image/png, that you do not get here)\n\n[c0de You, to yourself]\nWell.\n\n\
                [c0de You called tool_a]\n{}\n\n[c0de What tool_a gave]\nWhat a gave.";
    assert!(asked.contains(told), "{asked}");
    assert!(asked.contains("It begins with your summary") && asked.contains("Use 3000 words at most."));
    let first = question(&older[1..], 100_000, ROOM, "c0de").unwrap();
    assert!(!first.contains("It begins with your summary") && !first.contains("Told]"));

    let before = Message::Told {
      text: "<chat>\n[User]\nOne?".into(),
      images: Vec::new(),
    };
    let asked = question(&[before], 100_000, ROOM, "c0de").unwrap();
    assert!(
      asked.contains("begins -----\n[c0de Told]\n<chat>\n[User]\nOne?\n-----"),
      "{asked}"
    );
    assert!(
      asked.contains("Only what stands below [c0de Told] is different"),
      "{asked}"
    );
  }

  #[test]
  fn shortening_cuts_what_tools_gave_first() {
    let long = |text: &str| format!("{text} begins. {} {text} ends.", "x".repeat(30_000));
    let mut older = [vec![summary(None), person(&long("The wish"))], calls(&["a"])].concat();
    older[3] = Message::Tool {
      call: "a".into(),
      text: long("The file"),
      images: Vec::new(),
      omitted: 0,
    };
    for most in [70_000, 60_000, 40_000, 32_000, 12_000, 6_000, 4_000] {
      let told = told(&older, most, "c0de").unwrap();
      assert!(told.len() <= most, "{most}: {}", told.len());
      let ends = [
        "All is well.",
        "The wish begins.",
        "The wish ends.",
        "The file begins.",
        "The file ends.",
      ];
      assert!(ends.iter().all(|end| told.contains(end)), "{most}: {told}");
      assert_eq!(told.contains(&long("The file")), most > 60_000, "{most}");
      assert_eq!(told.contains(&long("The wish")), most > 30_000, "{most}");
    }
    assert_eq!(told(&older, LEAST_TOLD - 1, "c0de"), None);

    let many = vec![person("A short word."); 10_000];
    let told = told(&many, 10_000, "c0de").unwrap();
    assert!((9_900..10_100).contains(&told.len()), "{}", told.len());
  }

  #[test]
  fn shortening_cuts_between_letters() {
    assert_eq!(cut("üüüü", 8, ""), "üüüü");
    assert_eq!(
      cut("üüüüüüüü", 8, ", for a reason"),
      "üüü\n[... 4 characters are left out here, for a reason ...]\nü"
    );
  }
}
