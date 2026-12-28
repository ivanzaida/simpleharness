use simpleharness_core::event::Step;
use simpleharness_link::mail::{FileNow, HeldFile};
use simpleharness_link::server::ServerState;
use simpleharness_link::settings::ServerForm;
use url::Url;

use super::*;
use crate::servers::stand_in::{Script, Web, tool};

const PATCH: &str = "*** Begin Patch\n*** Add File: b.txt\n+b\n*** Delete File: a.txt\n*** End Patch";

fn holds(files: Value) -> Value {
  json!({"files": files, "reason": "New rows for the winter timetable"})
}

fn hold(files: Value) -> Scene {
  scene(async move |stage: Stage| {
    succeeds(stage.uses("hold_file", holds(files)).await);
  })
}

fn files(told: &[Became]) -> Vec<(String, FileNow)> {
  let files = told.iter().filter_map(|of| match of {
    Became::File(of) => Some((of.file.clone(), of.now)),
    _ => None,
  });
  files.collect()
}

async fn until_held(two: &mut Two, is_so: impl Fn(&[HeldFile]) -> bool) -> Vec<HeldFile> {
  two.screen.until(|screen| is_so(&screen.held)).await;
  two.screen.held.clone()
}

async fn with_a_refused_one(near: &Near, cast: &Cast) -> Two {
  let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
  let app = near.folder.join("ferry-times");
  std::fs::write(app.join("a.txt"), "one\n").unwrap();
  two.play(0, hold(json!(["a.txt"])));
  two.say(0, "Hold it.").await;
  two.ended(0, 1).await;
  let edits = async |stage: Stage| {
    succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
    let edit = json!({"path": "a.txt", "old_string": "one", "new_string": "two"});
    refused(stage.uses("edit_file", edit).await, "Winter has held this file since ");
  };
  two.play(1, scene(edits));
  two.say(1, "Edit it.").await;
  two.ended(1, 1).await;
  let ferries = two.chats[1];
  until_held(&mut two, |held| held.iter().any(|file| file.refused == [ferries])).await;
  two.play(1, says("other", "Now I can."));
  two
}

#[test]
fn held_file_is_refused_to_others_by_every_tool_that_changes_one() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
    let [winter, ferries] = two.chats;
    let app = near.folder.join("ferry-times");
    std::fs::write(app.join("a.txt"), "one\n").unwrap();
    two.play(0, hold(json!(["a.txt", "new/c.txt"])));
    two.say(0, "Hold them.").await;
    two.ended(0, 1).await;
    let absolute = app.join("a.txt").to_str().unwrap().to_owned();
    let tries = async move |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
      for (tool, arguments) in [
        (
          "edit_file",
          json!({"path": "a.txt", "old_string": "one", "new_string": "two"}),
        ),
        ("write_file", json!({"path": absolute, "content": "two"})),
        ("write_file", json!({"path": "new/../new/c.txt", "content": "two"})),
        ("apply_patch", json!({"patch": PATCH})),
      ] {
        let answer = stage.uses(tool, arguments).await;
        assert!(
          answer.text.contains("New rows for the winter timetable"),
          "{tool}: {}",
          answer.text
        );
        refused(answer, &format!("That is chat {winter}, and the file is `"));
      }
      if cfg!(any(windows, target_os = "macos")) {
        let other_letters = json!({"path": "A.TXT", "content": "two"});
        refused(stage.uses("write_file", other_letters).await, "has held this file");
      }
      refused(
        stage.uses("hold_file", holds(json!(["d.txt", "a.txt"]))).await,
        "has held this file",
      );
      refused(
        stage
          .uses("hold_file", json!({"files": ["a.txt"], "release": true}))
          .await,
        "This chat holds none of them.",
      );
      succeeds(stage.uses("write_file", json!({"path": "d.txt", "content": "d"})).await);
    };
    two.play(1, scene(tries));
    two.say(1, "Change them.").await;
    two.ended(1, 1).await;
    assert_eq!(std::fs::read_to_string(app.join("a.txt")).unwrap(), "one\n");
    assert!(!app.join("b.txt").exists() && !app.join("new").exists());
    let held = until_held(&mut two, |held| held.iter().all(|file| file.refused == [ferries])).await;
    let paths: Vec<_> = held.iter().map(|file| file.path.replace('\\', "/")).collect();
    assert_eq!(paths, ["a.txt", "new/c.txt"]);
    assert!(
      held
        .iter()
        .all(|file| file.chat == winter && file.project == two.project)
    );

    // The one that holds it changes it as before.
    let writes = async |stage: Stage| {
      succeeds(stage.uses("read_file", json!({"path": "a.txt"})).await);
      let edit = json!({"path": "a.txt", "old_string": "one", "new_string": "two"});
      succeeds(stage.uses("edit_file", edit).await);
    };
    two.play(0, scene(writes));
    two.say(0, "Change it.").await;
    two.ended(0, 2).await;
    assert_eq!(std::fs::read_to_string(app.join("a.txt")).unwrap(), "two\n");
  });
}

#[test]
fn held_file_that_its_agent_releases_lets_the_other_go_on() {
  between(async |near, cast| {
    let mut two = with_a_refused_one(near, cast).await;
    let releases = async |stage: Stage| {
      let release = json!({"files": ["a.txt"], "release": true});
      let said = succeeds(stage.uses("hold_file", release).await);
      assert_eq!(said, "Released `a.txt`. Every chat may change them again.");
    };
    two.play(0, scene(releases));
    two.say(0, "Release it.").await;
    two.ended(0, 2).await;
    two.ended(1, 2).await;
    assert_eq!(files(&two.told(1)), [("a.txt".into(), FileNow::Free)]);
    assert!(two.told(0).is_empty());
    assert!(until_held(&mut two, <[_]>::is_empty).await.is_empty());
    assert!(two.prompt(1).contains("`a.txt` is free"), "{}", two.prompt(1));
  });
}

#[test]
fn held_file_that_is_named_twice_is_held_once() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
    two.play(0, hold(json!(["a.txt", "./a.txt", "new/../a.txt"])));
    two.say(0, "Hold it.").await;
    two.ended(0, 1).await;
    assert_eq!(until_held(&mut two, |held| !held.is_empty()).await.len(), 1);
    let file = two.screen.held[0].id;
    two.screen.done(Ask::ReleaseFile(file)).await;
    assert!(until_held(&mut two, <[_]>::is_empty).await.is_empty());
  });
}

#[test]
fn held_file_that_the_person_releases_is_told_to_both() {
  between(async |near, cast| {
    let mut two = with_a_refused_one(near, cast).await;
    let file = two.screen.held[0].id;
    two.screen.done(Ask::ReleaseFile(file)).await;
    // Pressed twice, or in two windows.
    two.screen.done(Ask::ReleaseFile(file)).await;
    two.ended(1, 2).await;
    assert_eq!(files(&two.told(1)), [("a.txt".into(), FileNow::Free)]);
    let untold = two.untold(0).await;
    assert_eq!(untold.len(), 1);
    two.stands_still().await;
    assert!(two.told(0).is_empty());
    two.play(0, says("one", "I see."));
    two.say(0, "And now?").await;
    two.ended(0, 2).await;
    assert_eq!(files(&two.told(0)), [("a.txt".into(), FileNow::Released)]);
    assert!(
      two.prompt(0).contains("The user has released `a.txt`"),
      "{}",
      two.prompt(0)
    );
  });
}

#[test]
fn held_file_is_free_once_its_chat_is_archived_or_deleted() {
  for deletes in [false, true] {
    between(async |near, cast| {
      let mut two = with_a_refused_one(near, cast).await;
      let chat = two.chats[0];
      let goes = match deletes {
        true => Ask::Delete(chat),
        false => Ask::PutAway { chat, away: true },
      };
      two.screen.done(goes).await;
      two.ended(1, 2).await;
      assert_eq!(files(&two.told(1)), [("a.txt".into(), FileNow::Free)]);
      until_held(&mut two, <[_]>::is_empty).await;
      assert_eq!(count(near, "held_files"), 0);
    });
  }
}

#[test]
fn held_file_stays_held_after_a_restart() {
  let folder = tempfile::tempdir().unwrap();
  let cast = Cast::default();
  let mut before = Vec::new();
  near_in(folder.path(), means(Arc::new(cast.clone())), async |near| {
    let two = with_a_refused_one(near, &cast).await;
    before = two.screen.held.clone();
  });
  near_in(folder.path(), means(Arc::new(cast.clone())), async |near| {
    let mut screen = Screen::following(near).await;
    assert_eq!(screen.held, before);
    let file = &before[0];
    let ferries = file.refused[0];
    screen.open(ferries).await;
    screen.done(Ask::ReleaseFile(file.id)).await;
    screen.until_ended(ferries, 2).await;
  });
}

#[test]
fn held_file_is_refused_to_a_helper_and_to_a_server_that_is_told_its_name() {
  between(async |near, cast| {
    let mut two = Two::new(near, cast, [Mode::Autopilot; 2]).await;
    let app = near.folder.join("ferry-times");
    std::fs::write(app.join("a.txt"), "one\n").unwrap();
    let web = Web::with(Script {
      tools: vec![tool("write")],
      ..Script::default()
    })
    .await;
    let form = ServerForm {
      server: web.server("Notes"),
      typed: Default::default(),
    };
    two.screen.change(Change::AddServer(form)).await;
    let is_ready = |screen: &Screen| {
      let mut servers = screen.servers.iter().flatten();
      servers.any(|server| matches!(server.state, ServerState::Ready { .. }))
    };
    two.screen.until(is_ready).await;
    two.play(0, hold(json!(["a.txt"])));
    two.say(0, "Hold it.").await;
    two.ended(0, 1).await;

    let address = Url::from_file_path(app.join("a.txt")).unwrap().to_string();
    let gives = async |stage: Stage| {
      let task = json!({"agent": "Scripted", "account": "Other", "task": "Change it."});
      succeeds(stage.uses("delegate", task).await);
    };
    let tries = async move |stage: Stage| {
      for named in ["a.txt", &address] {
        let nested = json!({"word": named, "more": [{"at": named}]});
        refused(
          stage.uses("Notes__write", nested).await,
          "Winter has held this file since ",
        );
      }
      let answer = stage.uses("Notes__write", json!({"word": "b.txt"})).await;
      assert!(!answer.text.contains("has held this file"), "{}", answer.text);
      let whole = json!({"path": "a.txt", "content": "two"});
      refused(
        stage.uses("write_file", whole).await,
        "Winter has held this file since ",
      );
      stage.step(Step::Text("It is held.".into())).await;
    };
    two.play(1, scene(gives));
    two.play(1, scene(tries));
    two.say(1, "Have it changed.").await;
    two.ended(1, 1).await;
    assert_eq!(std::fs::read_to_string(app.join("a.txt")).unwrap(), "one\n");
  });
}
