//! Whether a chat has all that happened in it, everything once and in its place.
//!
//! It is held against what else knows of it: the tool log, which the runner writes on another way, the messages that were
//! said, and what somebody else has heard of the same chat.

use std::collections::BTreeMap;
use std::mem;

use serde_json::Value;
use simpleharness_core::tools::log::Record;
use simpleharness_link::chat::{Entry, What};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step, ToolAnswer, ToolCall};

use super::super::model::Say;
use super::super::verdict::{self, Evidence};

/// What speaks against a chat in which these messages were said, each to this agent, and in which one runner did all the
/// work.
pub fn doubts(seen: &Evidence, said: &[(&str, &str)]) -> Vec<String> {
  let (calls, misplaced) = calls(seen.entries);
  let mut doubts = verdict::doubts(seen);
  doubts.extend(uncounted(seen.entries));
  doubts.extend(unsaid(seen.entries, said));
  doubts.extend(misplaced);
  let parts = parts(seen.entries);
  doubts.extend(unspoken(&parts));
  doubts.extend(unhanded(&parts, &calls));
  doubts.extend(untold(&calls, seen.log));
  doubts
}

/// The numbers say whether an entry is missing, whatever it is: each counts one, and a text its bytes. Only a new runner
/// leaves some out, before it adds something.
fn uncounted(entries: &[Entry]) -> Vec<String> {
  // `next` is what an entry that counts nothing would have.
  let (mut last, mut next, mut doubts) = (0, 0, Vec::new());
  for entry in entries {
    let number = entry.number;
    next += text(&entry.what).map_or(1, |(_, text)| text.len() as u64);
    if is_context(&entry.what) && number > next {
      continue; // a text may have been put together around it, so the next one shows whether something is missing
    }
    if number > next {
      doubts.push(format!(
        "Something is missing in the chat between its entries {last} and {number}."
      ));
    } else if number < next {
      doubts.push(format!(
        "Entry {number} of the chat came after entry {last}, where {next} was to come."
      ));
    }
    (last, next) = (number, number);
  }
  doubts
}

/// Whether it only tells how full a conversation is. That can come in the middle of a text.
fn is_context(what: &What) -> bool {
  let what = match what {
    What::Step(step) => step,
    What::Helped(Helped {
      what: HelperNews::Step(step),
      ..
    }) => step,
    _ => return false,
  };
  matches!(what, Step::Context(_))
}

/// The messages, and whose turn came after each.
fn unsaid(entries: &[Entry], said: &[(&str, &str)]) -> Option<String> {
  let mut turns: Vec<(&str, &str)> = Vec::new();
  for entry in entries {
    match &entry.what {
      What::Said(text) => turns.push((text, "")),
      What::Begun(begun) => match turns.last_mut() {
        Some((_, agent)) if agent.is_empty() => *agent = &begun.agent,
        _ => turns.push(("", &begun.agent)),
      },
      _ => {}
    }
  }
  if let Some(wrong) = turns.iter().zip(said).position(|(turn, said)| turn != said) {
    let number = wrong + 1;
    return Some(format!(
      "Message {number} of the chat is not what was said, or another agent answered it."
    ));
  }
  let (there, were) = (turns.len(), said.len());
  (there != were).then(|| format!("The chat has {there} messages or turns, and there were {were}."))
}

/// A call of a tool as the chat has it.
struct Call<'a> {
  agent: &'a str,
  /// Its number, if it is one.
  helper: Option<u32>,
  call: &'a ToolCall,
  /// The number of its entry, and of that of the answer.
  began: u64,
  over: Option<(u64, &'a ToolAnswer)>,
}

/// What the agent or one helper does from a beginning to an end.
struct Turn<'a> {
  agent: &'a str,
  /// Where its calls begin in the list of all.
  from: usize,
  has_usage: bool,
  has_session: bool,
}

/// Every call in the chat, and what of its turns is there twice or outside of them.
fn calls(entries: &[Entry]) -> (Vec<Call<'_>>, Vec<String>) {
  let (mut calls, mut doubts) = (Vec::<Call>::new(), Vec::new());
  // The agent that answers is `None`, and works beside its helper.
  let mut open: BTreeMap<Option<u32>, Turn> = BTreeMap::new();
  for entry in entries {
    let number = entry.number;
    let Some((helper, what)) = doing(&entry.what) else {
      continue;
    };
    if let Doing::Begins(agent) = what {
      let turn = Turn {
        agent,
        from: calls.len(),
        has_usage: false,
        has_session: false,
      };
      if open.insert(helper, turn).is_some() {
        doubts.push(format!(
          "{agent} begins with entry {number} of the chat, and its turn before that is not over."
        ));
      }
      continue;
    }
    let Some(turn) = open.get_mut(&helper) else {
      doubts.push(format!("Entry {number} of the chat belongs to no turn."));
      continue;
    };
    let agent = turn.agent;
    let its = calls.iter_mut().skip(turn.from).filter(|call| call.helper == helper);
    let twice = match what {
      Doing::Step(Step::ToolCall(call)) => {
        let is_known = its.map(|known| &known.call.id).any(|id| *id == call.id);
        calls.push(Call {
          agent,
          helper,
          call,
          began: number,
          over: None,
        });
        is_known
      }
      Doing::Step(Step::ToolResult { id, answer }) => {
        let call = its.into_iter().find(|call| call.call.id == *id);
        if call.is_none() {
          doubts.push(format!(
            "Entry {number} of the chat answers a call of {agent} that is not there."
          ));
        }
        call.is_some_and(|call| call.over.replace((number, answer)).is_some())
      }
      Doing::Step(Step::Usage(_)) => mem::replace(&mut turn.has_usage, true),
      Doing::Step(Step::Session(_)) => mem::replace(&mut turn.has_session, true),
      Doing::Ends(ended) => {
        // A turn that was cut off can have left some.
        for call in its.filter(|call| *ended == Ended::Done && call.over.is_none()) {
          doubts.push(format!(
            "A call of `{}` by {agent} has no answer in the chat.",
            call.call.tool
          ));
        }
        open.remove(&helper);
        false
      }
      Doing::Step(Step::Text(_) | Step::Context(_) | Step::Retry { .. }) | Doing::Begins(_) => false,
    };
    if twice {
      doubts.push(format!(
        "Entry {number} of the chat is there twice in a turn of {agent}."
      ));
    }
  }
  let helpers = open.into_iter().filter(|(helper, _)| helper.is_some());
  // `verdict` says it of the agent itself.
  doubts.extend(helpers.map(|(_, turn)| format!("The end of what {} did as a helper is missing.", turn.agent)));
  (calls, doubts)
}

enum Doing<'a> {
  Begins(&'a str),
  Step(&'a Step),
  Ends(&'a Ended),
}

/// What the agent does in an entry, or the helper with this number.
fn doing(what: &What) -> Option<(Option<u32>, Doing<'_>)> {
  Some(match what {
    What::Begun(begun) => (None, Doing::Begins(&begun.agent)),
    What::Step(step) => (None, Doing::Step(step)),
    What::Ended(ended) => (None, Doing::Ends(ended)),
    What::Helped(Helped { helper, what }) => {
      let what = match what {
        HelperNews::Begun { by, .. } => Doing::Begins(&by.agent),
        HelperNews::Step(step) => Doing::Step(step),
        HelperNews::Ended(ended) => Doing::Ends(ended),
      };
      (Some(*helper), what)
    }
    _ => return None,
  })
}

/// What stands in a chat one behind the other, as far as a script knows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
  Call,
  Answer,
  /// Whole, in however many pieces it came.
  Text(String),
}

/// What the agent did in a turn, or a helper for a task.
pub struct Part<'a> {
  pub agent: &'a str,
  /// Its number, if it is one.
  pub helper: Option<u32>,
  pub acts: Vec<Act>,
  pub is_done: bool,
  /// The id of the call that handed it on, if it is a task.
  call: Option<&'a str>,
  /// The numbers of its first entry and its last.
  began: u64,
  last: u64,
}

/// Every turn and every task of a helper, in the order in which they began.
pub fn parts(entries: &[Entry]) -> Vec<Part<'_>> {
  let mut parts: Vec<Part> = Vec::new();
  for entry in entries {
    let Some((helper, what)) = doing(&entry.what) else {
      continue;
    };
    if let Doing::Begins(agent) = what {
      let call = match &entry.what {
        What::Helped(Helped {
          what: HelperNews::Begun { call, .. },
          ..
        }) => Some(call.as_str()),
        _ => None,
      };
      parts.push(Part {
        agent,
        helper,
        acts: Vec::new(),
        is_done: false,
        call,
        began: entry.number,
        last: entry.number,
      });
      continue;
    }
    let Some(part) = parts.iter_mut().rfind(|part| part.helper == helper) else {
      continue; // `calls` says that it belongs to none
    };
    part.last = entry.number;
    match (what, part.acts.last_mut()) {
      (Doing::Step(Step::Text(more)), Some(Act::Text(text))) => text.push_str(more),
      (Doing::Step(Step::Text(text)), _) => part.acts.push(Act::Text(text.clone())),
      (Doing::Step(Step::ToolCall(_)), _) => part.acts.push(Act::Call),
      (Doing::Step(Step::ToolResult { .. }), _) => part.acts.push(Act::Answer),
      (Doing::Ends(ended), _) => part.is_done = *ended == Ended::Done,
      _ => {}
    }
  }
  parts
}

impl Part<'_> {
  fn ends_with_words(&self) -> bool {
    matches!(self.acts.last(), Some(Act::Text(text)) if !text.trim().is_empty())
  }

  /// Its last words before its last call, and all that it said since. The runner tells the agent of a helper the second,
  /// or if that is nothing, the first.
  fn words(&self) -> (String, String) {
    let between_calls = self.acts.split(|act| *act == Act::Call);
    let mut said: Vec<String> = between_calls.map(|acts| texts(acts).collect()).collect();
    let last = said.pop().unwrap_or_default();
    let before = said.into_iter().rfind(|said| !said.trim().is_empty());
    (before.unwrap_or_default(), last)
  }
}

fn texts(acts: &[Act]) -> impl Iterator<Item = &str> {
  acts.iter().filter_map(|act| match act {
    Act::Text(text) => Some(text.as_str()),
    Act::Call | Act::Answer => None,
  })
}

/// Whoever comes to the end of its work says something there, for the messages here want that. No log knows of it, and the
/// numbers show no text that was lost before it got one.
fn wordless(agent: &str) -> String {
  format!("{agent} said nothing at the end, or the chat does not have it there.")
}

/// The turns of the agents themselves that ended without a word.
fn unspoken(parts: &[Part]) -> Vec<String> {
  let turns = parts.iter().filter(|part| part.helper.is_none() && part.is_done);
  let silent = turns.filter(|part| !part.ends_with_words());
  silent.map(|part| wordless(part.agent)).collect()
}

/// What of the tasks of helpers does not go with the calls of `delegate`: how many they are, where they stand, and what the
/// agent was told of them.
fn unhanded(parts: &[Part], calls: &[Call]) -> Vec<String> {
  let handed_on: Vec<_> = calls
    .iter()
    .filter(|call| call.helper.is_none() && call.call.tool == "delegate")
    .collect();
  // One that failed came to nothing: no helper has done the task to its end.
  let came_to = handed_on
    .iter()
    .filter(|call| call.over.is_some_and(|(_, answer)| !answer.failed))
    .count();
  let done = parts
    .iter()
    .filter(|part| part.helper.is_some() && part.is_done)
    .count();
  let mut doubts = Vec::new();
  if done > came_to {
    doubts.push(format!(
      "Helpers have done {done} tasks, for {came_to} that were handed on."
    ));
  }
  for task in parts.iter().filter(|part| part.helper.is_some()) {
    let agent = task.agent;
    // More than one if there are several turns, for the ids are those of a turn.
    let its: Vec<_> = handed_on
      .iter()
      .filter(|call| Some(&*call.call.id) == task.call)
      .collect();
    if its.is_empty() {
      doubts.push(format!(
        "What {agent} did as a helper names a call of `delegate` that is not in the chat."
      ));
      continue;
    }
    if !task.is_done {
      continue;
    }
    let its: Vec<_> = its
      .into_iter()
      .filter_map(|call| Some((call.began, call.over?)))
      .filter(|(_, (_, answer))| !answer.failed)
      .collect();
    if !its
      .iter()
      .any(|(began, (over, _))| *began < task.began && task.last < *over)
    {
      doubts.push(format!(
        "What {agent} did as a helper does not stand between a call of `delegate` and its answer."
      ));
    }
    let is_told_as_silent = its.iter().any(|(_, (_, answer))| answer.text.contains(WITHOUT_A_WORD));
    if !task.ends_with_words() && !is_told_as_silent {
      doubts.push(wordless(agent));
    } else if !its.iter().any(|(_, (_, answer))| passes_on(&answer.text, task)) {
      doubts.push(format!(
        "What {agent} said at the end as a helper is not what its agent was told."
      ));
    }
  }
  doubts
}

/// Words of the answer of `delegate`, as `helpers.rs` puts it together. A test holds them against that.
pub const WITH_WORDS: &str = "It says:";
pub const WITHOUT_A_WORD: &str = "is done, and ended without a word.";
pub const WORDS_BEFORE: &str = "Before its last step it had said:";
pub const LEFT_OUT: &str = "KB in the middle are left out here.";
/// How much of an answer is compared of which the middle is left out. The beginning goes on for longer than that.
const COMPARED: usize = 16 * 1024;

/// Whether this answer has all that the helper said, and nothing else.
fn passes_on(answer: &str, task: &Part) -> bool {
  let (before, last) = task.words();
  let (told, said) = match last.trim().is_empty() {
    false => (answer.split_once(WITH_WORDS), last),
    true if answer.contains(WITHOUT_A_WORD) => (answer.split_once(WORDS_BEFORE), before),
    true => return false,
  };
  let told = in_one_line(told.map_or("", |(_, told)| told));
  let said = in_one_line(&said);
  match told.contains(LEFT_OUT) {
    true => told.starts_with(&said[..said.floor_char_boundary(COMPARED)]),
    false => told == said,
  }
}

/// For comparing: a program may break the lines of a text anew.
fn in_one_line(text: &str) -> String {
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a scripted model does, in each of its turns. A text ends one.
pub fn written(script: &[Say]) -> Vec<Vec<Act>> {
  let turns = script.split_inclusive(|say| matches!(unheld(say), Say::Text(_) | Say::Pieces(_)));
  let acts = |say| match unheld(say) {
    Say::Text(text) | Say::Pieces(text) => vec![Act::Text(text.clone())],
    _ => vec![Act::Call, Act::Answer],
  };
  turns.map(|turn| turn.iter().flat_map(acts).collect()).collect()
}

/// It does not matter what the model waits for before it says this.
fn unheld(say: &Say) -> &Say {
  match say {
    Say::After(_, say) => say,
    say => say,
  }
}

/// What the chat has otherwise than the scripts, which are those of each agent in the order in which they began. A script
/// knows every text, and where it belongs.
pub fn misspoken(entries: &[Entry], scripts: &[(&str, Vec<Act>)]) -> Vec<String> {
  let parts = parts(entries);
  let mut doubts = Vec::new();
  let (there, were) = (parts.len(), scripts.len());
  if there != were {
    doubts.push(format!(
      "The chat has {there} turns and tasks of helpers, and the scripts have {were}."
    ));
  }
  for (part, (agent, acts)) in parts.iter().zip(scripts) {
    if part.agent == *agent && part.acts == *acts {
      continue;
    }
    for text in texts(acts) {
      let how = match texts(&part.acts).map(|there| there.matches(text).count()).sum() {
        0 => "is not in the chat",
        1 => "is not where it belongs in the chat",
        2.. => "is in the chat more than once",
      };
      doubts.push(format!("What the model of {agent} said {how}: \"{text}\""));
    }
  }
  doubts
}

/// The calls in the log that the chat does not have, or in another order. `verdict` has looked for those of the chat in
/// the log.
fn untold(calls: &[Call], log: &[Record]) -> Vec<String> {
  let (mut left, mut found, mut doubts) = (Vec::from_iter(calls), Vec::new(), Vec::new());
  for (place, record) in log.iter().filter(|record| !record.begun).enumerate() {
    match left.iter().position(|call| is_in(record, call)) {
      Some(call) => found.push((place, left.remove(call))),
      None => doubts.push(format!(
        "The tool log has a call of `{}` by {} that is not in the chat, or is another one there.",
        record.tool, record.agent
      )),
    }
  }
  for (place, call) in &found {
    // Calls at the same time come in any order, but one that had its answer before this one was made comes before it.
    let is_later = |(other_place, other): &(usize, &Call)| {
      let had_answer = other.over.is_some_and(|(over, _)| over < call.began);
      (other.agent, other.helper) == (call.agent, call.helper) && had_answer && other_place > place
    };
    if found.iter().any(is_later) {
      doubts.push(format!(
        "The call of `{}` by {} with entry {} of the chat has another place in the tool log.",
        call.call.tool, call.agent, call.began
      ));
    }
  }
  doubts
}

/// Whether this can be the record of the call.
fn is_in(record: &Record, call: &Call) -> bool {
  let Some((_, answer)) = call.over else { return false };
  // Without arguments the one has nothing there and the other an empty object.
  let given = |arguments: &Value| match arguments {
    Value::Null => Value::Object(Default::default()),
    given => given.clone(),
  };
  record.agent == call.agent
    && record.helper_of.is_some() == call.helper.is_some()
    && record.tool == call.call.tool
    && given(&record.arguments) == given(&call.call.arguments)
    && record.failed == answer.failed
    // The log has only the beginning. An agent may put a refusal into words of its own.
    && (answer.failed || answer.text.trim_start().starts_with(record.answer.trim()))
}

/// The entries with the pieces of each text put together: they come as they were said or as they were saved. How full a
/// conversation is goes, or it would cut a text for the one and not for the other.
fn joined(entries: &[Entry]) -> Vec<Entry> {
  let mut joined: Vec<Entry> = Vec::new();
  for entry in entries.iter().filter(|entry| !is_context(&entry.what)) {
    if let Some(last) = joined.last_mut()
      && let (Some((whose, _)), Some((same, more))) = (text(&last.what), text(&entry.what))
      && whose == same
    {
      if let Some(text) = text_mut(&mut last.what) {
        text.push_str(more);
      }
      last.number = entry.number;
    } else {
      joined.push(entry.clone());
    }
  }
  joined
}

/// What speaks against it that this is one chat: first what somebody heard who left in the middle, then all of it.
pub fn goes_on(heard: &[Entry], all: &[Entry]) -> Option<String> {
  let (heard, all) = (joined(heard), joined(all));
  let Some((last, before)) = heard.split_last() else {
    return Some("The window that was ended had heard nothing.".into());
  };
  if let Some(other) = first_other(before, &all) {
    return Some(format!(
      "What the window that was ended had heard as entry {other} is another one now, or gone."
    ));
  }
  let is_there = all
    .get(before.len())
    .is_some_and(|entry| match (text(&entry.what), text(&last.what)) {
      // It may have heard only a part of it.
      (Some((whose, all)), Some((same, part))) => whose == same && all.starts_with(part),
      _ => entry == last,
    });
  (!is_there).then(|| {
    format!(
      "The last that the window that was ended had heard, entry {}, is not in the chat now.",
      last.number
    )
  })
}

/// What speaks against it that two looks at a chat from its beginning have shown the same.
pub fn is_same(first: &[Entry], second: &[Entry]) -> Option<String> {
  let (first, second) = (joined(first), joined(second));
  let other = first_other(&first, &second).or_else(|| first_other(&second, &first));
  other.map(|other| format!("Entry {other} of the chat was another one, or not there, at the second look."))
}

/// The number of the first entry that is another one in `all`, or is missing there.
fn first_other(entries: &[Entry], all: &[Entry]) -> Option<u64> {
  let mut entries = entries.iter().enumerate();
  let other = entries.find(|(place, entry)| all.get(*place) != Some(entry));
  other.map(|(_, entry)| entry.number)
}

/// The text of an entry that is one, with the number of the helper who says it.
fn text(what: &What) -> Option<(Option<u32>, &str)> {
  match what {
    What::Step(Step::Text(text)) => Some((None, text)),
    What::Helped(Helped {
      helper,
      what: HelperNews::Step(Step::Text(text)),
    }) => Some((Some(*helper), text)),
    _ => None,
  }
}

fn text_mut(what: &mut What) -> Option<&mut String> {
  match what {
    What::Step(Step::Text(text)) => Some(text),
    What::Helped(Helped {
      what: HelperNews::Step(Step::Text(text)),
      ..
    }) => Some(text),
    _ => None,
  }
}

/// What was said until then in a request to a model, whichever API it is of.
pub fn conversation(request: &Value) -> &Value {
  let parts = ["messages", "input"].map(|part| &request[part]);
  let [messages, input] = parts;
  if messages.is_null() { input } else { messages }
}

/// Whether the scripted model of this agent was asked the same thing twice. The runner would then have done a part of its
/// work once more.
pub fn asked_twice(agent: &str, requests: &[Value]) -> Option<String> {
  let mut asked = requests.iter().map(conversation).enumerate();
  let twice = asked.any(|(place, asked)| requests[..place].iter().any(|before| conversation(before) == asked));
  twice.then(|| format!("The model of {agent} was asked the same thing twice."))
}
