//! `prove delegate <agent> <helper>`: the verdict on chats that are made up here, and the program itself.

use std::fs;
use std::ops::Range;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::tools::log::Record;
use simpleharness_link::changes::{Edited, How};
use simpleharness_link::chat::{Begun, Changed, Entry as Told, What};
use simpleharness_link::local::{Pipe, PipeError};
use simpleharness_link::question::Who;
use simpleharness_link::turn::{Ended, Helped, HelperNews, Step, ToolAnswer, ToolCall, Usage};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::arguments::Who as Agent;
use super::model::{Model, Say};
use super::verdict::{Evidence, Files};
use super::{AGENT, HELPER, begun, helped, program, record};
use handed::{Handed, worked};
use leaflet::Leaflet;
use whole::{LEFT_OUT, WITH_WORDS, WITHOUT_A_WORD, WORDS_BEFORE};

// Of each the tests take a part.
#[path = "../../../src/bin/prove/delegate/handed.rs"]
#[allow(dead_code)]
mod handed;
#[path = "../../../src/bin/prove/delegate/leaflet.rs"]
#[allow(dead_code)]
pub mod leaflet;
#[path = "../../../src/bin/prove/delegate/whole.rs"]
#[allow(dead_code)]
pub mod whole;

const OURS: [&str; 3] = ["delegate", "read_file", "write_file"];
const MESSAGE: &str = "Write it down, and let somebody else read it before.";
const TASK: &str = "Read both files.";

fn call(id: &str, tool: &str, arguments: Value) -> Step {
  Step::ToolCall(ToolCall {
    id: id.into(),
    tool: tool.into(),
    arguments,
  })
}

fn result(id: &str, text: &str) -> Step {
  Step::ToolResult {
    id: id.into(),
    answer: ToolAnswer::ok(text),
  }
}

/// The record of a call in the chat that is good here.
fn logged(tool: &str, arguments: Value, answer: &str) -> Record {
  Record {
    arguments,
    answer: answer.into(),
    ..record(tool, None)
  }
}

/// How the runner numbers what happens in a chat, for as long as it does not end.
fn numbered(whats: &[What]) -> Vec<Told> {
  let mut number = 0;
  let entries = whats.iter().map(|what| {
    number += match what {
      What::Step(Step::Text(text)) => text.len() as u64,
      What::Helped(helped) => match &helped.what {
        HelperNews::Step(Step::Text(text)) => text.len() as u64,
        _ => 1,
      },
      _ => 1,
    };
    Told {
      number,
      at: 0,
      what: what.clone(),
      pictures: Vec::new(),
    }
  });
  entries.collect()
}

/// A chat in which work is handed on, with the log of the same calls.
struct Chat {
  whats: Vec<What>,
  log: Vec<Record>,
}

impl Chat {
  fn good() -> Self {
    let hand_on = json!({"agent": HELPER, "task": TASK});
    let read = |file: &str| json!({"path": file});
    let write = json!({"path": "c.txt", "content": "one and two"});
    let helper = [
      HelperNews::Begun {
        by: Begun {
          agent: HELPER.into(),
          account: "main".into(),
          model: None,
          effort: None,
        },
        name: "both files".into(),
        task: TASK.into(),
        call: "1".into(),
      },
      HelperNews::Step(call("1", "read_file", read("a.txt"))),
      HelperNews::Step(result("1", "one")),
      HelperNews::Step(call("2", "read_file", read("b.txt"))),
      HelperNews::Step(result("2", "two")),
      HelperNews::Step(Step::Text("They say one and two.".into())),
      HelperNews::Ended(Ended::Done),
    ];
    let first = [What::Said(MESSAGE.into()), begun()];
    let before = [
      Step::Text("I ask for help.".into()),
      call("1", "delegate", hand_on.clone()),
    ];
    let after = [
      result("1", "Helper 1 is done. It says: They say one and two."),
      call("2", "write_file", write.clone()),
      result("2", "Made `c.txt`."),
      Step::Text("It is ".into()),
      // How full its conversation is can come in the middle of a text.
      Step::Context(100),
      Step::Text("written down.".into()),
      Step::Usage(Usage::default()),
    ];
    let whats = first
      .into_iter()
      .chain(before.map(What::Step))
      .chain(helper.map(helped))
      .chain(after.map(What::Step))
      .chain([What::Ended(Ended::Done)]);
    let by_helper = |record: Record| Record {
      agent: HELPER.into(),
      helper_of: Some(AGENT.into()),
      ..record
    };
    Self {
      whats: whats.collect(),
      log: vec![
        Record {
          begun: true,
          ..logged("delegate", hand_on.clone(), "")
        },
        by_helper(logged("read_file", read("a.txt"), "one")),
        by_helper(logged("read_file", read("b.txt"), "two")),
        logged("delegate", hand_on, "Helper 1 is done. It says: They say"),
        logged("write_file", write, "Made `c.txt`."),
      ],
    }
  }

  fn doubts_about(&self, entries: &[Told]) -> Vec<String> {
    let files = Files::new();
    whole::doubts(&evidence(entries, &self.log, &files), &[(MESSAGE, AGENT)])
  }

  /// The same if both were scripted, which this good chat is by its scripts.
  fn doubts_by_script(&self, entries: &[Told]) -> Vec<String> {
    let good = Self::good();
    let good = numbered(&good.whats);
    let scripts: Vec<_> = whole::parts(&good)
      .into_iter()
      .map(|part| (part.agent, part.acts))
      .collect();
    let mut doubts = self.doubts_about(entries);
    doubts.extend(whole::misspoken(entries, &scripts));
    doubts
  }

  /// What is said of it if real agents were at work, and every window has seen the same.
  fn doubts_of_real_ones(&self) -> Vec<String> {
    let all = numbered(&self.whats);
    self.doubts(&all[..5], &all, [2, self.log.len()])
  }

  /// Another answer of `delegate`.
  fn tell_agent(&mut self, answer: &str) {
    let place = self.place(|what| matches!(what, What::Step(Step::ToolResult { .. })));
    self.whats[place] = What::Step(result("1", answer));
    self.log[3].answer = answer[..2000.min(answer.len())].into();
  }

  /// All that the helper does, from its beginning to its end.
  fn help(&self) -> Range<usize> {
    let begins = self.place(|what| matches!(what, What::Helped(_)));
    let ends = self
      .whats
      .iter()
      .rposition(|what| matches!(what, What::Helped(_)))
      .unwrap();
    begins..ends + 1
  }

  /// Where in the chat this is.
  fn place(&self, is_it: impl Fn(&What) -> bool) -> usize {
    self.whats.iter().position(is_it).unwrap()
  }

  /// All doubts about the chat, if one window heard these entries, the next one all and then these.
  fn doubts(&self, heard: &[Told], again: &[Told], alone: [usize; 2]) -> Vec<String> {
    let (entries, files) = (numbered(&self.whats), Files::new());
    let handed = Handed {
      agent: AGENT,
      helper: HELPER,
      message: MESSAGE,
      seen: evidence(&entries, &self.log, &files),
      heard,
      again,
      alone,
    };
    handed.doubts()
  }
}

fn evidence<'a>(entries: &'a [Told], log: &'a [Record], files: &'a Files) -> Evidence<'a> {
  Evidence {
    entries,
    log,
    before: files,
    after: files,
    ours: &OURS,
  }
}

fn is_text(what: &What) -> bool {
  let step = match what {
    What::Step(step) => step,
    What::Helped(helped) => match &helped.what {
      HelperNews::Step(step) => step,
      _ => return false,
    },
    _ => return false,
  };
  matches!(step, Step::Text(_))
}

#[test]
fn prove_doubts_a_chat_that_lacks_any_entry() {
  let chat = Chat::good();
  let good = numbered(&chat.whats);
  assert_eq!(chat.doubts_by_script(&good), [""; 0]);
  for place in 0..good.len() {
    let mut entries = good.clone();
    let gone = entries.remove(place);
    let doubts = chat.doubts_about(&entries);
    // The last one leaves no gap behind it.
    let about = if place + 1 == good.len() {
      "is not over"
    } else {
      "is missing"
    };
    assert!(doubts.iter().any(|doubt| doubt.contains(about)), "{gone:?}: {doubts:?}");

    // Also if it was lost before it had a number. Only tokens are known to nobody else.
    let mut whats = chat.whats.clone();
    whats.remove(place);
    let doubts = chat.doubts_by_script(&numbered(&whats));
    let is_unknown = matches!(gone.what, What::Step(Step::Context(_) | Step::Usage(_)));
    assert_eq!(doubts.is_empty(), is_unknown, "{gone:?}: {doubts:?}");
  }
}

#[test]
fn prove_doubts_a_chat_that_has_any_entry_twice() {
  let chat = Chat::good();
  let good = numbered(&chat.whats);
  for place in 0..good.len() {
    let twice = &good[place];
    // Right behind the first time, or at the very end, as a window would hear it that looks twice.
    for second in [place + 1, good.len()] {
      let mut entries = good.clone();
      entries.insert(second, twice.clone());
      let doubts = chat.doubts_about(&entries);
      let is_told = doubts.iter().any(|doubt| doubt.contains("was to come"));
      assert!(is_told, "{twice:?}: {doubts:?}");
    }
    let mut whats = chat.whats.clone();
    whats.insert(place, twice.what.clone());
    let doubts = chat.doubts_by_script(&numbered(&whats));
    let is_context = matches!(twice.what, What::Step(Step::Context(_)));
    assert_eq!(doubts.is_empty(), is_context, "{twice:?}: {doubts:?}");
  }
}

#[test]
fn prove_doubts_a_chat_in_another_order() {
  let chat = Chat::good();
  let good = numbered(&chat.whats);
  for place in 1..good.len() {
    let mut entries = good.clone();
    entries.swap(place - 1, place);
    let doubts = chat.doubts_about(&entries);
    assert!(
      doubts.iter().any(|doubt| doubt.contains("was to come")),
      "{place}: {doubts:?}"
    );
  }

  // Numbered as if it had happened like that. The log knows which file was read first.
  let first_read =
    chat.place(|what| matches!(what, What::Helped(helped) if matches!(helped.what, HelperNews::Step(_))));
  let mut turned = Chat::good();
  turned.whats[first_read..first_read + 4].rotate_left(2);
  let doubts = turned.doubts_about(&numbered(&turned.whats));
  assert!(doubts.len() == 1 && doubts[0].contains("another place"), "{doubts:?}");

  // Those that were made at the same time are answered in any order.
  let mut parallel = Chat::good();
  parallel.whats.swap(first_read + 1, first_read + 2);
  let is_fine = |chat: &Chat| assert_eq!(chat.doubts_about(&numbered(&chat.whats)), [""; 0]);
  is_fine(&parallel);
  parallel.log.swap(1, 2);
  is_fine(&parallel);
  parallel.whats.swap(first_read + 2, first_read + 3);
  is_fine(&parallel);
}

/// The log knows no text, and one that is appended wrongly gets a number like every other.
#[test]
fn prove_doubts_a_text_that_was_lost_or_doubled_or_moved() {
  let good = Chat::good();
  let its = |what: &What| matches!(what, What::Helped(_));
  // By the script, in front of or behind whatever else the same speaker does.
  let mut moved = 0;
  for place in 1..good.whats.len() {
    let [one, other] = [place - 1, place].map(|place| &good.whats[place]);
    let is_step = |what: &What| {
      matches!(what, What::Step(Step::ToolCall(_) | Step::ToolResult { .. }))
        || matches!(what, What::Helped(helped) if matches!(helped.what, HelperNews::Step(_)))
    };
    let is_moved =
      is_text(one) != is_text(other) && its(one) == its(other) && is_step(if is_text(one) { other } else { one });
    if is_moved {
      let mut whats = good.whats.clone();
      whats.swap(place - 1, place);
      let doubts = good.doubts_by_script(&numbered(&whats));
      let is_told = doubts.iter().any(|doubt| doubt.contains("is not where it belongs"));
      assert!(is_told, "{one:?} and {other:?}: {doubts:?}");
      moved += 1;
    }
  }
  assert_eq!(
    moved, 3,
    "the first text of the agent, its last one and that of the helper"
  );

  // Nobody knows what real agents say. But they end with words, and the helper's are in what its agent was told.
  let last = good.place(|what| *what == What::Step(Step::Text("It is ".into())));
  let writes = good.place(|what| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "write_file"));
  let helper_says = good.place(|what| its(what) && is_text(what));
  let is_doubted = |about: &str, spoil: &dyn Fn(&mut Vec<What>)| {
    let mut chat = Chat::good();
    spoil(&mut chat.whats);
    let doubts = chat.doubts_of_real_ones();
    assert!(
      doubts.iter().any(|doubt| doubt.contains(about)),
      "{about} in {doubts:?}"
    );
  };
  let agent_is_silent = "the agent said nothing at the end";
  is_doubted(agent_is_silent, &|whats| drop(whats.drain(last..last + 3)));
  is_doubted(agent_is_silent, &|whats| {
    let words: Vec<_> = whats.drain(last..last + 3).collect();
    whats.splice(writes..writes, words);
  });
  is_doubted("the helper said nothing at the end", &|whats| {
    drop(whats.remove(helper_says))
  });
  is_doubted("the helper said nothing at the end", &|whats| {
    whats.swap(helper_says, helper_says - 1); // still behind its last call, but the answer to that comes later
  });
  is_doubted("is not what its agent was told", &|whats| {
    whats.insert(helper_says, whats[helper_says].clone());
  });
}

/// Exactly one thing speaks against it, and that is about this.
#[track_caller]
fn is_only_doubted(chat: &Chat, about: &str) {
  let doubts = chat.doubts_of_real_ones();
  assert!(doubts.len() == 1 && doubts[0].contains(about), "{about} in {doubts:?}");
}

#[test]
fn prove_finds_the_words_of_a_helper_in_a_long_answer() {
  let row = "| **Lighthouse** | `RIPOMIT` |\n";
  for (rows, is_cut) in [(6, false), (2000, true)] {
    let words = format!("## Codes\n\n{}", row.repeat(rows));
    let mut chat = Chat::good();
    let says = chat.place(|what| matches!(what, What::Helped(_)) && is_text(what));
    chat.whats[says] = helped(HelperNews::Step(Step::Text(words.clone())));
    // As the runner leaves out the middle.
    let told = match is_cut {
      true => format!(
        "{}\n\n[8 {LEFT_OUT} Ask the helper for what you miss.]\n\n{}",
        &words[..24 * 1024],
        &words[words.len() - 8 * 1024..]
      ),
      false => words.trim().to_owned(),
    };
    chat.tell_agent(&format!("Helper 1 is done. It says:\n\n{told}"));
    assert_eq!(chat.doubts_of_real_ones(), [""; 0], "{rows}");
    // What is left is still a part of the answer.
    chat.whats[says] = helped(HelperNews::Step(Step::Text(words[row.len()..].into())));
    is_only_doubted(&chat, "is not what its agent was told");
  }
}

/// A real model says a text in pieces, and what is left without one of them is still a part of the answer.
#[test]
fn prove_doubts_words_of_a_helper_that_lost_a_piece() {
  let mut chat = Chat::good();
  let says = chat.place(|what| matches!(what, What::Helped(_)) && is_text(what));
  let pieces = ["They ", "say one ", "and two."].map(|piece| helped(HelperNews::Step(Step::Text(piece.into()))));
  chat.whats.splice(says..=says, pieces);
  assert_eq!(chat.doubts_of_real_ones(), [""; 0]);
  for piece in says..says + 3 {
    let mut whats = chat.whats.clone();
    whats.remove(piece);
    let log = chat.log.clone();
    is_only_doubted(&Chat { whats, log }, "is not what its agent was told");
  }
}

/// Some models give their answer together with the last call, and have nothing to add.
#[test]
fn prove_believes_a_helper_that_ends_without_a_word() {
  let mut chat = Chat::good();
  let says = chat.place(|what| matches!(what, What::Helped(_)) && is_text(what));
  // In front of its last call.
  chat.whats[says - 2..=says].rotate_right(1);
  is_only_doubted(&chat, "the helper said nothing at the end");
  let silent = format!("Helper 1 (`{HELPER}`) {WITHOUT_A_WORD} It changed no file.");
  let before = |words: &str| format!("{silent}\n\n{WORDS_BEFORE}\n\n{words}");
  chat.tell_agent(&before("They say one and two."));
  assert_eq!(chat.doubts_of_real_ones(), [""; 0]);
  // The chat has other words than those, or lacks them.
  chat.tell_agent(&before("They say one, two and three."));
  is_only_doubted(&chat, "is not what its agent was told");
  chat.tell_agent(&silent);
  is_only_doubted(&chat, "is not what its agent was told");
  chat.whats.remove(says - 2);
  assert_eq!(chat.doubts_of_real_ones(), [""; 0], "it never said a word");

  // The agent itself is asked for a last sentence.
  let last = chat.place(|what| *what == What::Step(Step::Text("It is ".into())));
  chat.whats.drain(last..last + 3);
  is_only_doubted(&chat, "the agent said nothing at the end");
}

/// The judge knows how the runner words what it tells the agent. If that changes, it has to change as well.
#[test]
fn prove_knows_the_words_of_the_runner() {
  let runner = include_str!("../../../src/helpers.rs");
  for words in [WITH_WORDS, WITHOUT_A_WORD, WORDS_BEFORE, LEFT_OUT] {
    assert!(runner.contains(words), "{words}");
  }
}

#[test]
fn prove_doubts_a_helper_that_works_before_it_is_called_or_after_its_answer() {
  let chat = Chat::good();
  let help = chat.help();
  let [mut before, mut behind] = [(); 2].map(|()| chat.whats.clone());
  before[help.start - 1..help.end].rotate_left(1);
  behind[help.start..=help.end].rotate_right(1);
  // Only its end.
  let mut late = chat.whats.clone();
  late.swap(help.end - 1, help.end);
  for whats in [before, behind, late] {
    let log = chat.log.clone();
    is_only_doubted(
      &Chat { whats, log },
      "does not stand between a call of `delegate` and its answer",
    );
  }
}

/// Otherwise the window could not show it with that call.
#[test]
fn prove_doubts_a_helper_that_names_no_call_of_the_chat() {
  let names = |id: &str| {
    let mut chat = Chat::good();
    let begins = chat.help().start;
    if let What::Helped(Helped {
      what: HelperNews::Begun { call, .. },
      ..
    }) = &mut chat.whats[begins]
    {
      *call = id.into();
    }
    chat
  };
  let doubt = "names a call of `delegate` that is not in the chat";
  assert_eq!(names("1").doubts_of_real_ones(), [""; 0]);
  // The other one is that of another tool.
  for id in ["17", "2", ""] {
    is_only_doubted(&names(id), doubt);
  }
  // Also if the helper was stopped.
  let mut stopped = names("17");
  let ends = stopped.help().end - 1;
  stopped.whats[ends] = helped(HelperNews::Ended(Ended::Stopped));
  let doubts = stopped.doubts_of_real_ones();
  assert!(doubts.iter().any(|found| found.contains(doubt)), "{doubts:?}");
}

#[test]
fn prove_doubts_work_that_a_helper_has_done_twice() {
  let good = Chat::good();
  let once = good.whats[good.help()].to_vec();
  // Everything is once in the chat and once in the log. It is only one task more than was handed on.
  for helper in [1, 2] {
    let mut chat = Chat::good();
    let again = once.iter().cloned().map(|what| match what {
      What::Helped(Helped { what, .. }) => What::Helped(Helped { helper, what }),
      what => what,
    });
    let end = chat.help().end;
    chat.whats.splice(end..end, again.collect::<Vec<_>>());
    let reads = chat.log[1..3].to_vec();
    chat.log.splice(3..3, reads);
    let twice = "Helpers have done 2 tasks, for 1 that were handed on.";
    assert_eq!(chat.doubts_of_real_ones(), [twice], "{helper}");

    // A call that failed has handed nothing on.
    let hand_on = json!({"agent": "Nobody", "task": TASK});
    let answer = ToolAnswer::failed("There is no such agent.");
    let id = "0".to_owned();
    let failed = [call(&id, "delegate", hand_on), Step::ToolResult { id, answer }];
    let mut with_failed = chat.whats.clone();
    with_failed.splice(3..3, failed.map(What::Step));
    let with_failed = Chat {
      whats: with_failed,
      log: chat.log.clone(),
    };
    assert_eq!(with_failed.doubts_of_real_ones(), [twice], "{helper}");

    // Unless it was handed on twice.
    let end = chat.help().start + once.len();
    let [call, answer] = [good.help().start - 1, good.help().end].map(|place| good.whats[place].clone());
    let as_another = |what: What| match what {
      What::Step(Step::ToolCall(call)) => What::Step(Step::ToolCall(ToolCall { id: "9".into(), ..call })),
      What::Step(Step::ToolResult { answer, .. }) => What::Step(Step::ToolResult { id: "9".into(), answer }),
      what => what,
    };
    chat.whats.splice(end..end, [answer, as_another(call)]);
    let answer = chat.help().end;
    chat.whats[answer] = as_another(chat.whats[answer].clone());
    let handed_on = chat.log[5].clone();
    chat.log.insert(3, handed_on);
    is_only_doubted(&chat, "does not stand between a call of `delegate` and its answer");
    // Now the second task is that of the second call.
    if let What::Helped(Helped {
      what: HelperNews::Begun { call, .. },
      ..
    }) = &mut chat.whats[end + 2]
    {
      *call = "9".into();
    }
    assert_eq!(chat.doubts_of_real_ones(), [""; 0], "{helper}");
  }
}

#[test]
fn prove_doubts_a_chat_that_is_not_the_one_in_the_log() {
  let doubts = |spoil: fn(&mut Chat)| {
    let mut chat = Chat::good();
    spoil(&mut chat);
    chat.doubts_about(&numbered(&chat.whats))
  };
  let is_other = |doubts: Vec<String>| {
    let is_told = |doubt: &String| doubt.contains("is not in the chat, or is another one there");
    assert!(doubts.iter().any(is_told), "{doubts:?}");
  };
  is_other(doubts(|chat| chat.log.push(chat.log[4].clone())));
  is_other(doubts(|chat| chat.log[1].arguments = json!({"path": "other.txt"})));
  is_other(doubts(|chat| chat.log[1].answer = "another text".into()));
  is_other(doubts(|chat| chat.log[4].failed = true));
  // The agent has done what the chat says of its helper.
  is_other(doubts(|chat| {
    chat.log[1].agent = AGENT.into();
    chat.log[1].helper_of = None;
  }));

  // One that the program refused by itself is in the chat alone.
  let refused = doubts(|chat| {
    let end = chat.place(|what| *what == What::Step(Step::Text("It is ".into())));
    let answer = ToolAnswer::failed("not like this");
    let steps = [
      call("3", "read_file", json!({})),
      Step::ToolResult { id: "3".into(), answer },
    ];
    chat.whats.splice(end..end, steps.map(What::Step));
  });
  assert_eq!(refused, [""; 0]);

  let chat = Chat::good();
  let (entries, files) = (numbered(&chat.whats), Files::new());
  for said in [
    &[][..],
    &[("Something else.", AGENT)],
    &[(MESSAGE, HELPER)],
    &[(MESSAGE, AGENT), (MESSAGE, AGENT)],
  ] {
    let doubts = whole::doubts(&evidence(&entries, &chat.log, &files), said);
    assert_eq!(doubts.len(), 1, "{said:?}: {doubts:?}");
  }
}

#[test]
fn prove_compares_what_three_looks_at_a_chat_have_shown() {
  let chat = Chat::good();
  let all = numbered(&chat.whats);
  let alone = [2, chat.log.len()];
  for end in 1..=all.len() {
    assert_eq!(chat.doubts(&all[..end], &all, alone), [""; 0], "{end}");
  }
  // A text comes in pieces, and the first window may be gone in the middle of it.
  let mut pieces = chat.whats.clone();
  let text = chat.place(is_text);
  let said = |text: &str| What::Step(Step::Text(text.into()));
  pieces.splice(text..=text, [said("I ask"), said(" for help.")]);
  let pieces = numbered(&pieces);
  assert_eq!(chat.doubts(&pieces[..=text], &pieces, alone), [""; 0]);

  let is_doubted = |heard: &[Told], again: &[Told], about: &str| {
    let doubts = chat.doubts(heard, again, alone);
    assert!(doubts.len() == 1 && doubts[0].contains(about), "{about} in {doubts:?}");
  };
  let heard = &all[..7];
  is_doubted(&[], &all, "had heard nothing");
  for place in 0..heard.len() {
    let mut other = heard.to_vec();
    other[place].what = said("something else");
    is_doubted(&other, &all, "window that was ended");
  }
  // How full a conversation was is not compared, for it can stand somewhere else later.
  let is_compared = |place: &usize| all[*place].what != What::Step(Step::Context(100));
  for place in (0..all.len()).filter(is_compared) {
    let mut again = all.clone();
    again.remove(place);
    is_doubted(heard, &again, "at the second look");
    again = all.clone();
    again.insert(place, all[place].clone());
    is_doubted(heard, &again, "at the second look");
  }
}

/// The chat tells more than this proof looks at, and an entry of that kind can come at any time.
#[test]
fn prove_does_not_mind_what_else_a_chat_tells() {
  let mut chat = Chat::good();
  let alone = [2, chat.log.len()];
  let writes = chat.place(|what| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "write_file"));
  let changed = Changed {
    call: "2".into(),
    files: vec![Edited {
      path: "c.txt".into(),
      from: None,
      how: How::New,
      lines: None,
      who: Who {
        agent: AGENT.into(),
        helper_of: None,
        helper: None,
      },
    }],
  };
  // Before the step of its call.
  chat.whats.insert(writes, What::Changed(changed));
  let reads = chat.place(|what| matches!(what, What::Helped(helped) if matches!(helped.what, HelperNews::Step(_))));
  for place in [reads, reads + 2, reads + 4] {
    chat
      .whats
      .insert(place, helped(HelperNews::Step(Step::Context(place as u64))));
  }
  let all = numbered(&chat.whats);
  assert_eq!(chat.doubts(&all[..writes], &all, alone), [""; 0]);

  // Later, a text can have been put together around how full its conversation was.
  let context = chat.place(|what| *what == What::Step(Step::Context(100)));
  let mut saved = all.clone();
  saved.remove(context - 1);
  saved[context].what = What::Step(Step::Text("It is written down.".into()));
  assert_eq!(chat.doubts_about(&saved), [""; 0]);
  assert_eq!(chat.doubts(&all, &saved, alone), [""; 0]);
  // But it counts, and so does the text on both sides of it.
  for place in [context - 1, context] {
    let mut lacks = saved.clone();
    lacks.remove(place);
    let doubts = chat.doubts_about(&lacks);
    assert!(doubts.iter().any(|doubt| doubt.contains("is missing")), "{doubts:?}");
  }
}

#[test]
fn prove_doubts_that_work_went_on_without_a_window() {
  let chat = Chat::good();
  let all = numbered(&chat.whats);
  let who_was_idle = |alone| {
    let doubts = chat.doubts(&all[..5], &all, alone);
    let idle = |doubt: &String| doubt.contains("while no window was there");
    assert!(doubts.iter().all(idle), "{doubts:?}");
    [HELPER, AGENT].map(|who| {
      doubts
        .iter()
        .any(|doubt| doubt.contains(&format!("nothing that {who} did")))
    })
  };
  assert_eq!(who_was_idle([2, 5]), [false, false]);
  // What the helper found has come back to the agent, but it has done nothing with it yet.
  assert_eq!(who_was_idle([2, 4]), [false, true]);
  assert_eq!(who_was_idle([3, 5]), [true, false]);
  assert_eq!(who_was_idle([5, 5]), [true, true]);
  // The agent works beside its helper: that is not yet what comes after it.
  assert_eq!(worked(&[chat.log[2].clone(), chat.log[4].clone()]), [true, false]);

  // Nobody was asked for help.
  let mut chat = Chat::good();
  let hand_on = chat.place(|what| matches!(what, What::Step(Step::ToolCall(call)) if call.tool == "delegate"));
  let done = chat.place(|what| matches!(what, What::Step(Step::ToolResult { .. })));
  chat.whats.drain(hand_on..=done);
  chat.log.drain(..4);
  let all = numbered(&chat.whats);
  let doubts = chat.doubts(&all[..3], &all, [0, 1]);
  assert_eq!(doubts, ["the agent has handed nothing on to the helper."]);
}

/// What a script would write into this file.
fn content(script: &[Say], file: &str) -> String {
  let mut contents = script.iter().filter_map(|say| match say {
    Say::Call { arguments, .. } if arguments["path"] == file => arguments["content"].as_str(),
    _ => None,
  });
  contents.next().unwrap().into()
}

#[test]
fn prove_doubts_a_leaflet_without_the_codes() {
  let folder = tempfile::tempdir().unwrap();
  let leaflet = Leaflet::new().unwrap();
  leaflet.write(folder.path()).unwrap();
  let go = CancellationToken::new();
  let list = content(&leaflet.helper_script(Agent::DeepSeek, &go), "codes.md");
  let text = content(&leaflet.agent_script(Agent::DeepSeek, Agent::Claude, &go), "leaflet.md");
  let write = |file: &str, text: &str| fs::write(folder.path().join(file), text).unwrap();
  write("codes.md", &list);
  write("leaflet.md", &text);
  let wrote = |file: &str| record("write_file", Some((file, None, Some("text"))));
  let by_helper = Record {
    agent: HELPER.into(),
    helper_of: Some(AGENT.into()),
    ..wrote("codes.md")
  };
  let log = [by_helper, wrote("leaflet.md")];
  let doubts = |log: &[Record]| leaflet.doubts(AGENT, HELPER, log, folder.path());
  assert_eq!(doubts(&log), [""; 0]);
  // Who has written it is as important as what is in it.
  assert_eq!(doubts(&log[1..]), ["the helper has not written `codes.md`."]);
  assert_eq!(doubts(&log[..1]), ["the agent has not written `leaflet.md`."]);
  assert_eq!(
    doubts(&[wrote("codes.md"), wrote("leaflet.md")]),
    ["the helper has not written `codes.md`."]
  );

  let code = list.lines().next().unwrap().rsplit(' ').next().unwrap();
  let is_told = |answer: &str| {
    let asked = |answer: &str| json!({"messages": [{"role": "tool", "content": answer}]});
    leaflet.is_told(&[asked(""), asked(answer)])
  };
  assert!(is_told(&list));
  assert!(!is_told(&list.replace(code, "")) && !leaflet.is_told(&[]));
  write("leaflet.md", &text.replace(code, "ABCDEFG"));
  assert_eq!(doubts(&log), ["`leaflet.md` lacks the right code of Lighthouse."]);
}

#[test]
fn prove_sees_that_a_model_was_asked_twice() {
  let messages = |texts: &[&str]| json!({"messages": texts, "stream": true});
  let input = |texts: &[&str]| json!({"input": texts, "stream": true});
  assert_eq!(
    whole::asked_twice(AGENT, &[messages(&["a"]), messages(&["a", "b"])]),
    None
  );
  assert_eq!(whole::asked_twice(AGENT, &[input(&["a"]), input(&["a", "b"])]), None);
  for asked in [messages, input] {
    let requests = [asked(&["a"]), asked(&["a", "b"]), asked(&["a"])];
    assert!(whole::asked_twice(AGENT, &requests).unwrap().contains(AGENT));
  }
}

#[test]
fn prove_starts_its_window_by_itself_alone() {
  let (code, said, problem) = program(&["window"]);
  assert_eq!((code, said.as_str()), (Some(2), ""));
  assert!(problem.contains("only `prove` itself starts it"), "{problem}");
}

/// Whoever ends `prove` cannot end its window too, and the runner would stay for that one.
#[tokio::test]
async fn prove_leaves_no_window_behind() {
  let folder = tempfile::tempdir().unwrap();
  let [data, project] = ["data", "project"].map(|name| folder.path().join(name));
  fs::create_dir_all(&project).unwrap();
  let model = Model::start(vec![Say::text("Good morning.")]).await;
  let orders = json!({
    "data": data,
    "instead": {"claude": null, "codex": null, "engine": null},
    "agents": [[{"who": "DeepSeek", "model": null}, model.url]],
    "source": "Scripted",
    "project": project,
    "message": "Good morning.",
  });
  let mut window = tokio::process::Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"))
    .arg("window")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .kill_on_drop(true)
    .spawn()
    .unwrap();
  let mut stdin = window.stdin.take().unwrap();
  let mut told = BufReader::new(window.stdout.take().unwrap());
  let limit = Duration::from_secs(60);
  timeout(limit, async {
    stdin.write_all(format!("{orders}\n").as_bytes()).await.unwrap();
    let mut line = String::new();
    while !line.contains(r#""ended""#) {
      line.clear();
      assert_ne!(told.read_line(&mut line).await.unwrap(), 0, "the window has ended");
      assert!(!line.contains("Trouble"), "{line}");
    }
    drop(stdin);
    assert_eq!(window.wait().await.unwrap().code(), Some(1));
    // Its runner goes as well, when it has seen that nobody comes back.
    while let Err(error) = Pipe::claim(&data).await {
      assert!(matches!(error, PipeError::Taken { .. }), "{error}");
    }
  })
  .await
  .unwrap();
}

/// Runs the program with the installed Claude Code and Codex, which ask the scripted model and have no account here.
#[track_caller]
pub fn is_proven(arguments: &[&str]) {
  let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"));
  program.args(arguments).arg("--fake").env_remove("DEEPSEEK_API_KEY");
  let done = program.output().unwrap();
  let said = String::from_utf8_lossy(&done.stdout);
  assert!(
    done.status.success() && said.contains("\nproven: "),
    "{arguments:?}\n{said}"
  );
}

/// Both ways round, with a window that comes back at once and with one that comes after the runner is gone.
fn hands_on(one: &str, other: &str) {
  for [agent, helper] in [[one, other], [other, one]] {
    is_proven(&["delegate", agent, helper]);
    is_proven(&["delegate", agent, helper, "--late"]);
  }
}

#[test]
#[ignore = "needs the installed Claude Code and Codex"]
fn live_prove_delegate_between_claude_and_codex() {
  hands_on("claude", "codex");
}

#[test]
#[ignore = "needs the installed Claude Code"]
fn live_prove_delegate_between_claude_and_deepseek() {
  hands_on("claude", "deepseek");
}

#[test]
#[ignore = "needs the installed Codex"]
fn live_prove_delegate_between_codex_and_deepseek() {
  hands_on("codex", "deepseek");
}
