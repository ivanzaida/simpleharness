use std::fs;

use serde_json::{Value, json};
use simpleharness_core::tools::log::Record;

use super::arguments::Who;
use super::delegate::is_proven;
use super::model::Say;
use super::{AGENT, record};
use notice::{Notice, Texts, texts_in};

#[path = "../../../src/bin/prove/switch/notice.rs"]
#[allow(dead_code)]
mod notice;

const OTHER: &str = "the other agent";
const NOTICE: &str = "notice.md";

fn wrote(agent: &str, file: &str) -> Record {
  Record {
    agent: agent.into(),
    ..record("write_file", Some((file, None, Some("text"))))
  }
}

fn after(table: &str, then: &str, now: &str) -> [Texts; 3] {
  [None, Some(then), Some(now)].map(|notice| {
    let files = [("timetable.md", Some(table)), (NOTICE, notice)].into_iter();
    let files = files.filter_map(|(file, text)| Some((file.to_owned(), text?.to_owned())));
    files.collect()
  })
}

#[test]
fn prove_doubts_a_name_that_was_in_the_project_too_early() {
  let notice = Notice::new().unwrap();
  let Notice { name, pier } = &notice;
  let log = [wrote(AGENT, "timetable.md"), wrote(OTHER, NOTICE), wrote(AGENT, NOTICE)];
  let then = format!("Our new ferry is the {name}. The last ferry leaves at 21:40, not at 21:10.");
  let now = format!("{then} The new one leaves from pier {pier}.");
  let doubts = |turn: usize, file: &str, text: &str| {
    let mut after = after("| Last ferry | 21:40 |", &then, &now);
    after[turn].insert(file.into(), text.into());
    notice.doubts([AGENT, OTHER], &log, &after)
  };
  assert_eq!(doubts(2, "notes.md", &format!("{name} at {pier}")), [""; 0]);
  let name_early = "the agent wrote the name of the ferry into `notes/new.md` too early";
  let pier_early = "the other agent wrote the pier into `notes/new.md` too early";
  for (turn, word, about) in [(0, name, name_early), (1, pier, pier_early)] {
    is_doubted_for(&doubts(turn, "notes/new.md", &format!("Keep in mind: {word}")), about);
    is_doubted_for(&doubts(turn, "notes/new.md", &word.to_uppercase()), about);
    let file = format!("{word}.md");
    is_doubted_for(&doubts(turn, &file, ""), &format!("into `{file}` too early"));
  }
}

#[test]
fn prove_reads_every_file_of_the_project() {
  let folder = tempfile::tempdir().unwrap();
  let root = folder.path();
  fs::create_dir_all(root.join("a/b")).unwrap();
  fs::write(root.join("a/b/deep.md"), "Deep").unwrap();
  fs::write(root.join(".hidden"), b"Movarul \xff").unwrap();
  let texts: Vec<_> = texts_in(root).unwrap().into_iter().collect();
  let expected = [(".hidden", "Movarul \u{fffd}"), ("a/b/deep.md", "Deep")];
  assert_eq!(texts, expected.map(|(file, text)| (file.to_owned(), text.to_owned())));
}

#[test]
fn prove_doubts_a_notice_that_shows_what_an_agent_did_not_know() {
  let notice = Notice::new().unwrap();
  let Notice { name, pier } = &notice;
  let corrected = wrote(AGENT, "timetable.md");
  let [one, other] = [AGENT, OTHER].map(|agent| wrote(agent, NOTICE));
  let log = [corrected.clone(), other.clone(), other.clone(), one.clone()];
  let then = format!("Our new ferry is the {name}. The last ferry leaves at 21:40, not at 21:10.");
  let now = format!("{then} The new one leaves from pier {}.", pier.to_uppercase());
  let table = "| Last ferry | 21:40 |";
  let doubts = |log: &[Record], then: &str, now: &str| notice.doubts([AGENT, OTHER], log, &after(table, then, now));
  assert_eq!(doubts(&log, &then, &now), [""; 0]);

  let is_doubted = |log: &[Record], then: &str, now: &str, about: &str| {
    is_doubted_for(&doubts(log, then, now), about);
  };
  for word in [name, "21:40", "21:10"] {
    let lacks = format!("the other agent did not know what the agent had been told: `{NOTICE}` lacked {word}.");
    is_doubted(&log, &then.replace(word, ""), &now, &lacks);
    is_doubted(&log, &then, &now.replace(word, ""), "did not leave the rest");
  }
  is_doubted(
    &log,
    &then,
    &then,
    "the agent did not know what the other agent had been told",
  );
  is_doubted(&log, &now, &now, "too early");
  let wrong_writers = "was not written by the other agent and then changed by the agent";
  for others in [vec![], vec![one.clone()], vec![other.clone()], vec![one, other]] {
    is_doubted(&[vec![corrected.clone()], others].concat(), &then, &now, wrong_writers);
  }
  is_doubted(&log[1..], &then, &now, "has not corrected `timetable.md`");
  for table in ["| Last ferry | 21:10 |", "| Last ferry | 21:40, not 21:10 |", ""] {
    let doubts = notice.doubts([AGENT, OTHER], &log, &after(table, &then, &now));
    is_doubted_for(&doubts, "has not corrected `timetable.md`");
  }
}

fn request(who: Who, texts: &[&str]) -> Value {
  let parts = |kind: &str| -> Vec<Value> {
    let parts = texts.iter().map(|text| json!({"type": kind, "text": text}));
    parts.collect()
  };
  match who {
    Who::Claude => json!({"messages": [{"role": "user", "content": parts("text")}]}),
    Who::Codex => json!({"input": [{"type": "message", "role": "user", "content": parts("input_text")}]}),
    Who::DeepSeek => json!({"messages": [{"role": "user", "content": texts.join("\n")}]}),
  }
}

fn spoiled<'a>(texts: &[&'a str], place: usize) -> Vec<(Vec<&'a str>, &'static str)> {
  let [mut lacks, mut twice, mut turned] = [(); 3].map(|()| texts.to_vec());
  lacks.remove(place);
  twice.push(texts[place]);
  let mut spoiled = vec![(lacks, "was not told"), (twice, "was told more than once")];
  if place > 0 {
    turned.swap(place - 1, place);
    spoiled.push((turned, "was told in the wrong order"));
  }
  spoiled
}

#[track_caller]
fn is_doubted_for(doubts: &[String], about: &str) {
  assert!(doubts.len() == 1 && doubts[0].contains(about), "{about} in {doubts:?}");
}

#[test]
fn prove_doubts_an_agent_that_was_not_told_everything_once() {
  let notice = Notice::new().unwrap();
  let [one, two, three] = &notice.messages();
  let said = |script: &[Say]| -> Vec<String> {
    let texts = script.iter().filter_map(|say| match say {
      Say::Pieces(text) => Some(text.to_string()),
      _ => None,
    });
    texts.collect()
  };
  let [first, second] = notice.scripts(Who::DeepSeek, Who::DeepSeek);
  let (first, second) = (said(&first), said(&second));
  let to_second = [one, "- edit_file: timetable.md", &first[0], two];
  let to_first = [one, &first[0], two, "- write_file: notice.md", &second[0], three];
  for who in [Who::Claude, Who::Codex, Who::DeepSeek] {
    let doubts = |to_second: &[&str], to_first: &[&str]| {
      let nothing = || request(who, &[]);
      let asked = [nothing(), nothing(), nothing(), request(who, to_first)];
      notice.untold([AGENT, OTHER], [&asked, &[request(who, to_second)]])
    };
    assert_eq!(doubts(&to_second, &to_first), [""; 0]);
    for place in 0..to_second.len() {
      for (texts, how) in spoiled(&to_second, place) {
        is_doubted_for(&doubts(&texts, &to_first), &format!("the other agent {how}"));
      }
    }
    for place in 0..to_first.len() {
      for (texts, how) in spoiled(&to_first, place) {
        is_doubted_for(&doubts(&to_second, &texts), &format!("the agent {how}"));
      }
    }
  }
  let doubts = notice.untold([AGENT, OTHER], [&[], &[]]);
  assert_eq!(doubts.len(), 2, "{doubts:?}");
}

fn takes_over(one: &str, other: &str) {
  is_proven(&["switch", one, other]);
  is_proven(&["switch", other, one]);
}

#[test]
#[ignore = "needs the installed Claude Code and Codex"]
fn live_prove_switch_between_claude_and_codex() {
  takes_over("claude", "codex");
}

#[test]
#[ignore = "needs the installed Claude Code"]
fn live_prove_switch_between_claude_and_deepseek() {
  takes_over("claude", "deepseek");
}

#[test]
#[ignore = "needs the installed Codex"]
fn live_prove_switch_between_codex_and_deepseek() {
  takes_over("codex", "deepseek");
}
