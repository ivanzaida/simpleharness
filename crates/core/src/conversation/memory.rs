use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use simpleharness_link::chat::{Begun, ChatId, Entry, Question, Reply, What};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{Goal, State as GoalState};
use simpleharness_link::memory::{About, Background, Memory, SaidBefore, Written};
use simpleharness_link::question::{PlanReply, ProposedPlan};
use simpleharness_link::turn::{Helped, HelperNews, Step, Usage};
use simpleharness_link::visible::written_out;

use super::changes::Files;
use super::database::{between, raw, sql};
use super::history::{History, StillToTell, shortened_to};
use super::kind::{self, Kind};
use crate::commands::{Commands, SoFar};

/// In bytes, some 15,000 tokens. Every agent has the memory in each of its requests.
const MOST_SAID: usize = 60_000;
const MOST_FILES_TOLD: usize = 300;
const MOST_WORDS: usize = 3000;

const DECIDED: &str = "Decided";
const DID_NOT_WORK: &str = "Did not work";
const FOUND_OUT: &str = "Found out";
const STANDS: &str = "Where the work stands";

pub type Cover = Arc<dyn Fn(String) -> String + Send + Sync>;

pub trait Around: Send + Sync + 'static {
  fn tasks(&self) -> Vec<(u32, String)> {
    Vec::new()
  }

  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    Box::pin(async { Ok(Arc::new(|text| text) as Cover) })
  }

  fn forget_what_was_read(&self) {}
}

impl Around for () {}

pub(super) fn request(keep: &str, is_wanted: bool) -> String {
  let why = match is_wanted {
    true => "the user wants the memory of this chat written now",
    false => "your context is nearly full, so the memory of this chat is written now",
  };
  let keep = match keep {
    "" => String::new(),
    keep => format!("This is what the user has said about what to keep:\n\n{keep}\n\n"),
  };
  format!(
    "[This comes from the app that you are in: {why}.]\n\n\
     You write a part of it, for yourself and for every other agent of this chat. After that all of you go on with nothing but \
     the memory: what is not in it can only be looked up. It is made of the memory that you were told before, if there was one, \
     and of all that came since, also of what others have done here. Take over from the old one what still counts.\n\n\
     The app itself puts into it, word for word, what the user has written, the plan that they have approved, their goal, the \
     names of the changed files, and what works in the background. So do not repeat these. Only what a skill or another \
     command has told you besides is not in it, and is told again just as long as its turn goes on: if some of it still counts \
     after that, write it down.\n\n\
     Use these four headings, exactly as they stand here, and leave none out:\n\n\
     ## {DECIDED}\nWhat was decided, by the user or by you, and why.\n\n\
     ## {DID_NOT_WORK}\nWhat was tried and did not work, and why, so that nobody tries it again.\n\n\
     ## {FOUND_OUT}\nWhat was found out and is still needed: names, places, numbers, commands, how things hang together.\n\n\
     ## {STANDS}\nWhat is done, what you were in the middle of, and what comes next.\n\n\
     {keep}Use {MOST_WORDS} words at most. If something is not certain, say that. Leave out every key and password. Answer with \
     this alone: do not go on with the work, and do not call a tool, for none runs now."
  )
}

pub(super) fn read(text: &str) -> Written {
  let mut parts = [const { String::new() }; 4];
  let mut at = 3;
  for line in text.lines() {
    match heading(line) {
      Some(nth) => at = nth,
      None => {
        parts[at].push_str(line);
        parts[at].push('\n');
      }
    }
  }
  let [decided, did_not_work, found_out, stands] = parts.map(|part| part.trim().to_owned());
  Written {
    decided,
    did_not_work,
    found_out,
    stands,
  }
}

/// Models write a heading in bold or with a colon as well.
fn heading(line: &str) -> Option<usize> {
  let bare = line.trim().trim_matches(['#', '*', ':', ' ']);
  let is_marked = line.trim_start().starts_with(['#', '*']) || line.trim_end().ends_with(':');
  let names = [DECIDED, DID_NOT_WORK, FOUND_OUT, STANDS];
  let nth = names.iter().position(|name| name.eq_ignore_ascii_case(bare))?;
  (is_marked || bare == line.trim()).then_some(nth)
}

pub(super) struct Parts {
  pub written: Written,
  pub goal: Option<Goal>,
  pub files: Arc<Files>,
  pub tasks: Vec<(u32, String)>,
  pub usage: Option<Usage>,
  pub commands: Arc<dyn Commands>,
  pub spelled_out: Option<SpelledOut>,
}

#[derive(Clone)]
pub(super) struct SpelledOut {
  pub number: u64,
  pub text: String,
}

/// Anew from the whole chat each time, so that nothing of it wears off.
pub(super) fn make(look: &Connection, chat: ChatId, parts: Parts, cover: &Cover) -> rusqlite::Result<Memory> {
  let of_chat = OfChat::look_up(look, chat)?;
  let all = of_chat.said.into_iter().map(|said| SaidBefore {
    text: cover(said.text),
    command: said.command.map(|command| match command {
      Command::Skill { name, file } => Command::Skill {
        name: cover(name),
        file: cover(file),
      },
      other => other,
    }),
    ..said
  });
  let (said, left_out) = newest(all.collect());
  // What came before the last memory is in that one.
  let mut history = History::of("", "", None, 0, false);
  between(look, chat, last(look, chat)?.saturating_sub(1), u64::MAX, |entry| {
    // The history shortens what the app has said, and half a secret is not found.
    history.add(covered_entry(&entry, cover).unwrap_or(entry));
  })?;
  let StillToTell {
    about,
    is_from_memory,
    in_next_turn,
  } = history.what_is_still_to_tell();
  let about = about.map(|about| match is_from_memory {
    // It is spelled out and shortened already. To do so again would cut into what a skill says.
    true => covered(about, cover),
    false => spelled_out(about, &parts, cover),
  });
  let tasks = parts.tasks.into_iter().map(|(id, command)| Background::Task {
    id,
    command: cover(command),
  });
  let helpers = of_chat
    .helpers
    .into_iter()
    .map(|(id, (name, agent))| Background::Helper {
      id,
      name: cover(name),
      agent,
    });
  let Written {
    decided,
    did_not_work,
    found_out,
    stands,
  } = parts.written;
  let goal = parts.goal.filter(|goal| goal.state != GoalState::Reached);
  Ok(Memory {
    said,
    left_out,
    about,
    still_to_tell: cover(in_next_turn),
    plan: of_chat.plan.map(|ProposedPlan { title, plan }| ProposedPlan {
      title: cover(title),
      plan: cover(plan),
    }),
    goal: goal.map(|goal| cover(goal.condition)),
    changed_files: parts
      .files
      .shown()
      .iter()
      .map(|file| cover(written_out(&file.path).into()))
      .collect(),
    background: tasks.chain(helpers).collect(),
    written: Written {
      decided: cover(decided),
      did_not_work: cover(did_not_work),
      found_out: cover(found_out),
      stands: cover(stands),
    },
    usage: parts.usage,
  })
}

/// `None` if it cannot be told without what is hidden. A piece of a text stays as it is, for the secret can go on in the next one.
pub(super) fn covered_entry(entry: &Entry, cover: &Cover) -> Option<Entry> {
  let mut value = serde_json::to_value(entry).ok()?;
  if !is_piece(&entry.what) {
    cover_texts(&mut value, cover);
  }
  serde_json::from_value(value).ok()
}

fn is_piece(what: &What) -> bool {
  let (What::Step(step)
  | What::Helped(Helped {
    what: HelperNews::Step(step),
    ..
  })) = what
  else {
    return false;
  };
  matches!(step, Step::Text(_) | Step::Thought(_))
}

/// Whether something had to be hidden. The names of the fields stay.
pub(super) fn cover_texts(value: &mut Value, cover: &Cover) -> bool {
  match value {
    Value::String(text) => {
      let covered = cover(text.clone());
      let is_other = covered != *text;
      *text = covered;
      is_other
    }
    Value::Array(all) => all.iter_mut().fold(false, |had, one| cover_texts(one, cover) | had),
    Value::Object(all) => all.values_mut().fold(false, |had, one| cover_texts(one, cover) | had),
    _ => false,
  }
}

fn covered(about: About, cover: &Cover) -> About {
  About {
    text: cover(about.text),
    app_said: cover(about.app_said),
    said_first: cover(about.said_first),
    ..about
  }
}

fn spelled_out(mut about: About, parts: &Parts, cover: &Cover) -> About {
  let command = about.command.take_if(|command| *command != Command::Plan);
  let text = command.map(|command| {
    let as_told = parts.spelled_out.as_ref().filter(|told| told.number == about.number);
    if let Some(told) = as_told {
      return told.text.clone();
    }
    // The runner was started again since.
    let so_far = SoFar {
      changed_files: parts.files.shown(),
      ..SoFar::default()
    };
    let told = parts.commands.told(&command, &about.text, &so_far).ok();
    told
      .or_else(|| with_skill(&about.text, Some(&command)))
      .unwrap_or_else(|| about.text.clone())
  });
  // First, for a secret that was cut in two is not found.
  let about = covered(about, cover);
  let mut short = about.text.clone();
  shortened_to(&mut short, MOST_SAID);
  let text = match text.map(|text| cover(text)) {
    Some(text) => match text.strip_prefix(&about.text) {
      Some(rest) => short + rest,
      None => text,
    },
    None => short,
  };
  About { text, ..about }
}

fn newest(mut said: Vec<SaidBefore>) -> (Vec<SaidBefore>, usize) {
  if let Some(last) = said.last_mut() {
    shortened_to(&mut last.text, MOST_SAID);
  }
  // With the note that something is left out it can be a little more.
  let mut room = said.last().map_or(0, |last| last.text.len()).max(MOST_SAID);
  let fit = said.iter().rev().take_while(|said| {
    let has_room = said.text.len() <= room;
    room = room.saturating_sub(said.text.len());
    has_room
  });
  let left_out = said.len() - fit.count();
  (said.split_off(left_out), left_out)
}

#[derive(Default)]
struct OfChat {
  said: Vec<SaidBefore>,
  plan: Option<ProposedPlan>,
  helpers: BTreeMap<u32, (String, String)>,
}

impl OfChat {
  fn look_up(look: &Connection, chat: ChatId) -> rusqlite::Result<Self> {
    let (mut found, mut shown) = (Self::default(), HashMap::new());
    raw(look, chat, 0, |number, entry| {
      let is_wanted = matches!(
        Kind::of(entry),
        Kind::Said
          | Kind::SaidMeanwhile
          | Kind::Asked
          | Kind::Answered
          | Kind::Helped(_, kind::Helped::Begun | kind::Helped::Ended)
      );
      let Some(entry) = is_wanted.then(|| serde_json::from_str::<Entry>(entry).ok()).flatten() else {
        return true;
      };
      match entry.what {
        What::Said(text) | What::SaidMeanwhile(text) if entry.planned_by.is_none() => found.said.push(SaidBefore {
          number,
          text,
          pictures: entry.pictures,
          command: entry.command,
        }),
        What::Asked {
          question: Question::Plan(plan),
          ..
        } => _ = shown.insert(number, plan),
        What::Answered {
          question,
          reply: Reply::Plan(PlanReply::Start { .. }),
        } => found.plan = shown.remove(&question).or(found.plan.take()),
        What::Helped(Helped { helper, what }) => match what {
          HelperNews::Begun { by, name, .. } => _ = found.helpers.insert(helper, (name, by.agent)),
          _ => _ = found.helpers.remove(&helper),
        },
        _ => {}
      }
      true
    })?;
    Ok(found)
  }
}

/// 0 if there is none.
pub(super) fn last(look: &Connection, chat: ChatId) -> rusqlite::Result<u64> {
  const MEMORY: &str = r#""what":{"compacted":{"memory":"#;
  // Only the first `what` is that of the entry.
  let find = r#"SELECT coalesce(max(number), 0) FROM chat_entries
                WHERE chat = ?1 AND substr(entry, instr(entry, '"what":'), length(?2)) = ?2"#;
  look.query_row(find, params![sql(chat), MEMORY], |row| {
    row.get(0).map(i64::unsigned_abs)
  })
}

/// `None` if the memory is 0.
pub(super) fn last_written_by(look: &Connection, chat: ChatId, memory: u64) -> rusqlite::Result<Option<Begun>> {
  const COMPACTS: &str = r#""what":{"compacts":"#;
  let find = r#"SELECT entry FROM chat_entries
                WHERE chat = ?1 AND number < ?3 AND substr(entry, instr(entry, '"what":'), length(?2)) = ?2
                ORDER BY number DESC LIMIT 1"#;
  let found = look.query_row(find, params![sql(chat), COMPACTS, sql(memory)], |row| row.get(0));
  let found: Option<String> = found.optional()?;
  let entry = found.and_then(|entry| serde_json::from_str::<Entry>(&entry).ok());
  Ok(entry.and_then(|entry| match entry.what {
    What::Compacts { by, .. } => Some(by),
    _ => None,
  }))
}

pub(super) fn with_skill(text: &str, command: Option<&Command>) -> Option<String> {
  match command {
    Some(Command::Skill { name, file }) => Some(format!("{text}\n(with the skill `{name}`, which is in `{file}`)")),
    _ => None,
  }
}

pub(super) fn told(memory: &Memory) -> String {
  let mut text = String::new();
  let mut part = |heading: &str, words: &str| {
    if !words.is_empty() {
      let gap = if text.is_empty() { "" } else { "\n\n" };
      let _ = write!(text, "{gap}## {heading}\n\n{words}");
    }
  };
  let left_out = match memory.left_out {
    0 => String::new(),
    count => format!("(There is no room for the {count} oldest. `chat_history` has them.)\n\n"),
  };
  let said = memory.said.iter().map(|said| {
    let pictures = match said.pictures.len() {
      0 => String::new(),
      1 => "\n(with a picture)".into(),
      count => format!("\n(with {count} pictures)"),
    };
    let text = with_skill(&said.text, said.command.as_ref()).unwrap_or_else(|| said.text.clone());
    format!("<said>\n{text}{pictures}\n</said>")
  });
  let said = said.collect::<Vec<_>>().join("\n");
  part(
    "What the user has written, word for word, the oldest first",
    &format!("{left_out}{said}"),
  );
  if let Some(ProposedPlan { title, plan }) = &memory.plan {
    part(&format!("The plan that the user has approved: {title}"), plan);
  }
  part("The goal of the user", memory.goal.as_deref().unwrap_or_default());
  let mut files: Vec<_> = memory
    .changed_files
    .iter()
    .take(MOST_FILES_TOLD)
    .map(|path| format!("- {path}"))
    .collect();
  let more = memory.changed_files.len().saturating_sub(MOST_FILES_TOLD);
  files.extend((more > 0).then(|| format!("- and {more} more")));
  part("The files that were changed in this chat", &files.join("\n"));
  let background = memory.background.iter().map(|works| match works {
    Background::Task { id, command } => format!("- Task {id}: `{command}`"),
    Background::Helper { id, name, agent } => format!("- Helper {id}, {agent}: {name}"),
  });
  let background: Vec<_> = background.collect();
  part("What went on in the background at that time", &background.join("\n"));
  part(DECIDED, &memory.written.decided);
  part(DID_NOT_WORK, &memory.written.did_not_work);
  part(FOUND_OUT, &memory.written.found_out);
  part(STANDS, &memory.written.stands);
  text
}

#[cfg(test)]
mod tests {
  use simpleharness_link::question::Who;
  use simpleharness_link::woken::{OfTask, TaskEnd};

  use super::super::woken::words as woken;
  use super::*;

  #[test]
  fn memory_is_read_from_what_an_agent_writes() {
    let text = "Here it is.\n\n## Decided\nBy blocks.\n- and why\n\n**Did not work:**\nBy lines.\n\nFound out\nPort 7.\n\n\
                ### Where the work stands\nHalf done.\nDecided things are done.";
    let written = Written {
      decided: "By blocks.\n- and why".into(),
      did_not_work: "By lines.".into(),
      found_out: "Port 7.".into(),
      stands: "Here it is.\n\nHalf done.\nDecided things are done.".into(),
    };
    assert_eq!(read(text), written);
    // One that has not kept to it has still said something.
    let written = Written {
      stands: "All is well.".into(),
      ..Written::default()
    };
    assert_eq!(read("All is well.\n"), written);
  }

  #[test]
  fn memory_has_no_half_of_a_secret_in_what_the_app_has_shortened() {
    let secret = "made-up/Value.4711";
    let cover: Cover = Arc::new(move |text| text.replace(secret, "[hidden]"));
    let entry = |what| Entry {
      number: 1,
      at: 0,
      what,
      thinking_since: None,
      pictures: Vec::new(),
      planned_by: None,
      command: None,
    };
    // Of 64 KB each half is told.
    let task = OfTask {
      task: 1,
      who: Who {
        agent: "Codex".into(),
        helper_of: None,
        helper: None,
        script: None,
      },
      call: "a".into(),
      command: "cargo test".into(),
      begun: 0,
      ended: Some(TaskEnd {
        code: 0,
        at: 1,
        left_running: false,
      }),
      lines: Vec::new(),
      more_lines: 0,
      printed: format!("{}{secret}{}", "a".repeat(32 * 1024 - 7), "b".repeat(70_000)),
    };
    let told = |entry: Entry| match entry.what {
      What::Woken(all) => woken::told(&all.iter().collect::<Vec<_>>(), false),
      what => panic!("{what:?}"),
    };
    let woken = entry(What::Woken(vec![task.into()]));
    assert!(cover(told(woken.clone())).contains("made-up"));
    assert!(!told(covered_entry(&woken, &cover).unwrap()).contains("made-up"));

    let piece = entry(What::Step(Step::Text(secret.into())));
    assert_eq!(covered_entry(&piece, &cover), Some(piece));
  }

  #[test]
  fn memory_leaves_out_the_oldest_words_if_all_are_too_long() {
    let said = |number, bytes| SaidBefore {
      number,
      text: "a".repeat(bytes),
      pictures: Vec::new(),
      command: None,
    };
    let numbers = |said: &[SaidBefore]| said.iter().map(|said| said.number).collect::<Vec<_>>();
    let (kept, left_out) = newest(vec![said(1, 10), said(2, 40_000), said(3, 30_000), said(4, 30_000)]);
    assert_eq!((numbers(&kept), left_out), (vec![3, 4], 2));
    let (kept, left_out) = newest(vec![said(1, 10), said(2, MOST_SAID + 1)]);
    assert_eq!((numbers(&kept), left_out), (vec![2], 1));
    assert!(
      kept[0].text.contains("characters are left out"),
      "{}",
      kept[0].text.len()
    );
    assert_eq!(newest(Vec::new()), (Vec::new(), 0));
  }
}
