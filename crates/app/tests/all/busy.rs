use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::{Memo, Signal};
use simpleharness::known::{Busy, Connection, Known, Seen};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{Listed, Now, Outcome};
use simpleharness_link::messages::Shown;
use simpleharness_link::told::Told;
use simpleharness_ui::rows::Mark;

use crate::support::stage::Stage;
use crate::support::words;

const CHANGED: u64 = 1_000;

fn shown(now: Now, ended: Option<Outcome>, commands: u32) -> Shown {
  Shown {
    chat: Listed {
      id: 7,
      project: String::new(),
      title: String::new(),
      begun: CHANGED,
      changed: CHANGED,
      written: CHANGED,
      put_away: false,
      mode: Mode::Write,
      now,
      ended,
      agent_at_work: None,
      last_agent: None,
      over_before: 0,
      still_open: Vec::new(),
      next_planned: None,
      agent_has_planned: false,
      servers: Default::default(),
      missed: None,
      worktree: None,
    },
    commands,
  }
}

fn looked_at(known: &Known, at: u64) {
  known.remembered().seen.set(Arc::new(Seen {
    all_before: 0,
    chats: BTreeMap::from([(7, at)]),
    missed: BTreeMap::new(),
  }));
}

fn away() -> [Connection; 2] {
  let why = Told::said("It can’t be started.");
  [Connection::Again, Connection::Gone { why }]
}

#[test]
fn busy_marks_of_what_goes_on_and_what_is_over() {
  let stage = Stage::new();
  let desk = stage.desk();
  let known = &desk.known;
  for (now, ended, unseen, seen) in [
    (Now::Waiting, None, Some(Mark::Needs), Some(Mark::Needs)),
    (Now::Waiting, Some(Outcome::Done), Some(Mark::Needs), Some(Mark::Needs)),
    (Now::Working, None, Some(Mark::Works), Some(Mark::Works)),
    (
      Now::Working,
      Some(Outcome::Failed),
      Some(Mark::Works),
      Some(Mark::Works),
    ),
    (Now::Idle, Some(Outcome::Done), Some(Mark::New), None),
    (Now::Idle, Some(Outcome::Failed), Some(Mark::Needs), None),
    (Now::Idle, Some(Outcome::Interrupted), Some(Mark::Needs), None),
    (Now::Idle, Some(Outcome::Stopped), None, None),
    (Now::Idle, None, None, None),
  ] {
    for commands in [0, 3] {
      let chat = shown(now, ended, commands);
      looked_at(known, CHANGED - 1);
      assert_eq!(known.mark(&chat), unseen, "{chat:?}, not looked at");
      looked_at(known, CHANGED);
      assert_eq!(known.mark(&chat), seen, "{chat:?}, looked at");
    }
  }
}

#[test]
fn busy_marks_of_a_message_that_was_missed_stay_until_somebody_has_seen_that() {
  let stage = Stage::new();
  let desk = stage.desk();
  let known = &desk.known;
  let missed = |now, missed| {
    let mut shown = shown(now, Some(Outcome::Done), 0);
    shown.chat.missed = Some(missed);
    shown
  };
  looked_at(known, CHANGED);
  assert_eq!(known.mark(&missed(Now::Idle, 500)), Some(Mark::Needs));
  assert_eq!(known.mark(&missed(Now::Working, 500)), Some(Mark::Works));
  known.remembered().seen.set(Arc::new(Seen {
    chats: BTreeMap::from([(7, CHANGED)]),
    missed: BTreeMap::from([(7, 500)]),
    ..Seen::default()
  }));
  assert_eq!(known.mark(&missed(Now::Idle, 500)), None);
  assert_eq!(known.mark(&missed(Now::Idle, 600)), Some(Mark::Needs), "another one");
}

#[test]
fn busy_marks_without_a_runner_are_of_what_is_over() {
  let stage = Stage::new();
  let desk = stage.desk();
  let known = &desk.known;
  looked_at(known, 0);
  for connection in away() {
    known.connection().set(connection);
    for ended in [None, Some(Outcome::Done), Some(Outcome::Failed)] {
      assert_eq!(known.mark(&shown(Now::Working, ended, 1)), None);
      assert_eq!(known.mark(&shown(Now::Waiting, ended, 1)), None);
    }
    assert_eq!(known.mark(&shown(Now::Idle, Some(Outcome::Done), 0)), Some(Mark::New));
    assert_eq!(
      known.mark(&shown(Now::Idle, Some(Outcome::Interrupted), 0)),
      Some(Mark::Needs)
    );
  }
  known.connection().set(Connection::Starting);
  assert_eq!(known.mark(&shown(Now::Working, None, 0)), Some(Mark::Works));
}

#[test]
fn busy_marks_in_a_memo_follow_all_they_depend_on() {
  let stage = Stage::new();
  let desk = stage.desk();
  let known = &desk.known;
  looked_at(known, 0);
  let chat = Signal::new(shown(Now::Working, None, 0));
  let mark = Memo::new({
    let (known, chat) = (known.clone(), chat.clone());
    move || known.mark(&chat.get())
  });
  assert_eq!(mark.get(), Some(Mark::Works));
  known.connection().set(Connection::Again);
  assert_eq!(mark.get(), None);
  known.connection().set(Connection::There);
  chat.set(shown(Now::Idle, Some(Outcome::Done), 0));
  assert_eq!(mark.get(), Some(Mark::New));
  looked_at(known, CHANGED);
  assert_eq!(mark.get(), None);
}

#[test]
fn busy_is_away_only_after_the_first_second() {
  let stage = Stage::new();
  let desk = stage.desk();
  let known = &desk.known;
  assert!(!known.is_away());
  known.connection().set(Connection::Starting);
  assert!(!known.is_away());
  for connection in away() {
    known.connection().set(connection);
    assert!(known.is_away());
  }
}

#[test]
fn busy_says_the_most_urgent() {
  for (now, commands, busy, said) in [
    (Now::Waiting, 2, Busy::Waits, "waits for you"),
    (Now::Working, 2, Busy::Works, "working"),
    (Now::Idle, 1, Busy::Runs(1), "1 command"),
    (Now::Idle, 3, Busy::Runs(3), "3 commands"),
  ] {
    let found = Busy::of(&shown(now, Some(Outcome::Done), commands)).unwrap();
    assert_eq!((found, &*found.says(words())), (busy, said));
  }
  assert_eq!(Busy::of(&shown(Now::Idle, Some(Outcome::Failed), 0)), None);

  let mut all = [Busy::Runs(3), Busy::Works, Busy::Runs(1), Busy::Waits];
  all.sort();
  assert_eq!(all, [Busy::Waits, Busy::Works, Busy::Runs(1), Busy::Runs(3)]);
}

#[test]
fn busy_or_not_a_chat_has_a_name() {
  let mut chat = shown(Now::Idle, None, 0).chat;
  assert_eq!(&*words().chat_name(&chat), "New chat");
  chat.title = "Last CSV row missing".to_owned();
  assert_eq!(&*words().chat_name(&chat), "Last CSV row missing");
}
