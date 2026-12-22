//! The changed files of a chat, as its windows see them.

use std::fs;
use std::sync::Arc;

use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::{FileChange, Mode, Part};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::messages::{Ask, Reply};

use super::near::{Near, near, near_in, until};
use super::screen::{Screen, is_a_sentence};
use super::{means, writes};
use crate::support::model::Say;

/// How often each of the changed files was changed, by its path.
fn files(screen: &Screen, chat: ChatId) -> Option<Vec<(&str, How, Option<Lines>)>> {
  let files = screen.open[&chat].files.as_ref()?.iter();
  Some(files.map(|file| (&*file.path, file.how, file.lines)).collect())
}

fn lines(added: u64, removed: u64) -> Option<Lines> {
  Some(Lines { added, removed })
}

async fn compared(screen: &Screen, chat: ChatId, path: &str) -> Option<FileChange> {
  let path = path.to_owned();
  match screen.ask(Ask::FileChange { chat, path }).await {
    Ok(Reply::FileChange(change)) => change,
    other => panic!("{other:?}"),
  }
}

fn change(path: &str, before: Option<&str>, after: Option<&str>) -> Option<FileChange> {
  let whole = |text: &str| Part::Whole(text.into());
  Some(FileChange {
    path: path.into(),
    before: before.map(whole),
    after: after.map(whole),
  })
}

fn count(near: &Near, table: &str) -> i64 {
  let file = near.data().join("simpleharness.db");
  let database = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  let count = format!("SELECT count(*) FROM {table}");
  database.query_row(&count, [], |row| row.get(0)).unwrap()
}

#[test]
fn runner_tells_every_window_what_was_changed_in_an_open_chat() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      writes("a.txt", "one\ntwo\n"),
      writes("b.txt", "b\n"),
      Say::text("Done."),
      Say::call(
        "apply_patch",
        json!({"patch": "*** Begin Patch\n*** Delete File: a.txt\n*** End Patch"}),
      ),
      Say::text("It is gone."),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    let quiet = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.open(quiet).await;
    // There is nothing yet, and it says so.
    one
      .until(|one| one.open.values().all(|open| open.files.is_some()))
      .await;
    assert_eq!(files(&one, chat), Some(vec![]));

    one.say(chat, &account, "Write two files.").await;
    one.until_ended(chat, 1).await;
    let both = [("a.txt", How::New, lines(2, 0)), ("b.txt", How::New, lines(1, 0))];
    one.until(|one| files(one, chat).unwrap() == both).await;
    // With the step that it belongs to.
    let entries = &one.open[&chat].entries;
    let changed = entries.iter().filter_map(|entry| match &entry.what {
      What::Changed(changed) => Some((&*changed.call, changed.files.as_slice())),
      _ => None,
    });
    let changed: Vec<_> = changed.collect();
    let [
      (
        first,
        [
          Edited {
            path,
            lines: Some(lines),
            ..
          },
        ],
      ),
      (second, [_]),
    ] = changed[..]
    else {
      panic!("{changed:?}");
    };
    assert_eq!((&**path, lines.added), ("a.txt", 2));
    assert_ne!(first, second);
    // Whoever comes later knows the same.
    other.open(chat).await;
    other.until(|other| files(other, chat).is_some()).await;
    assert_eq!(files(&other, chat).unwrap(), both);

    one.say(chat, &account, "Take the first one away.").await;
    for screen in [&mut one, &mut other] {
      screen.until(|screen| files(screen, chat).unwrap() == both[1..]).await;
    }
    assert_eq!(
      compared(&other, chat, "b.txt").await,
      change("b.txt", None, Some("b\n"))
    );
    assert_eq!(compared(&other, chat, "a.txt").await, None);
    assert_eq!(files(&one, quiet), Some(vec![]));
  });
}

/// Nothing runs in it, and nobody has asked for it since the start.
#[test]
fn runner_knows_what_was_changed_in_a_chat_after_a_new_start() {
  let folder = tempfile::tempdir().unwrap();
  let mut before = None;
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let read = Say::call("read_file", json!({"path": "a.txt"}));
    let script = [read, writes("a.txt", "new\n"), Say::text("Done.")];
    let (mut screen, _model, account, project) = near.set_up(script).await;
    fs::write(std::path::Path::new(&project).join("a.txt"), "old\n").unwrap();
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Change it.").await;
    screen.until_ended(chat, 1).await;
    screen
      .until(|screen| files(screen, chat) == Some(vec![("a.txt", How::Changed, lines(1, 1))]))
      .await;
    before = Some((chat, screen));
  });
  let (chat, screen) = before.unwrap();
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    // A window that still has the chat open, and one that is new.
    let mut back = screen.back(near).await;
    let mut new = Screen::following(near).await;
    new.open(chat).await;
    for screen in [&mut back, &mut new] {
      screen.until(|screen| files(screen, chat).is_some()).await;
      assert_eq!(files(screen, chat).unwrap(), [("a.txt", How::Changed, lines(1, 1))]);
      let expected = change("a.txt", Some("old\n"), Some("new\n"));
      assert_eq!(compared(screen, chat, "a.txt").await, expected);
    }

    new.done(Ask::Delete(chat)).await;
    let path = "a.txt".to_owned();
    is_a_sentence(&new.refused(Ask::FileChange { chat, path }).await);
    for table in ["chat_files", "chat_texts", "chat_entries"] {
      until(|| count(near, table) == 0).await;
    }
  });
}
