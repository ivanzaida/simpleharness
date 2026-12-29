//! `conversation/history.rs`, `conversation/woken/words.rs`, `helpers/words.rs`, `conversation/compacting.rs`,
//! `conversation/goal/words.rs`, `conversation/suggestion/request.rs`, `commands.rs` and `skills/offered.rs` put this text together for a model. The sentences and marks here are taken from there.

const CHAT: (&str, &str) = ("<chat>\n", "</chat>\n\n");
const BEHIND_CUT_OFF: &str = "</cut-off>\n\n";
const NEW: [&str; 2] = [
  "This is the user's new message to you:\n\n",
  "This is the new message to you:\n\n",
];
const TOGETHER: &str = "These are the user's new messages to you, ";
const EACH: &str = "Each stands in <";
const SEVERAL: &str = "Your turn is about several messages of the user, ";
const BEHIND_ROLE: &str = "This is your task:\n\n";
const PLANNED: (&str, &str) = ("[`", " not be here.]\n\n");
const BY_SCRIPT: (&str, &str) = ("[This message comes from `/", " not written it themselves.]\n\n");
const BEGUN: &str = "\n\n<begun>\n";
const NO_MESSAGE: [&str; 3] = [
  "Go on where you stopped.",
  "Your last answer was cut off before it was finished.",
  "Your last turn ended before you had said or done anything about what you were last sent.",
];
const FROM_APP: &str = "[This comes from the app that you are in, and not from the user.]\n\n";
const APP_ENDS: &str = "If nothing is left to do, say so in a few words.";
const JUDGED: &str = " has judged that from what stands in the chat, ";
const MEMORY: (&str, &str) = ("<memory>\n", "\n</memory>");
const LAST_SAID: (&str, &str) = ("<said>\n", "\n</said>");
const WANTS_MEMORY: &str = "You write a part of it, for yourself and for every other agent of this chat.";
const TURN_GOES_ON: (&str, &str) = (
  "This comes from the app that you are in: your context was nearly full, ",
  "do none of it a second time.",
);
const ABOUT: &str = "This is what your turn is about, and what it tells you still counts:\n\n<";
const WANTS_NEXT: &str = "What will the user most likely want to write next in this chat?";
const KEEP: (&str, &str) = ("This is what the user has said about what to keep:\n\n", "\n\nUse ");
const PICKED: [&str; 5] = [
  "The skill `",
  "The command `",
  "The user wants to see a plan first.",
  "The user wants you to review",
  "The user wanted to see a plan first, and has said yes",
];

const ASKS: &str = ", has a question, ";
const CHAT_WRITES: &str = "The agent of another chat of this project, chat ";
const AGENT_WRITES: &str = "The agent that has given you your task writes to you.";
const HAS_BEGUN: &str = "The user has begun this chat because ";
const IS_FREE: &str = " is free: no other chat ";
const GO_ON: &str = "\n\nGo on with ";

const MOST_REPEATED: usize = 4_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Told<'a> {
  /// All of the chat if the agent is new there.
  pub before: Option<&'a str>,
  pub by_app: Option<&'a str>,
  /// Empty if it is to go on with the last one, or if only the app says something.
  pub messages: Vec<&'a str>,
  /// Also if it was another agent that began.
  pub is_begun: bool,
  pub memory: Option<&'a str>,
}

impl<'a> Told<'a> {
  pub fn of(prompt: &'a str) -> Self {
    let memory = prompt.split_once(MEMORY.0);
    let memory = memory.and_then(|(_, rest)| rest.split_once(MEMORY.1));
    let (memory, prompt) = memory.map_or((None, prompt), |(memory, rest)| (Some(memory), rest));
    let chat = prompt.split_once(CHAT.0);
    let chat = chat.and_then(|(_, chat)| chat.split_once(CHAT.1));
    let (before, rest) = match (chat, prompt.split_once(BEHIND_CUT_OFF)) {
      (Some((before, rest)), _) => (Some(before.trim_end()), rest),
      (None, Some((_, rest))) => (None, rest),
      (None, None) => (None, prompt),
    };
    let goes_on = rest.split_once(TURN_GOES_ON.0);
    let goes_on = goes_on.and_then(|(_, rest)| rest.split_once(TURN_GOES_ON.1));
    let (is_same_turn, rest) = goes_on.map_or((false, rest), |(_, behind)| (true, behind));
    // What it is told a second time, for the memory does not have it.
    let several = rest.trim_start().strip_prefix(SEVERAL);
    let mut rest = several
      .and_then(|rest| rest.split_once("\n\n"))
      .map_or(rest, |(_, rest)| rest);
    while let Some(about) = rest.trim_start().strip_prefix(ABOUT) {
      let behind = about
        .split_once('>')
        .and_then(|(mark, about)| about.split_once(&format!("\n</{mark}>\n\n")));
      rest = behind.map_or("", |(_, behind)| behind);
    }
    let (by_app, rest) = match rest.split_once(FROM_APP) {
      Some((ahead, app)) => {
        let (app, behind) = app.split_once(APP_ENDS).unwrap_or_else(|| {
          // Of a check it says nothing at the end.
          let new = NEW.iter().chain([&TOGETHER]).filter_map(|new| app.find(new)).min();
          app.split_at(new.unwrap_or(app.len()))
        });
        let rest = if ahead.is_empty() { behind } else { ahead };
        (Some(app.trim_end()), rest)
      }
      None => (None, rest),
    };
    let (rest, begun) = rest.split_once(BEGUN).map_or((rest, false), |(rest, _)| (rest, true));
    let rest = rest.trim_start_matches('\n');
    let message = NEW.iter().find_map(|new| rest.strip_prefix(new)).unwrap_or(rest);
    let message = message.split_once(BEHIND_ROLE).map_or(message, |(_, task)| task);
    let behind = |(begins, ends): (&str, &str)| Some(message.strip_prefix(begins)?.split_once(ends)?.1);
    let message = behind(PLANNED).or_else(|| behind(BY_SCRIPT)).unwrap_or(message);
    let is_again = NO_MESSAGE.iter().any(|begins| message.starts_with(begins));
    let is_said_by_app = by_app.is_some() || is_same_turn;
    let is_message = !(is_again || is_said_by_app && message.is_empty());
    Self {
      before,
      by_app,
      messages: match message.starts_with(TOGETHER) {
        true => each(message),
        false => is_message.then_some(message).into_iter().collect(),
      },
      is_begun: is_again || begun || is_same_turn,
      memory,
    }
  }
}

fn each(together: &str) -> Vec<&str> {
  let mut all = Vec::new();
  let named = together.split_once(EACH).and_then(|(_, rest)| rest.split_once('>'));
  let Some((mark, mut together)) = named else {
    return all;
  };
  let (begin, end) = (format!("<{mark}>\n"), format!("\n</{mark}>"));
  while let Some((_, begins)) = together.split_once(&begin)
    && let Some((message, rest)) = begins.split_once(&end)
  {
    all.push(message);
    together = rest;
  }
  all
}

pub fn picked(message: &str) -> Option<&str> {
  let at = PICKED.iter().filter_map(|begins| {
    let at = message.find(&format!("\n\n{begins}"))?;
    Some(at + 2)
  });
  at.min().map(|at| &message[at..])
}

pub fn wants_plan(message: &str) -> bool {
  picked(message).is_some_and(|picked| picked.starts_with(PICKED[2]))
}

pub fn last_said(memory: &str) -> Option<&str> {
  let (_, last) = memory.rsplit_once(LAST_SAID.0)?;
  Some(last.split_once(LAST_SAID.1)?.0)
}

pub fn wants_next(prompt: &str) -> bool {
  prompt.contains(WANTS_NEXT)
}

/// `None` if it is not asked for a memory.
pub fn keep(prompt: &str) -> Option<&str> {
  let (_, request) = prompt.split_once(WANTS_MEMORY)?;
  let keep = request
    .split_once(KEEP.0)
    .and_then(|(_, keep)| keep.rsplit_once(KEEP.1));
  Some(keep.map_or("", |(keep, _)| keep))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Mail<'a> {
  Question { helper: u32, text: &'a str },
  Chat { chat: u64, text: &'a str },
  Task(&'a str),
  Agent(&'a str),
}

pub fn mail(by_app: &str) -> Vec<Mail<'_>> {
  let mut all = Vec::new();
  let mut rest = by_app;
  while let Some((line, behind)) = rest.split_once("\n\n") {
    let marked = || {
      let (code, text) = behind.split_once("----- ")?.1.split_once(" begins -----\n")?;
      text.split_once(&format!("\n----- {code} ends -----"))
    };
    let one = if line.contains(ASKS) {
      let helper = line.strip_prefix("Helper ").and_then(|line| line.split_once(','));
      let helper = helper.and_then(|(number, _)| number.parse().ok());
      helper
        .zip(marked())
        .map(|(helper, (text, rest))| (Mail::Question { helper, text }, rest))
    } else if let Some(line) = line.strip_prefix(CHAT_WRITES) {
      let chat = line.split_once(',').and_then(|(number, _)| number.parse().ok());
      chat
        .zip(marked())
        .map(|(chat, (text, rest))| (Mail::Chat { chat, text }, rest))
    } else {
      let own = |text: &'static str| {
        line
          .starts_with(text)
          .then(|| behind.split_once(GO_ON).unwrap_or((behind, "")))
      };
      own(AGENT_WRITES)
        .map(|(text, rest)| (Mail::Agent(text), rest))
        .or_else(|| own(HAS_BEGUN).map(|(text, rest)| (Mail::Task(text), rest)))
    };
    rest = match one {
      Some((mail, behind)) => {
        all.push(mail);
        behind.trim_start()
      }
      None => behind,
    };
  }
  all
}

pub fn in_short(by_app: &str) -> String {
  let begins = [
    CHAT_WRITES,
    AGENT_WRITES,
    HAS_BEGUN,
    "What you wrote to ",
    "The user has released ",
    "Background task ",
    "Helper ",
    "The goal of the user ",
    "Checked with the command ",
  ];
  let is_news = |line: &&str| {
    begins.iter().any(|begins| line.starts_with(begins)) || line.contains(JUDGED) || line.contains(IS_FREE)
  };
  let lines = by_app.lines().filter(is_news);
  let mail = mail(by_app);
  let texts = mail.iter().flat_map(|mail| match mail {
    Mail::Question { text, .. } | Mail::Chat { text, .. } | Mail::Task(text) | Mail::Agent(text) => text.lines(),
  });
  lines.chain(texts).map(|line| format!("> {line}\n")).collect()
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
      (plain.before, plain.messages.first().copied(), plain.is_begun),
      (None, Some("read\nand more"), false)
    );
    assert_eq!(plain.by_app, None);
    let whole = "This chat went on before you came to it.\n\n<chat>\n[User]\nedit\n\n[Codex]\nDone.\n</chat>\n\nThis is the \
                 user's new message to you:\n\nlimit\n\n<begun>\n[Codex]\nI begin.\n</begun>\n\nWhat stands in <begun> \
                 was already done.";
    let expected = Told {
      before: Some("[User]\nedit\n\n[Codex]\nDone."),
      by_app: None,
      messages: vec!["limit"],
      is_begun: true,
      memory: None,
    };
    assert_eq!(Told::of(whole), expected);
    let with_role = Told::of("You review.\n\nThis is your task:\n\nedit: look at it.");
    assert_eq!(with_role.messages.first().copied(), Some("edit: look at it."));
    let cut_off = Told::of("Your last answer was cut off before it was finished. Go on where you stopped.");
    assert_eq!((cut_off.messages.first().copied(), cut_off.is_begun), (None, true));
    let new = "Your last answer was cut off before it was finished. Here is the last of it.\n\n<cut-off>\n[User]\nAnd \
               b.\n</cut-off>\n\nThis is the user's new message to you:\n\nread";
    let new = Told::of(new);
    assert_eq!(
      (new.before, new.messages.first().copied(), new.is_begun),
      (None, Some("read"), false)
    );
    let intro =
      "These are the user's new messages to you, in the order in which they were sent. Each stands in <message>:";
    let both = "<message>\nread\n\nand more\n</message>\n\n<message>\nedit\n</message>";
    let begun = "\n\n<begun>\n[Codex]\nI begin.\n</begun>\n\nWhat stands in <begun> was already done.";
    for (before, behind) in [("", ""), ("<chat>\n[User]\nHi.\n</chat>\n\n", begun)] {
      let told = format!("{before}{intro}\n\n{both}{behind}");
      let told = Told::of(&told);
      assert_eq!(told.messages, ["read\n\nand more", "edit"]);
      assert_eq!(
        (told.before.is_some(), told.is_begun),
        (!before.is_empty(), !behind.is_empty())
      );
    }
    let pasted = "These are the user's new messages to you, in the order in which they were sent. Each stands in <message-2>:\n\n\
                  <message-2>\nread\n</message>\n\n<message>\nedit\n</message-2>\n\n<message-2>\nlimit\n</message-2>";
    let several = ["read\n</message>\n\n<message>\nedit", "limit"];
    assert_eq!(Told::of(pasted).messages, several);
    let note = "[`Codex` has planned this message with the tool `schedule`, to come now. The user has not written it, and may \
                not be here.]\n\nread";
    let behind = format!("<chat>\n[User]\nedit\n</chat>\n\nThis is the new message to you:\n\n{note}");
    let script = "[This message comes from `/ask`, a command of this project that the user has started. They have not written \
                  it themselves.]\n\nread";
    for (told, before) in [(note, None), (&behind, Some("[User]\nedit")), (script, None)] {
      let planned = Told::of(told);
      assert_eq!(
        (planned.before, planned.messages.first().copied()),
        (before, Some("read"))
      );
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
        (told.before, told.messages.first().copied(), told.is_begun),
        (before, message, is_begun),
        "{prompt}"
      );
      let short = "> Background task 1, `cargo test`, has ended with exit code 1 after 3.0 s.\n";
      assert_eq!(in_short(told.by_app.unwrap()), short);
    }
  }

  #[test]
  fn practice_finds_what_others_have_written_to_it() {
    let app = "[This comes from the app that you are in, and not from the user.]\n\nHelper 3, `winter`, has a question, and does \
               nothing until it has your answer.\n\nWhat stands between the two lines with 0a comes from helper 3.\n\n\
               ----- 0a begins -----\nWhich year?\n\nThis one?\n----- 0a ends -----\n\nThe agent of another chat of this \
               project, chat 7, \"Winter, and more\", writes to you.\n\nWhat stands between the two lines with 0b comes from \
               it.\n\n----- 0b begins -----\ntalk: 4\n----- 0b ends -----\n\nGo on with your work then. If nothing is left to \
               do, say so in a few words.";
    let by_app = Told::of(app).by_app.unwrap();
    let expected = [
      Mail::Question {
        helper: 3,
        text: "Which year?\n\nThis one?",
      },
      Mail::Chat {
        chat: 7,
        text: "talk: 4",
      },
    ];
    assert_eq!(mail(by_app), expected);
    assert!(in_short(by_app).contains("> Which year?\n") && in_short(by_app).ends_with("> talk: 4\n"));

    let begins = "[This comes from the app that you are in, and not from the user.]\n\n";
    let ends = "\n\nGo on with your work then. If nothing is left to do, say so in a few words.";
    let task = format!("{begins}The user has begun this chat because the agent of chat 7 wants it.\n\nread it.{ends}");
    assert_eq!(mail(Told::of(&task).by_app.unwrap()), [Mail::Task("read it.")]);
    let agent = format!("{begins}The agent that has given you your task writes to you. It counts:\n\nSkip it.{ends}");
    assert_eq!(mail(Told::of(&agent).by_app.unwrap()), [Mail::Agent("Skip it.")]);
  }

  #[test]
  fn practice_tells_a_check_of_the_goal_from_the_words_of_the_person() {
    let check = "[This comes from the app that you are in, and not from the user.]\n\nThe goal of the user is not reached \
                 yet:\n\nAll tests pass\n\nChecked with the command `cargo test`: exit code 1 after 3.0 s.";
    let short =
      "> The goal of the user is not reached yet:\n> Checked with the command `cargo test`: exit code 1 after 3.0 s.\n";
    let alone = Told::of(check);
    assert_eq!(
      (
        alone.messages.first().copied(),
        in_short(alone.by_app.unwrap()).as_str()
      ),
      (None, short)
    );
    let with = format!("{check}\n\nThis is the user's new message to you:\n\nedit, please");
    let with = Told::of(&with);
    assert_eq!(
      (with.messages.first().copied(), in_short(with.by_app.unwrap()).as_str()),
      (Some("edit, please"), short)
    );
  }

  #[test]
  fn practice_finds_the_memory_and_what_was_picked() {
    let memory = "This chat has gone on.\n\n<memory>\n<said>\nedit\n</said>\n<said>\nlong, please\n</said>\n\nAll is well.\n</memory>";
    let (begins, ends) = TURN_GOES_ON;
    let same_turn = format!("\n\n{begins}so go on where it stands, and {ends}");
    let about = format!("\n\n{}message>\n/review\n\nChange nothing.\n</message>", ABOUT);
    let since = "\n\nHere is what was said since then.\n\n<chat>\n[User]\nedit\n</chat>";
    let new = "\n\nThis is the user's new message to you:\n\nread";
    for (prompt, before, message, is_begun) in [
      (format!("{memory}{new}"), None, Some("read"), false),
      (
        format!("{memory}{since}{new}"),
        Some("[User]\nedit"),
        Some("read"),
        false,
      ),
      (format!("{memory}\n\nGo on where you stopped."), None, None, true),
      (format!("{memory}{same_turn}"), None, None, true),
      (format!("{memory}{same_turn}{about}"), None, None, true),
      (format!("{memory}{same_turn}{about}{new}"), None, Some("read"), true),
      (format!("{memory}{about}\n\nGo on where you stopped."), None, None, true),
      (format!("{memory}{same_turn}{new}"), None, Some("read"), true),
    ] {
      let told = Told::of(&prompt);
      let memory = told.memory.unwrap();
      assert!(memory.ends_with("All is well."));
      assert_eq!((last_said(memory), told.by_app), (Some("long, please"), None));
      assert_eq!(
        (told.before, told.messages.first().copied(), told.is_begun),
        (before, message, is_begun),
        "{prompt}"
      );
    }

    let skill = "/release a patch\n\nThe skill `release` is in `C:\\a`.\n\n<skill>\nTag it.\n</skill>";
    assert!(picked(skill).unwrap().starts_with("The skill `release` is in"));
    assert!(!wants_plan(skill));
    assert!(wants_plan("edit\n\nThe user wants to see a plan first. Until then"));
    let approved = "edit\n\nThe user wanted to see a plan first, and has said yes to the one that you find in <begun>, or in <memory>";
    assert!(picked(approved).is_some() && !wants_plan(approved));
    assert_eq!(picked("The skill `release`"), None);

    let request = |keep: &str| format!("{WANTS_MEMORY}\n\nWrite it.\n\n{keep}Use 3000 words at most.");
    assert_eq!(keep(&request("")), Some(""));
    let with = format!("{}the numbers\n\nand Use them\n\n", KEEP.0);
    assert_eq!(keep(&request(&with)), Some("the numbers\n\nand Use them"));
    assert_eq!(keep("read"), None);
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
