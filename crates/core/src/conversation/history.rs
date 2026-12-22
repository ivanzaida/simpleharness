//! What an agent is told of a chat in which others have spoken.
//!
//! It is one text: who said what, and in a line each which tools were used on what. What the tools answered is left out:
//! the agent can look for itself, and much of it is no longer true.

use std::collections::HashMap;

use serde_json::Value;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Entry, Picture, Question, Reply, What};
use simpleharness_link::question::{Choice, Picked};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step, ToolCall};

/// In bytes, some 50,000 tokens. Every model that can work on a project has room for that beside its work.
const MOST_TOLD: usize = 200_000;
/// Of what a tool was used on.
const LONGEST_TARGET: usize = 200;

const NEW_HERE: &str = "This chat went on before you came to it. Here is what was said so far, the oldest first, and which \
                        tools were used on what.";
const BACK_AGAIN: &str = "Since you were last asked, others have worked in this chat. Here is what you missed, the \
                          oldest first, and which tools were used on what.";
const LOOK_AGAIN: &str = "Files may have changed by it, so read them before you rely on them.";

/// Collects what an agent has missed.
pub(super) struct History {
  is_back: bool,
  /// These are still the entries of a turn of its own.
  own: bool,
  /// Up to the last message.
  before: Vec<Item>,
  /// The last message of the person. Without one the agent has it already.
  message: Option<(String, Vec<Picture>)>,
  /// What was done about it so far.
  since: Vec<Item>,
  agent: String,
  helpers: HashMap<u32, String>,
  questions: HashMap<u64, Vec<Choice>>,
}

struct Item {
  who: String,
  text: String,
  kind: Kind,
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
  /// `last` is the last turn of the agent's own, if it has a conversation of its own. The entries after its beginning are
  /// then to be added, otherwise all.
  pub fn since(last: Option<u64>) -> Self {
    Self {
      is_back: last.is_some(),
      own: last.is_some(),
      before: Vec::new(),
      message: None,
      since: Vec::new(),
      agent: String::new(),
      helpers: HashMap::new(),
      questions: HashMap::new(),
    }
  }

  pub fn add(&mut self, entry: Entry) {
    if self.own {
      self.own = !matches!(entry.what, What::Ended(_));
      return;
    }
    let agent = self.agent.clone();
    match entry.what {
      What::Said(text) => {
        if let Some((text, pictures)) = self.message.take() {
          let text = match pictures.len() {
            0 => text,
            1 => format!("{text}\n(with a picture)"),
            count => format!("{text}\n(with {count} pictures)"),
          };
          self.before.push(Item {
            who: PERSON.into(),
            text,
            kind: Kind::Words,
          });
        }
        self.before.append(&mut self.since);
        self.message = Some((text, entry.pictures));
      }
      What::Begun(begun) => self.agent = begun.agent,
      What::Step(Step::Text(text)) => match self.since.last_mut() {
        Some(last) if last.kind == Kind::Words && last.who == agent => last.text.push_str(&text),
        _ => self.push(agent, text, Kind::Words),
      },
      What::Step(step) => self.used(agent, step),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { agent: name, .. } => {
          self.helpers.insert(helper, format!("{name}, helping {agent}"));
        }
        HelperNews::Step(step) => {
          let who = self.helpers.get(&helper).cloned();
          self.used(who.unwrap_or_else(|| format!("A helper of {agent}")), step);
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
      What::Withdrawn { .. } => {}
      What::Ended(ended) => {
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
    self.since.push(Item { who, text, kind });
  }

  /// The prompt, and the pictures that belong to it.
  pub fn told(self) -> (String, Vec<Picture>) {
    let mut room = MOST_TOLD;
    let mut written = |items: &[Item]| match items.iter().all(|item| item.kind == Kind::End) {
      true => String::new(),
      false => written(items, &mut room),
    };
    // What belongs to the message first, for it is worth more.
    let (begun, before) = (written(&self.since), written(&self.before));
    let Some((message, pictures)) = self.message else {
      let go_on = "Your last answer was cut off before it was finished.";
      let prompt = match begun.is_empty() {
        true => format!("{go_on} Go on where you stopped."),
        false => format!(
          "{go_on} Others then went on with it:\n\n<begun>\n{begun}</begun>\n\n{LOOK_AGAIN} See what is still to be done \
           for the user's last message, and finish it."
        ),
      };
      return (prompt, Vec::new());
    };
    let mut prompt = message;
    if !before.is_empty() {
      let intro = if self.is_back { BACK_AGAIN } else { NEW_HERE };
      prompt = format!(
        "{intro} {LOOK_AGAIN}\n\n<chat>\n{before}</chat>\n\nThis is the user's new message to you:\n\n{prompt}"
      );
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

/// The newest of them that fit into `room`, in their order.
fn written(items: &[Item], room: &mut usize) -> String {
  let size = |item: &Item| item.who.len() + item.text.len() + 5;
  let mut from = items.len();
  while let Some(item) = from.checked_sub(1).map(|index| &items[index])
    && size(item) <= *room
  {
    *room -= size(item);
    from -= 1;
  }
  let mut text = String::new();
  let mut speaker = None;
  if from > 0 {
    text.push_str("(What came before this is left out, because it is too long.)\n\n");
  }
  if from == items.len()
    && let Some(last) = items.last()
  {
    // One so long that nothing else has room. Its end is worth more than nothing.
    let cut = last.text.ceil_char_boundary(last.text.len().saturating_sub(*room));
    *room = 0;
    text.push_str(&format!("[{}]\n... {}\n", last.who, &last.text[cut..]));
  }
  for item in &items[from..] {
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

  #[test]
  fn conversation_history_that_is_too_long_loses_its_beginning() {
    let item = |text: &str| Item {
      who: "Codex".into(),
      text: text.into(),
      kind: Kind::Words,
    };
    let items = [item("first"), item("second"), item("third")];
    let written_in = |mut room| written(&items, &mut room);
    assert_eq!(written_in(1000), "[Codex]\nfirst\nsecond\nthird\n");
    let left_out = "(What came before this is left out, because it is too long.)\n\n[Codex]\n";
    assert_eq!(written_in(35), format!("{left_out}second\nthird\n"));
    assert_eq!(written_in(3), format!("{left_out}... ird\n"));
    assert_eq!(written(&[item("Grüße")], &mut 5), format!("{left_out}... üße\n"));
  }
}
