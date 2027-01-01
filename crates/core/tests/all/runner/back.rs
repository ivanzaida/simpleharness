use std::fs;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::tools::Image;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::chat::{ChatId, Message, Now, Outcome, What};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::Change;
use simpleharness_link::turn::{Ended, FailureKind};
use tokio_util::sync::CancellationToken;

use super::near::{near, near_in, until};
use super::screen::{Opened, Screen, is_a_sentence, say, with};
use super::{means, waits_for, writes};
use crate::support::model::Say;

pub(super) fn message(text: &str) -> Message {
  Message {
    text: text.into(),
    images: Vec::new(),
    command: None,
    device: None,
  }
}

fn went_back(text: &str) -> Result<Reply, Refusal> {
  Ok(Reply::WentBack(message(text)))
}

pub(super) fn said(opened: &Opened) -> Vec<u64> {
  let said = opened
    .entries
    .iter()
    .filter(|entry| matches!(entry.what, What::Said(_)));
  said.map(|entry| entry.number).collect()
}

fn instead(of: u64, chat: ChatId, account: &str, message: Message) -> Ask {
  Ask::SayInstead {
    thinking_since: None,
    chat,
    of,
    message,
    with: with(account),
  }
}

pub(super) async fn is_quiet(screen: &mut Screen, chat: ChatId) {
  screen.until(|screen| screen.now(chat) == Some(Now::Idle)).await;
}

pub(super) async fn late(near: &super::near::Near, chat: ChatId) -> Screen {
  let mut late = Screen::following(near).await;
  let last = late.open(chat).await;
  late.until(|late| late.open[&chat].last() == last).await;
  late
}

#[test]
fn thought_start_reaches_another_window_for_both_say_and_say_instead() {
  near(Arc::new(OfSettings), async |near| {
    let (mut one, _model, account, project) = near.set_up([Say::text("One."), Say::text("Two.")]).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    for since in [1234, 5678] {
      let mut ask = match said(&one.open[&chat]).first() {
        None => say(chat, &account, "First."),
        Some(of) => instead(*of, chat, &account, message("Second.")),
      };
      match &mut ask {
        Ask::Say { thinking_since, .. } | Ask::SayInstead { thinking_since, .. } => *thinking_since = Some(since),
        _ => unreachable!(),
      }
      one.done(ask).await;
      one
        .until(|s| s.open[&chat].entries.iter().any(|e| e.thinking_since == Some(since)))
        .await;
      one.until_ended(chat, 1).await;
      is_quiet(&mut one, chat).await;
      let reopened = late(near, chat).await;
      let entries = &reopened.open[&chat].entries;
      assert!(entries.iter().any(|entry| matches!(entry.what, What::Begun(_))));
      for entry in entries {
        assert_eq!(
          entry.thinking_since,
          matches!(entry.what, What::Begun(_)).then_some(since)
        );
      }
    }
  });
}

#[test]
fn runner_goes_back_in_every_window_and_keeps_to_it_after_a_new_start() {
  let folder = tempfile::tempdir().unwrap();
  let (mut chat, mut left) = (0, Opened::default());
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let script = [
      waits_for("never", true),
      Say::text("It runs."),
      writes("two.txt", "Two."),
      Say::text("It is written."),
      Say::text("Three."),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    chat = one.begin(&project, Some(Mode::Autopilot)).await;
    let mut other = Screen::following(near).await;
    for screen in [&mut one, &mut other] {
      screen.open(chat).await;
    }
    for (turn, text) in ["Run it.", "Write it.", "Three?"].into_iter().enumerate() {
      one.say(chat, &account, text).await;
      one.until_ended(chat, turn + 1).await;
      is_quiet(&mut one, chat).await;
    }
    other.until_ended(chat, 3).await;
    let messages = said(&one.open[&chat]);
    let files = one.open[&chat].files.clone();
    assert_eq!(files.as_ref().map(Vec::len), Some(1));

    let back = |before| Ask::GoBack { chat, before };
    assert_eq!(one.ask(back(messages[1])).await, went_back("Write it."));
    let before = one.open[&chat]
      .entries
      .iter()
      .rposition(|entry| entry.number < messages[1]);
    let before = one.open[&chat].entries[before.unwrap()].clone();
    for screen in [&mut one, &mut other] {
      screen.until(|screen| screen.open[&chat].back == [before.number]).await;
      screen
        .until(|screen| screen.shown(chat).chat.changed == before.at)
        .await;
      assert_eq!(screen.shown(chat).chat.ended, Some(Outcome::Done));
      assert_eq!(screen.open[&chat].entries.last(), Some(&before));
      assert_eq!(screen.commands(chat), Some(1));
      assert_eq!(screen.open[&chat].tasks.as_ref().map(Vec::len), Some(1));
      assert_eq!(screen.open[&chat].files, files);
    }
    let there = late(near, chat).await;
    assert_eq!(there.open[&chat].told(), one.open[&chat].told());

    for gone in [messages[1], messages[2], before.number] {
      let refusal = one.refused(back(gone)).await;
      is_a_sentence(&refusal);
      assert_eq!(refusal.told.sentence, "This message is no longer in the chat.");
    }
    let task = one.open[&chat].tasks.as_ref().unwrap()[0].id;
    one.done(Ask::StopTask { chat, task }).await;
    left = one.open[&chat].clone();
  });

  // Nobody can work in it without its folder, but one can still go back.
  fs::remove_dir_all(folder.path().join("ferry-times")).unwrap();
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let mut one = late(near, chat).await;
    assert_eq!(one.open[&chat].told(), left.told());
    let first = said(&one.open[&chat])[0];
    let back = Ask::GoBack { chat, before: first };
    assert_eq!(one.ask(back.clone()).await, went_back("Run it."));
    one.until(|one| one.open[&chat].entries.is_empty()).await;
    assert_eq!(
      one
        .ask(Ask::Open {
          chat,
          after: 0,
          look: 9
        })
        .await,
      Ok(Reply::Opened(0))
    );
    assert_eq!(one.shown(chat).chat.title, "Run it.");
    is_a_sentence(&one.refused(back).await);
    is_a_sentence(&one.refused(Ask::GoBack { chat: 77, before: 1 }).await);
  });
}

#[test]
fn runner_goes_back_only_once_nobody_works_and_right_after_a_stop() {
  const ROUNDS: usize = 20;
  near(Arc::new(OfSettings), async |near| {
    let never = CancellationToken::new();
    let hands_on = || Say::call("delegate", json!({"agent": "Scripted", "task": "look"}));
    let script = (0..ROUNDS).flat_map(|_| [hands_on(), Say::after(&never, Say::text("Too late."))]);
    let (mut one, model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    for round in 1..=ROUNDS {
      one.say(chat, &account, "go").await;
      let helps = |one: &Screen| {
        let mut entries = one.open[&chat].entries.iter();
        entries.any(|entry| matches!(entry.what, What::Helped(_)))
      };
      one.until(helps).await;
      until(|| model.asked().len() == 2 * round).await;
      let before = said(&one.open[&chat])[0];
      let refusal = one.refused(Ask::GoBack { chat, before }).await;
      is_a_sentence(&refusal);
      assert!(
        refusal.told.sentence.starts_with("An agent is still working"),
        "{refusal:?}"
      );
      // Not waited for, like two presses of a person.
      let (stopped, back) = tokio::join!(one.ask(Ask::Stop(chat)), one.ask(Ask::GoBack { chat, before }));
      assert_eq!(stopped, Ok(Reply::Done));
      if back.is_err() {
        assert_eq!(one.ask(Ask::GoBack { chat, before }).await, went_back("go"));
      } else {
        assert_eq!(back, went_back("go"));
      }
      one.until(|one| one.open[&chat].entries.is_empty()).await;
    }
    until(|| !near.work.works()).await;
    let there = late(near, chat).await;
    assert_eq!(there.open[&chat].entries, []);
    assert_eq!(there.shown(chat).chat.ended, None);
  });
}

#[test]
fn runner_goes_back_while_another_window_sends_a_message() {
  const ROUNDS: usize = 40;
  near(Arc::new(OfSettings), async |near| {
    let script = (0..=2 * ROUNDS).map(|_| Say::text("Well."));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    other.open(chat).await;
    one.say(chat, &account, "first").await;
    one.until_ended(chat, 1).await;
    for round in 0..ROUNDS {
      let first = said(&one.open[&chat])[0];
      let back = Ask::GoBack { chat, before: first };
      let more = say(chat, &account, &format!("more {round}"));
      let (went, sent) = tokio::join!(one.ask(back), other.ask(more));
      assert_eq!(sent, Ok(Reply::Done));
      let stays = match went {
        Ok(_) => 0,
        Err(refusal) => {
          is_a_sentence(&refusal);
          one.open[&chat].ends().len()
        }
      };
      for screen in [&mut one, &mut other] {
        let is_over = |screen: &Screen| {
          let mut entries = screen.open[&chat].entries.iter().rev();
          let is_new = |what: &What| matches!(what, What::Said(text) if *text == format!("more {round}"));
          entries.next().is_some_and(|last| last.what == What::Ended(Ended::Done))
            && entries
              .take_while(|entry| !matches!(entry.what, What::Ended(_)))
              .any(|entry| is_new(&entry.what))
        };
        screen.until(is_over).await;
        assert_eq!(screen.open[&chat].ends().len(), stays + 1);
      }
      assert_eq!(one.open[&chat].told(), other.open[&chat].told());
      let mut there = late(near, chat).await;
      assert_eq!(there.open[&chat].told(), one.open[&chat].told());
      is_quiet(&mut there, chat).await;
    }
  });
}

#[test]
fn runner_takes_nothing_out_for_a_message_that_it_refuses() {
  near(Arc::new(OfSettings), async |near| {
    let never = CancellationToken::new();
    let script = [
      Say::text("One."),
      Say::text("New."),
      Say::after(&never, Say::text("Too late.")),
    ];
    let (mut one, model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    other.open(chat).await;
    one.say(chat, &account, "One?").await;
    one.until_ended(chat, 1).await;
    is_quiet(&mut one, chat).await;
    let of = said(&one.open[&chat])[0];
    let before = one.open[&chat].told();

    let broken = Message {
      images: vec![Image {
        media_type: "image/png".into(),
        bytes: b"no picture".as_slice().into(),
      }],
      ..message("Look.")
    };
    let refusal = one.refused(instead(of, chat, &account, broken)).await;
    assert_eq!(refusal.kind, FailureKind::Picture(0));
    let refusals = [
      one.refused(instead(of, chat, "nobody", message("1?"))).await,
      one.refused(instead(of, chat, &account, message(" \u{200b}"))).await,
      one.refused(instead(of + 1, chat, &account, message("1?"))).await,
      one.refused(instead(of, 77, &account, message("1?"))).await,
    ];
    refusals.iter().for_each(is_a_sentence);
    let there = late(near, chat).await;
    assert_eq!(there.open[&chat].told(), before);
    assert!(one.open[&chat].back.is_empty());

    let press = instead(of, chat, &account, message("1?"));
    let (first_press, second_press) = tokio::join!(one.ask(press.clone()), one.ask(press));
    let (done, refused) = match first_press {
      Ok(_) => (first_press, second_press),
      Err(_) => (second_press, first_press),
    };
    assert_eq!(done, Ok(Reply::Done));
    is_a_sentence(&refused.unwrap_err());
    for screen in [&mut one, &mut other] {
      let has_new = |screen: &Screen| screen.open[&chat].text() == "New." && screen.open[&chat].ends().len() == 1;
      screen.until(has_new).await;
      assert_eq!(screen.open[&chat].back, [0]);
      assert_eq!(said(&screen.open[&chat]).len(), 1);
    }
    let asked = model.asked()[1].body["messages"].to_string();
    assert!(asked.contains("1?") && !asked.contains("One"), "{asked}");

    is_quiet(&mut one, chat).await;
    let of = said(&one.open[&chat])[0];
    one.done(instead(of, chat, &account, message("One more."))).await;
    let refusal = one.refused(instead(of, chat, &account, message("No."))).await;
    assert!(
      refusal.told.sentence.starts_with("An agent is still working"),
      "{refusal:?}"
    );
    one.done(Ask::Stop(chat)).await;
    one.until(|one| one.open[&chat].ends() == [Ended::Stopped]).await;
  });
}

#[test]
fn runner_goes_back_with_the_files_of_a_project_that_is_still_in_the_list() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      writes("one.txt", "One."),
      Say::text("It is written."),
      writes("two.txt", "Two."),
      Say::call(
        "edit_file",
        json!({"path": "one.txt", "old_string": "One", "new_string": "1"}),
      ),
      Say::text("They are written."),
      Say::call(
        "apply_patch",
        json!({"patch": "*** Begin Patch\n*** Delete File: one.txt\n*** End Patch"}),
      ),
      Say::text("I have not read it."),
    ];
    let (mut one, model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    for screen in [&mut one, &mut other] {
      screen.open(chat).await;
    }
    for (turn, text) in ["Write one.", "Write both."].into_iter().enumerate() {
      one.say(chat, &account, text).await;
      one.until_ended(chat, turn + 1).await;
      is_quiet(&mut one, chat).await;
    }
    one.done(Ask::Mode { chat, mode: Mode::Read }).await;
    let messages = said(&one.open[&chat]);
    let folder = std::path::Path::new(&project);
    let on_disk = |name: &str| fs::read_to_string(folder.join(name)).ok();

    let returning = |path: &str, what| Returning {
      path: path.into(),
      what,
    };
    let would = |before| Ask::FilesOfGoingBack { chat, before };
    let lines = Some(Lines { added: 1, removed: 1 });
    let expected = [
      returning("one.txt", Returns::AsItWas(lines)),
      returning("two.txt", Returns::IsDeleted),
    ];
    let files = one.ask(would(messages[1])).await;
    assert_eq!(files, Ok(Reply::FilesOfGoingBack(expected.to_vec())));
    assert_eq!(
      (on_disk("one.txt"), on_disk("two.txt")),
      (Some("1.".into()), Some("Two.".into()))
    );

    let with_files = |before, files: &[&str]| Ask::GoBackWithFiles {
      chat,
      before,
      files: files.iter().map(|file| file.to_string()).collect(),
    };
    fs::write(folder.join("two.txt"), "By a person.").unwrap();
    let went_back = one.ask(with_files(messages[1], &["one.txt", "two.txt"])).await;
    let expected = Reply::WentBackWithFiles {
      message: message("Write both."),
      stay_after_all: vec![returning("two.txt", Returns::Stays(Stays::ChangedSince))],
    };
    assert_eq!(went_back, Ok(expected));
    assert_eq!(on_disk("one.txt").unwrap(), "One.");
    assert_eq!(on_disk("two.txt").unwrap(), "By a person.");
    for screen in [&mut one, &mut other] {
      let agrees = |screen: &Screen| {
        let files = files_of(screen, chat);
        files == ["one.txt +1 -0", "two.txt +1 -0"] && said(&screen.open[&chat]) == messages[..1]
      };
      screen.until(agrees).await;
    }

    one
      .done(Ask::Mode {
        chat,
        mode: Mode::Autopilot,
      })
      .await;
    one.say(chat, &account, "Delete it.").await;
    one.until_ended(chat, 2).await;
    is_quiet(&mut one, chat).await;
    let asked = model.asked().last().unwrap().body.to_string();
    assert!(asked.contains("You have not read `one.txt`"), "{asked}");
    let new = said(&one.open[&chat])[1];
    assert_eq!(one.ask(would(new)).await, Ok(Reply::FilesOfGoingBack(Vec::new())));

    one.change(Change::RemoveProject(project.clone())).await;
    let out_of_reach = ["one.txt", "two.txt"].map(|path| returning(path, Returns::Stays(Stays::OutOfReach)));
    let files = one.ask(would(messages[0])).await;
    assert_eq!(files, Ok(Reply::FilesOfGoingBack(out_of_reach.to_vec())));
    let went_back = one.ask(with_files(messages[0], &["one.txt", "two.txt"])).await;
    let expected = Reply::WentBackWithFiles {
      message: message("Write one."),
      stay_after_all: out_of_reach.to_vec(),
    };
    assert_eq!(went_back, Ok(expected));
    assert_eq!(on_disk("one.txt").unwrap(), "One.");
  });
}

#[test]
fn runner_takes_out_of_the_list_what_a_person_has_undone_whichever_way_one_goes_back() {
  let folder = tempfile::tempdir().unwrap();
  let undoes = |name: &str| fs::remove_file(folder.path().join("ferry-times").join(name)).unwrap();
  let mut chat = 0;
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let script = [
      writes("one.txt", "One."),
      Say::text("It is written."),
      Say::text("Nothing."),
      writes("two.txt", "Two."),
      Say::text("It is written."),
      writes("three.txt", "Three."),
      Say::text("It is written."),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.say(chat, &account, "Write one.").await;
    one.until(|one| files_of(one, chat) == ["one.txt +1 -0"]).await;
    is_quiet(&mut one, chat).await;
    undoes("one.txt");
    let of = said(&one.open[&chat])[0];
    one.done(instead(of, chat, &account, message("Write nothing."))).await;
    let has_none = |one: &Screen| files_of(one, chat).is_empty();
    one
      .until(|one| has_none(one) && one.open[&chat].text() == "Nothing.")
      .await;
    is_quiet(&mut one, chat).await;

    one.say(chat, &account, "Write two.").await;
    one.until(|one| files_of(one, chat) == ["two.txt +1 -0"]).await;
    is_quiet(&mut one, chat).await;
    undoes("two.txt");
    let before = said(&one.open[&chat])[1];
    assert_eq!(one.ask(Ask::GoBack { chat, before }).await, went_back("Write two."));
    one.until(has_none).await;

    one.say(chat, &account, "Write three.").await;
    one.until(|one| files_of(one, chat) == ["three.txt +1 -0"]).await;
    is_quiet(&mut one, chat).await;
  });

  undoes("three.txt");
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let mut one = late(near, chat).await;
    // It is in the list that was saved, and leaves it as soon as somebody has looked at the disk.
    let has_none = |one: &Screen| one.open[&chat].files.as_ref().is_some_and(Vec::is_empty);
    one.until(has_none).await;
    let before = said(&one.open[&chat])[1];
    assert_eq!(one.ask(Ask::GoBack { chat, before }).await, went_back("Write three."));
    one.until(|one| said(&one.open[&chat]).len() == 1).await;
    assert!(has_none(&one));
  });
}

fn files_of(screen: &Screen, chat: ChatId) -> Vec<String> {
  let files = screen.open[&chat].files.iter().flatten();
  let in_short = files.map(|file| {
    let Lines { added, removed } = file.lines.unwrap_or_default();
    format!("{} +{added} -{removed}", file.path)
  });
  in_short.collect()
}
