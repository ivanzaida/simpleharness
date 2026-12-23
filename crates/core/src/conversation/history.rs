//! What an agent is told of a chat in which others have spoken.
//!
//! It is one text: who said what, and in a line each which tools were used on what. What the tools answered is left out:
//! the agent can look for itself, and much of it is no longer true. The pictures of the messages go with it.
//!
//! A turn can fail because of what was told: a text is too long for the model, or the API does not take a picture. If it
//! were told alike every time, every later message would fail too. So what was refused twice is told only shortened. Only
//! what was told in the failed turn counts, and that is not in the chat: see [`History::of`].

use std::collections::HashMap;

use serde_json::Value;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Entry, Picture, Question, Reply, What};
use simpleharness_link::question::{Choice, Picked};
use simpleharness_link::turn::{Ended, FailureKind, Helped, HelperNews, Step, ToolCall};

/// In bytes, some 50,000 tokens. Every model that can work on a project has room for that beside its work.
const MOST_TOLD: usize = 200_000;
/// So often something is told in full to an agent that fails each time before it does anything.
const MOST_REFUSED: u32 = 2;
/// What is told shortened, all together. A model with little room still has some for the message then.
const MOST_TOLD_SHORTENED: usize = 20_000;
/// One text of it.
const LONGEST_SHORTENED: usize = 2_000;
/// Once so many pictures of earlier messages are told, those of still older ones are left out. Each takes some of the
/// model's room, and the APIs have limits for all of them together.
const MOST_PICTURES: usize = 20;
/// Of what a tool was used on.
const LONGEST_TARGET: usize = 200;

const NEW_HERE: &str = "This chat went on before you came to it. Here is what was said so far, the oldest first, and which \
                        tools were used on what.";
const BACK_AGAIN: &str = "Since you were last asked, others have worked in this chat. Here is what you missed, the \
                          oldest first, and which tools were used on what.";
/// When only turns of its own came since, and it did nothing in any of them. How each ended stands in what follows.
const AGAIN: &str = "Your last turn ended before you had said or done anything, and nobody has worked in this chat since. \
                     Here is what the user had written, in case it did not arrive.";
/// Without a new message, after a turn in which it has begun with its answer.
const CUT_OFF: &str = "Your last answer was cut off before it was finished.";
/// And after one in which it has not. An earlier turn can have done something all the same, and it knows of that.
const NOTHING_YET: &str = "Your last turn ended before you had said or done anything about the user's last message.";
const NUMBERED: &str = " The pictures are numbered in the order in which you get them with this.";
const LOOK_AGAIN: &str = "Files may have changed by it, so read them before you rely on them.";

/// Collects what an agent has missed.
pub(super) struct History {
  /// Who is told.
  name: String,
  account: String,
  is_back: bool,
  /// Somebody else has had a turn since.
  others: bool,
  /// These are still the entries of a turn of its own. Its helpers can go on for a moment after the end of it.
  own: bool,
  /// It has neither said nor done anything in that turn.
  silent: bool,
  /// Up to the last message.
  before: Vec<Item>,
  /// The last message of the person. Without one the agent has it already.
  message: Option<Item>,
  /// What was done about it so far.
  since: Vec<Item>,
  agent: String,
  /// It is the one who is told here.
  is_own_turn: bool,
  /// It has done something in this turn.
  heard: bool,
  /// It has named its conversation in this turn.
  named: bool,
  /// It was told everything in this turn.
  anew: bool,
  /// The first turn in which it had no conversation of its own.
  lost: u64,
  /// Who they are. `None` is a helper of its own, which it knows about.
  helpers: HashMap<u32, Option<String>>,
  questions: HashMap<u64, Vec<Choice>>,
}

struct Item {
  who: String,
  text: String,
  kind: Kind,
  /// Those of a message.
  pictures: Vec<Picture>,
  /// The agent had this in a conversation of its own.
  arrived: bool,
  /// So many turns failed in which the agent was told this. It may have been the reason.
  refused: u32,
}

impl Item {
  fn new(who: String, text: String, kind: Kind) -> Self {
    Self {
      who,
      text,
      kind,
      pictures: Vec::new(),
      arrived: false,
      refused: 0,
    }
  }

  fn is_shortened(&self) -> bool {
    self.refused >= MOST_REFUSED
  }
}

#[derive(PartialEq)]
enum Kind {
  Words,
  /// With its id.
  Call(String),
  /// How a turn ended. By itself it tells nothing worth knowing.
  End,
}

const PERSON: &str = "User";

impl History {
  /// For this account of the agent with this name. `last` is the last turn of its own, if it has a conversation of its own.
  /// The entries after its beginning are then to be added, otherwise all.
  ///
  /// `lost` is the turn in which it turned out that this conversation is gone, or 0 if there never was one. Before that
  /// turn the agent was told only what it had missed, and since then everything.
  pub fn of(name: &str, account: &str, last: Option<u64>, lost: u64) -> Self {
    Self {
      name: name.into(),
      account: account.into(),
      is_back: last.is_some(),
      others: false,
      own: last.is_some(),
      silent: last.is_some(),
      before: Vec::new(),
      message: None,
      since: Vec::new(),
      agent: String::new(),
      is_own_turn: false,
      heard: false,
      named: false,
      anew: false,
      lost,
      helpers: HashMap::new(),
      questions: HashMap::new(),
    }
  }

  pub fn add(&mut self, entry: Entry) {
    self.own &= !matches!(entry.what, What::Said(_) | What::Begun(_));
    if self.own {
      self.silent &= match &entry.what {
        What::Step(step) => !shows_that_it_was_told(step),
        // These can come before the step of their call, and after a stop that does not come any more.
        What::Asked { .. } | What::Changed(_) => false,
        // Only that it begins. The rest can come late, from a helper of the turn before.
        What::Helped(helped) => !matches!(helped.what, HelperNews::Begun { .. }),
        _ => true,
      };
      if let What::Helped(helped) = entry.what {
        self.helpers.insert(helped.helper, None);
      }
      return;
    }
    let agent = self.agent.clone();
    if let What::Step(step) = &entry.what {
      self.heard |= shows_that_it_was_told(step);
      self.named |= matches!(step, Step::Session(_));
    }
    match entry.what {
      What::Said(text) => {
        self.before.extend(self.message.take());
        self.before.append(&mut self.since);
        self.message = Some(Item {
          pictures: entry.pictures,
          ..Item::new(PERSON.into(), text, Kind::Words)
        });
      }
      What::Begun(begun) => {
        self.is_own_turn = begun.agent == self.name && begun.account == self.account;
        self.others |= !self.is_own_turn;
        (self.heard, self.named) = (false, false);
        self.anew = entry.number >= self.lost;
        self.agent = begun.agent;
      }
      What::Step(Step::Text(text)) => match self.since.last_mut() {
        Some(last) if last.kind == Kind::Words && last.who == agent => last.text.push_str(&text),
        _ => self.push(agent, text, Kind::Words),
      },
      What::Step(step) => self.used(agent, step),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { by, .. } => {
          self
            .helpers
            .insert(helper, Some(format!("{}, helping {agent}", by.agent)));
        }
        HelperNews::Step(step) => {
          let who = self.helpers.get(&helper).cloned();
          if let Some(who) = who.unwrap_or_else(|| Some("A helper".into())) {
            self.used(who, step);
          }
        }
        // Its answer went to the agent that it helped.
        HelperNews::Ended(_) => {}
      },
      What::Asked { question, .. } => {
        if let Question::Choices(choices) = question {
          self.questions.insert(entry.number, choices);
        }
      }
      What::Answered { question, reply } => {
        let words = match reply {
          Reply::Picked(picked) => picks(&self.questions.remove(&question).unwrap_or_default(), &picked),
          Reply::Decision(Decision::Deny { why: Some(why) }) => format!("(said no to a call: {why})"),
          Reply::Decision(_) | Reply::Dropped => return,
        };
        self.push(PERSON.into(), words, Kind::Words);
      }
      // The call that did it is among the steps.
      What::Changed(_) | What::Withdrawn { .. } => {}
      What::Ended(ended) => {
        if self.is_own_turn {
          self.count(&ended);
        }
        let how = match ended {
          Ended::Done => return,
          Ended::Failed(failure) => format!("(could not go on: {})", failure.sentence),
          Ended::Stopped => "(was stopped by the user)".into(),
          Ended::Interrupted => "(was interrupted)".into(),
        };
        self.push(agent, how, Kind::End);
      }
    }
  }

  /// What a turn of the agent that is told says about everything before its end.
  fn count(&mut self, ended: &Ended) {
    let anew = self.anew;
    let all = self.before.iter_mut().chain(&mut self.message).chain(&mut self.since);
    match ended {
      _ if self.heard || has_arrived(self.named, ended) => all.for_each(|item| item.arrived = true),
      // Other failures have a reason of their own.
      Ended::Failed(failure) if failure.kind == FailureKind::Other => {
        let told = all.filter(|item| anew || !item.arrived);
        told.for_each(|item| item.refused += 1);
      }
      _ => {}
    }
  }

  fn used(&mut self, who: String, step: Step) {
    match step {
      Step::ToolCall(call) => {
        let line = format!("- {}", used_on(&call));
        self.push(who, line, Kind::Call(call.id));
      }
      Step::ToolResult { id, answer } if answer.failed => {
        let id = Kind::Call(id);
        let mut calls = self.since.iter_mut().rev();
        if let Some(call) = calls.find(|item| item.kind == id && item.who == who) {
          call.text.push_str(" (refused or failed)");
        }
      }
      _ => {}
    }
  }

  fn push(&mut self, who: String, text: String, kind: Kind) {
    self.since.push(Item::new(who, text, kind));
  }

  /// The pictures of earlier messages that the agent gets. The text of each message then says which are its own.
  fn earlier_pictures(&mut self) -> Vec<Picture> {
    let mut room = MOST_PICTURES;
    // The newest are worth the most.
    for item in self.before.iter_mut().rev() {
      let count = item.pictures.len();
      if item.is_shortened() || room == 0 {
        item.pictures.clear();
        item.text.push_str(&match count {
          0 => String::new(),
          1 => "\n(with a picture that is not here)".into(),
          _ => format!("\n(with {count} pictures that are not here)"),
        });
      }
      room = room.saturating_sub(item.pictures.len());
    }
    let mut pictures = Vec::new();
    for item in self.before.iter_mut().filter(|item| !item.pictures.is_empty()) {
      let note = numbered(pictures.len(), item.pictures.len());
      item.text.push_str(&format!("\n{note}"));
      pictures.append(&mut item.pictures);
    }
    pictures
  }

  /// The prompt, and the pictures that belong to it.
  pub fn told(mut self) -> (String, Vec<Picture>) {
    let mut room = Room {
      full: MOST_TOLD,
      shortened: MOST_TOLD_SHORTENED,
    };
    for items in [&mut self.since, &mut self.before] {
      if items.iter().all(|item| item.kind == Kind::End) {
        items.clear();
      }
      let shortened = items.iter_mut().filter(|item| item.is_shortened());
      shortened.for_each(|item| shorten(&mut item.text));
    }
    // What belongs to the message first, for it is worth more.
    let cut = [fit(&mut self.since, &mut room), fit(&mut self.before, &mut room)];
    let mut pictures = self.earlier_pictures();
    let begun = written(&self.since, cut[0]);
    let before = written(&self.before, cut[1]);
    let Some(message) = self.message else {
      let ended = if self.silent { NOTHING_YET } else { CUT_OFF };
      let prompt = match (begun.is_empty(), self.silent) {
        (true, false) => format!("{ended} Go on where you stopped."),
        (true, true) => format!("{ended} Answer it. If that was begun in an earlier turn, go on from there."),
        (false, _) => format!(
          "{ended} Others then went on with it:\n\n<begun>\n{begun}</begun>\n\n{LOOK_AGAIN} See what is still to be done \
           for the user's last message, and finish it."
        ),
      };
      return (prompt, Vec::new());
    };
    // This one is always told whole: the person wants an answer to it.
    let mut prompt = message.text;
    let mut order = "";
    if !pictures.is_empty() {
      order = NUMBERED;
      if !message.pictures.is_empty() {
        prompt.push_str(&format!("\n{}", numbered(pictures.len(), message.pictures.len())));
      }
    }
    pictures.extend(message.pictures);
    if !before.is_empty() {
      let intro = match (self.is_back, self.others) {
        (false, _) => format!("{NEW_HERE} {LOOK_AGAIN}"),
        (true, true) => format!("{BACK_AGAIN} {LOOK_AGAIN}"),
        (true, false) => AGAIN.into(),
      };
      prompt =
        format!("{intro}{order}\n\n<chat>\n{before}</chat>\n\nThis is the user's new message to you:\n\n{prompt}");
    }
    if !begun.is_empty() {
      prompt.push_str(&format!(
        "\n\n<begun>\n{begun}</begun>\n\nWhat stands in <begun> was already done for this message, and then cut off. \
         {LOOK_AGAIN} Finish it."
      ));
    }
    (prompt, pictures)
  }
}

/// So many pictures that come after the first ones.
fn numbered(after: usize, count: usize) -> String {
  let (first, last) = (after + 1, after + count);
  match count {
    1 => format!("(with picture {first})"),
    2 => format!("(with pictures {first} and {last})"),
    _ => format!("(with pictures {first} to {last})"),
  }
}

/// Whether the agent has done something, and so has everything that it was told for this turn.
pub(super) fn shows_that_it_was_told(step: &Step) -> bool {
  matches!(step, Step::Text(_) | Step::ToolCall(_) | Step::ToolResult { .. })
}

/// Whether the end of a turn shows it, for an agent that has neither said nor done anything. One that has `named` its
/// conversation has in it what it was told, so nothing is lost with a turn that is stopped then. After a failure that says
/// too little: what it was told can be the reason, and would be so again.
pub(super) fn has_arrived(named: bool, ended: &Ended) -> bool {
  match ended {
    Ended::Done => true,
    Ended::Stopped => named,
    Ended::Failed(_) | Ended::Interrupted => false,
  }
}

/// Leaves the beginning and the end of a long text.
fn shorten(text: &mut String) {
  if text.len() <= LONGEST_SHORTENED {
    return;
  }
  let begin = text.floor_char_boundary(LONGEST_SHORTENED * 3 / 4);
  let end = text.ceil_char_boundary(text.len() - LONGEST_SHORTENED / 4);
  let count = text[begin..end].chars().count();
  let note = format!("\n(... {count} characters are left out here, because this could not be sent whole ...)\n");
  text.replace_range(begin..end, &note);
}

/// How much can still be told, in bytes.
struct Room {
  full: usize,
  shortened: usize,
}

impl Room {
  fn of(&mut self, item: &Item) -> &mut usize {
    match item.is_shortened() {
      true => &mut self.shortened,
      false => &mut self.full,
    }
  }
}

/// Takes away the oldest until the others fit into `room`. Says whether something is missing then.
fn fit(items: &mut Vec<Item>, room: &mut Room) -> bool {
  let size = |item: &Item| item.who.len() + item.text.len() + 5;
  let mut from = items.len();
  while let Some(item) = from.checked_sub(1).map(|index| &items[index]) {
    let room = room.of(item);
    if size(item) > *room {
      break;
    }
    *room -= size(item);
    from -= 1;
  }
  let cut = from > 0;
  if from == items.len()
    && let Some(last) = items.last_mut()
  {
    // One so long that nothing else has room. Its end is worth more than nothing.
    let room = std::mem::take(room.of(last));
    let end = last.text.ceil_char_boundary(last.text.len().saturating_sub(room));
    last.text = format!("... {}", &last.text[end..]);
    from -= 1;
  }
  items.drain(..from);
  cut
}

fn written(items: &[Item], cut: bool) -> String {
  let mut text = String::new();
  if cut {
    text.push_str("(What came before this is left out, because it is too long.)\n\n");
  }
  let mut speaker = None;
  for item in items {
    if speaker != Some(&item.who) {
      let space = if speaker.is_some() { "\n" } else { "" };
      text.push_str(&format!("{space}[{}]\n", item.who));
      speaker = Some(&item.who);
    }
    text.push_str(item.text.trim_matches('\n'));
    text.push('\n');
  }
  text
}

/// `edit_file: src/main.rs`
fn used_on(call: &ToolCall) -> String {
  /// What tells the most, the most important first.
  const TELLING: [&str; 10] = [
    "path", "command", "pattern", "query", "url", "uri", "agent", "server", "name", "task",
  ];
  let arguments = &call.arguments;
  let mut on: Vec<&str> = TELLING.iter().filter_map(|name| arguments[*name].as_str()).collect();
  if let Some(patch) = arguments["patch"].as_str() {
    // `*** Update File: src/main.rs`
    let files = patch.lines().filter_map(|line| line.strip_prefix("*** "));
    on.extend(files.filter_map(|line| Some(line.split_once("File: ")?.1)));
  }
  let mut on = on.join(", ");
  if on.is_empty() && arguments.as_object().is_some_and(|arguments| !arguments.is_empty()) {
    on = Value::to_string(arguments);
  }
  on = on.split_whitespace().collect::<Vec<_>>().join(" ");
  if on.len() > LONGEST_TARGET {
    on.truncate(on.floor_char_boundary(LONGEST_TARGET));
    on.push_str("...");
  }
  match on.is_empty() {
    true => call.tool.clone(),
    false => format!("{}: {on}", call.tool),
  }
}

/// `(was asked "Which one?": the second, "but quickly")`
fn picks(choices: &[Choice], picked: &[Picked]) -> String {
  let lines = choices.iter().zip(picked).map(|(choice, picked)| {
    let words = picked.words.iter().map(|words| format!("\"{words}\""));
    let answers: Vec<_> = picked.labels.iter().cloned().chain(words).collect();
    let answer = match answers.is_empty() {
      true => "no answer".into(),
      false => answers.join(", "),
    };
    format!("(was asked \"{}\": {answer})", choice.question)
  });
  lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::chat::{Begun, Changed};
  use simpleharness_link::question::Who;

  use super::*;

  fn used(tool: &str, arguments: Value) -> String {
    used_on(&ToolCall {
      id: "1".into(),
      tool: tool.into(),
      arguments,
    })
  }

  #[test]
  fn conversation_history_says_in_a_line_what_a_tool_was_used_on() {
    let edit = json!({"path": "src/a.rs", "old_string": "a", "new_string": "b"});
    assert_eq!(used("edit_file", edit), "edit_file: src/a.rs");
    let search = json!({"pattern": "TODO", "path": "src"});
    assert_eq!(used("search", search), "search: src, TODO");
    let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-a\n+b\n*** Delete File: b.rs\n*** End Patch";
    assert_eq!(used("apply_patch", json!({"patch": patch})), "apply_patch: a.rs, b.rs");
    let command = json!({"command": "cargo fmt\n  cargo test"});
    assert_eq!(used("run_command", command), "run_command: cargo fmt cargo test");
    assert_eq!(used("weather", json!({"city": "Bonn"})), "weather: {\"city\":\"Bonn\"}");
    assert_eq!(used("list_tasks", json!({})), "list_tasks");
    assert_eq!(used("list_tasks", Value::Null), "list_tasks");
    let long = used("run_command", json!({"command": "ü".repeat(200)}));
    assert_eq!(long, format!("run_command: {}...", "ü".repeat(100)));
  }

  fn begun(agent: &str) -> What {
    What::Begun(Begun {
      agent: agent.into(),
      account: "a".into(),
      model: None,
      effort: None,
    })
  }

  fn said(text: &str) -> What {
    What::Said(text.into())
  }

  fn told_after(entries: impl IntoIterator<Item = What>) -> String {
    let mut history = History::of("Claude Code", "a", Some(1), 0);
    let new = [said("Fix it.")];
    for (number, what) in (2..).zip(entries.into_iter().chain(new)) {
      history.add(Entry {
        number,
        at: 0,
        what,
        pictures: Vec::new(),
      });
    }
    history.told().0
  }

  #[test]
  fn conversation_history_says_whether_somebody_else_has_worked() {
    let stopped = || [said("Fix ut."), begun("Claude Code"), What::Ended(Ended::Stopped)];
    let chat = "<chat>\n[User]\nFix ut.\n\n[Claude Code]\n(was stopped by the user)\n";
    let new = "</chat>\n\nThis is the user's new message to you:\n\nFix it.";
    assert_eq!(told_after(stopped()), format!("{AGAIN}\n\n{chat}{new}"));

    let hello = Step::Text("Hello.".into());
    let other = [said("Hi."), begun("Codex"), What::Step(hello), What::Ended(Ended::Done)];
    let both = format!("{BACK_AGAIN} {LOOK_AGAIN}\n\n{chat}\n[User]\nHi.\n\n[Codex]\nHello.\n{new}");
    assert_eq!(told_after(stopped().into_iter().chain(other)), both);
    // One that was stopped as well.
    let other = [said("Hi."), begun("Codex"), What::Ended(Ended::Stopped)];
    let told = told_after(other.into_iter().chain(stopped()));
    assert!(told.starts_with(BACK_AGAIN), "{told}");
  }

  /// The step of a call can come later than what the call does, and never if the turn was stopped in between.
  #[test]
  fn conversation_history_says_whether_the_agent_had_begun() {
    let told_again = |what: What| {
      let mut history = History::of("Codex", "a", Some(1), 0);
      for (number, what) in (2..).zip([What::Step(Step::Session("x".into())), what, What::Ended(Ended::Stopped)]) {
        history.add(Entry {
          number,
          at: 0,
          what,
          pictures: Vec::new(),
        });
      }
      history.told().0
    };
    let retry = Step::Retry {
      attempt: 2,
      of: None,
      at: 0,
    };
    let helped = |what| What::Helped(Helped { helper: 1, what });
    // A helper of the turn before can end only now.
    let late = helped(HelperNews::Ended(Ended::Stopped));
    for nothing in [What::Step(retry), What::Step(Step::Context(1000)), late] {
      let told = told_again(nothing);
      assert!(told.starts_with(NOTHING_YET), "{told}");
    }
    let asked = What::Asked {
      who: Who {
        agent: "Codex".into(),
        helper_of: None,
        helper: None,
      },
      question: Question::Choices(Vec::new()),
    };
    let changed = What::Changed(Changed {
      call: "1".into(),
      files: Vec::new(),
    });
    let handed_on = helped(HelperNews::Begun {
      by: Begun {
        agent: "DeepSeek".into(),
        account: "a".into(),
        model: None,
        effort: None,
      },
      name: "tests".into(),
      task: "Run the tests.".into(),
      call: "1".into(),
    });
    for done in [asked, changed, handed_on, What::Step(Step::Text("Hello.".into()))] {
      let told = told_again(done);
      assert!(told.starts_with(CUT_OFF), "{told}");
    }
  }

  #[test]
  fn conversation_history_does_not_say_that_somebody_had_to_ask_again() {
    let retry = |attempt| {
      What::Step(Step::Retry {
        attempt,
        of: Some(11),
        at: 0,
      })
    };
    let hello = What::Step(Step::Text("Hello.".into()));
    let turn = |steps: Vec<What>| {
      let ends = [What::Ended(Ended::Stopped)];
      [said("Hi."), begun("Codex")].into_iter().chain(steps).chain(ends)
    };
    let quiet = told_after(turn(vec![hello.clone()]));
    assert_eq!(told_after(turn(vec![retry(2), retry(3), hello])), quiet);
    // Nor does it show that the agent has got anything.
    let own = [said("Hi."), begun("Claude Code"), retry(2), What::Ended(Ended::Stopped)];
    assert!(told_after(own).contains("[User]\nHi.\n"));
  }

  #[test]
  fn conversation_history_that_is_too_long_loses_its_beginning() {
    let written_in = |full: usize, texts: &[&str]| {
      let item = |text: &&str| Item::new("Codex".into(), (*text).into(), Kind::Words);
      let mut items = texts.iter().map(item).collect();
      let mut room = Room { full, shortened: 0 };
      let cut = fit(&mut items, &mut room);
      written(&items, cut)
    };
    let texts = ["first", "second", "third"];
    assert_eq!(written_in(0, &[]), "");
    assert_eq!(written_in(1000, &texts), "[Codex]\nfirst\nsecond\nthird\n");
    let left_out = "(What came before this is left out, because it is too long.)\n\n[Codex]\n";
    assert_eq!(written_in(35, &texts), format!("{left_out}second\nthird\n"));
    assert_eq!(written_in(3, &texts), format!("{left_out}... ird\n"));
    assert_eq!(written_in(5, &["Grüße"]), format!("{left_out}... üße\n"));
  }
  #[test]
  fn conversation_history_keeps_both_ends_of_a_text_that_is_shortened() {
    let mut text = "ü".repeat(1000);
    shorten(&mut text);
    assert_eq!(text, "ü".repeat(1000));
    text.push_str(&"ß".repeat(1000));
    shorten(&mut text);
    let note = "(... 1000 characters are left out here, because this could not be sent whole ...)";
    assert_eq!(text, format!("{}\n{note}\n{}", "ü".repeat(750), "ß".repeat(250)));
  }
}
