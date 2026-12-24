use std::fs;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::tools::Image;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message, Now, Outcome, What};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::serve::Service;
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
  }
}

fn went_back(text: &str) -> Result<Reply, Refusal> {
  Ok(Reply::WentBack(message(text)))
}

/// The numbers of the messages.
pub(super) fn said(opened: &Opened) -> Vec<u64> {
  let said = opened
    .entries
    .iter()
    .filter(|entry| matches!(entry.what, What::Said(_)));
  said.map(|entry| entry.number).collect()
}

fn instead(of: u64, chat: ChatId, account: &str, message: Message) -> Ask {
  Ask::SayInstead {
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
      // What was printed there is still being printed, and the file is still written.
      assert_eq!(screen.commands(chat), Some(1));
      assert_eq!(screen.open[&chat].tasks.as_ref().map(Vec::len), Some(1));
      assert_eq!(screen.open[&chat].files, files);
    }
    let there = late(near, chat).await;
    assert_eq!(there.open[&chat].told(), one.open[&chat].told());

    // The second press of the same button comes too late, and changes nothing.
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

    // Two presses of the same button: the first counts, and the second changes nothing.
    let ask = instead(of, chat, &account, message("1?"));
    let (first, second) = tokio::join!(one.ask(ask.clone()), one.ask(ask));
    let (done, refused) = match first {
      Ok(_) => (first, second),
      Err(_) => (second, first),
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
