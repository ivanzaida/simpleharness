use std::collections::HashSet;

use simpleharness_core::tools::approval::Mode;
use simpleharness_link::chat::{Entry, Next};

use super::*;

async fn number(room: &Room, text: &str) -> u64 {
  let is_it = |what: &What| *what == What::Said(text.into());
  let mut watch = room.chat().watch(0);
  loop {
    match in_time(watch.next()).await.unwrap() {
      Next::Entries(entries) | Next::Waiting { entries, .. } => {
        if let Some(Entry { number, .. }) = entries.iter().find(|entry| is_it(&entry.what)) {
          return *number;
        }
      }
      back => panic!("{back:?}"),
    }
  }
}

fn gives(helper: Option<u32>, task: &str) -> Value {
  let mut order = json!({"agent": "Codex", "task": task});
  if let Some(helper) = helper {
    order["helper"] = helper.into();
  }
  order
}

#[tokio::test]
async fn room_forgets_what_its_helpers_did_behind_where_one_goes_back() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  for (session, text) in [("h1", "First."), ("h1", "Second."), ("h2", "Third."), ("h3", "Fourth.")] {
    office.cast.plays(CODEX, says(session, text));
  }
  let first = async |stage: Stage| {
    stage.step(Step::Session("c1".into())).await;
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    succeeds(stage.uses("delegate", gives(None, "Look.")).await);
  };
  let second = async |stage: Stage| {
    succeeds(stage.uses("delegate", gives(Some(1), "Look again.")).await);
    let said = succeeds(stage.uses("delegate", gives(None, "Look elsewhere.")).await);
    assert!(said.contains("Helper 2"), "{said}");
  };
  let third = async |stage: Stage| {
    let edit = json!({"path": "a.txt", "old_string": "one", "new_string": "two"});
    refused(stage.uses("edit_file", edit).await, "read");
    let none = "There is no helper 2";
    refused(stage.uses("delegate", gives(Some(2), "Go on.")).await, none);
    let no_more = "Helper 1 did not come far enough";
    refused(stage.uses("delegate", gives(Some(1), "Go on.")).await, no_more);
  };
  office.cast.plays(CLAUDE, scene(first));
  office.cast.plays(CLAUDE, scene(second));
  screen.say(&room, "One.", CLAUDE).await;
  screen.say(&room, "Two.", CLAUDE).await;
  until(|| !room.works()).await;
  let two = number(&room, "Two.").await;
  let went_back = in_time(room.go_back(two, HashSet::new())).await;
  assert_eq!(went_back.unwrap(), (message("Two."), Vec::new()));

  // A new room hears from the chat what this one knows.
  let chat = room.chat().id();
  office.cast.plays(CLAUDE, scene(third));
  office.cast.plays(CLAUDE, scene(third));
  let mut screen = Screen::of(&room);
  screen.done().await;
  screen.say(&room, "Three.", CLAUDE).await;
  let given = office.cast.last();
  assert_eq!((given.account.as_str(), given.session), (CLAUDE, None));
  until(|| !room.works()).await;
  drop(room);
  let log = office.path(&format!("logs/{chat}.jsonl"));
  until(|| ToolLog::open(&log).is_ok()).await;
  let room = office.open(chat).await;
  screen.say(&room, "Four.", CLAUDE).await;

  let new = async |stage: Stage| {
    let said = succeeds(stage.uses("delegate", gives(None, "Look elsewhere.")).await);
    assert!(said.contains("Helper 2") && said.contains("Fourth."), "{said}");
  };
  office.cast.plays(CLAUDE, scene(new));
  screen.say(&room, "Five.", CLAUDE).await;
}
