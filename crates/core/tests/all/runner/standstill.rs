use std::path::Path;
use std::sync::Arc;

use simpleharness_core::work::Means;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Goes, Waiting};
use simpleharness_link::later::Every;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::serve::Service;

use super::ends::{begun, hold_log};
use super::later::{MORNING, millis, plan, until_planned};
use super::means;
use super::near::{Near, near_in, until};
use super::screen::{Screen, is_a_sentence, say};
use super::waiting::{Desk, Is, NOT_SENT, Seats, Set, set, until_rows};
use crate::support::clock::Played;

const NINE: &str = MORNING;
const NEXT_DAY: &str = "2026-12-11T09:00";

fn near(desk: &Arc<Desk>, test: impl AsyncFnOnce(&Near, &Played)) {
  let folder = tempfile::tempdir().unwrap();
  near_at(folder.path(), desk, &Played::anywhere(), test);
}

fn near_at(folder: &Path, desk: &Arc<Desk>, clock: &Arc<Played>, test: impl AsyncFnOnce(&Near, &Played)) {
  let means = Means {
    clock: clock.clone(),
    ..means(Arc::new(Seats(desk.clone())))
  };
  near_in(folder, means, async |near| test(near, clock).await);
}

async fn is_stopped(screen: &mut Screen, chat: ChatId, words: &str, was_for: &str) {
  let was_for = Some(millis(was_for));
  let is_so = |row: &Waiting| {
    let was_stopped = matches!(&row.goes, Goes::NotSent(Some(why)) if why.told.key == "later.stopped");
    row.words == words && row.was_for == was_for && was_stopped
  };
  screen
    .until(|screen| screen.open[&chat].waiting.iter().flatten().any(is_so))
    .await;
  screen.until(|screen| screen.shown(chat).chat.missed == was_for).await;
}

#[test]
fn later_messages_do_not_go_once_everything_was_stopped_until_somebody_is_there_again() {
  for how in ["keeps working", "opens a window", "says something", "plans something"] {
    let desk = Desk::new();
    near(&desk, async |near, clock| {
      let Set { one, chat, account, .. } = set(near).await;
      let mut other = Screen::following(near).await;
      other.open(chat).await;
      one.done(plan(chat, &account, "Look", NINE, Some(Every::Day))).await;
      assert!(!near.work.ends_with_its_windows());
      one.done(Ask::StopAll).await;
      assert!(near.work.ends_with_its_windows() && !near.work.works());
      clock.sleeps_until(NINE);
      is_stopped(&mut other, chat, "Look", NINE).await;
      until_planned(&mut other, chat, &[("Look", millis(NEXT_DAY))]).await;

      // It can have been on its way in the window that is about to close.
      is_a_sentence(&one.refused(say(chat, &account, "On its way")).await);
      one.done(plan(chat, &account, "Later", "2026-12-12T09:00", None)).await;
      assert!(near.work.ends_with_its_windows() && desk.prompts().is_empty());

      let mut turns = 0;
      match how {
        "keeps working" => one.done(Ask::KeepWorking).await,
        "opens a window" => drop(Screen::following(near).await),
        "says something" => {
          other.done(say(chat, &account, "Go on")).await;
          desk.ends(1);
          turns += 1;
          other.until_ended(chat, turns).await;
        }
        _ => other.done(plan(chat, &account, "Mine", "2026-12-12T09:30", None)).await,
      }
      assert!(!near.work.ends_with_its_windows(), "somebody {how}");
      clock.sleeps_until(NEXT_DAY);
      desk.ends(1);
      other.until_ended(chat, turns + 1).await;
      until(|| !near.work.works()).await;
      // Before it stands what was said until then.
      assert!(desk.prompts().last().unwrap().ends_with("Look"), "somebody {how}");
    });
  }
}

#[test]
fn later_message_whose_time_has_just_come_does_not_go_once_everything_is_stopped() {
  let desk = Desk::new();
  near(&desk, async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let busy = one.begin(&project, None).await;
    one.open(busy).await;
    one.say(busy, &account, "Work").await;
    until(|| desk.prompts() == ["Work"]).await;
    desk.is.send_replace(Is::Silent);
    let asked = desk.asked();
    for chat in [chat, busy] {
      one.done(plan(chat, &account, "Look", NINE, None)).await;
    }
    clock.sleeps_until(NINE);
    until(|| desk.asked() > asked).await;
    until_rows(&mut one, chat, &[("Look", Goes::Now)]).await;
    one
      .until(|one| one.open[&busy].waiting.iter().flatten().count() == 1)
      .await;

    one.done(Ask::StopAll).await;
    assert!(!near.work.works());
    desk.is.send_replace(Is::Good);
    for chat in [chat, busy] {
      is_stopped(&mut one, chat, "Look", NINE).await;
    }
    assert_eq!(desk.prompts(), ["Work"]);
    assert_eq!(one.open[&chat].ends(), []);
    one.until_ended(busy, 1).await;
  });
}

#[test]
fn runner_leaves_alone_what_another_window_goes_on_with_while_everything_still_stops() {
  for says_something in [false, true] {
    let desk = Desk::new();
    near(&desk, async |near, clock| {
      let Set {
        one,
        chat,
        account,
        project,
        ..
      } = set(near).await;
      let slow = one.begin(&project, None).await;
      one.done(plan(chat, &account, "Look", NINE, None)).await;
      let mut other = Screen::following(near).await;
      other.open(chat).await;
      let log = hold_log(near, slow);
      let said = begun(&one, say(slow, &account, "Work")).await;
      let stopped = begun(&one, Ask::StopAll).await;
      assert!(near.work.ends_with_its_windows());

      let goes = match says_something {
        true => {
          other.done(say(chat, &account, "Go on")).await;
          Goes::AfterTurn("Scripted".into())
        }
        false => {
          other.done(Ask::KeepWorking).await;
          desk.is.send_replace(Is::Silent);
          Goes::Now
        }
      };
      clock.sleeps_until(NINE);
      until_rows(&mut other, chat, &[("Look", goes.clone())]).await;
      assert!(stopped.waits(), "its turn is still about to begin");
      drop(log);
      stopped.reply().await.unwrap();
      drop(said);

      other
        .done(Ask::Mode {
          chat,
          mode: Mode::Write,
        })
        .await;
      until_rows(&mut other, chat, &[("Look", goes)]).await;
      desk.is.send_replace(Is::Good);
      desk.ends(2);
      other.until_ended(chat, 1 + usize::from(says_something)).await;
      assert!(desk.prompts().last().unwrap().ends_with("Look"), "{:?}", desk.prompts());
    });
  }
}

#[test]
fn later_messages_rest_after_a_press_that_finds_nothing_to_send() {
  let desk = Desk::new();
  near(&desk, async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let busy = one.begin(&project, None).await;
    one.open(busy).await;
    one.say(busy, &account, "Work").await;
    one.say(busy, &account, "Next").await;
    one.done(plan(chat, &account, "Look", NINE, None)).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one.done(Ask::StopAll).await;
    until_rows(&mut one, busy, &[("Next", NOT_SENT)]).await;

    assert_eq!(other.ask(Ask::SendFirst { chat }).await, Ok(Reply::SentFirst(false)));
    assert!(near.work.ends_with_its_windows());
    clock.sleeps_until(NINE);
    is_stopped(&mut other, chat, "Look", NINE).await;
    assert_eq!(other.ask(Ask::SendFirst { chat }).await, Ok(Reply::SentFirst(false)));
    assert!(near.work.ends_with_its_windows());

    let sent = other.ask(Ask::SendFirst { chat: busy }).await;
    assert_eq!(sent, Ok(Reply::SentFirst(true)));
    assert!(!near.work.ends_with_its_windows());
    desk.ends(1);
    until_rows(&mut one, busy, &[]).await;
    until(|| !near.work.works()).await;
  });
}

#[test]
fn later_message_that_a_window_was_changing_does_not_go_once_everything_was_stopped() {
  let desk = Desk::new();
  near(&desk, async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one.done(plan(chat, &account, "Look", NINE, None)).await;
    until_planned(&mut one, chat, &[("Look", millis(NINE))]).await;
    let planned = one.open[&chat].planned[0].number;
    assert!(one.ask(Ask::HoldPlanned { chat, planned }).await.is_ok());
    until_planned(&mut other, chat, &[]).await;
    clock.sleeps_until(NINE);
    one.done(Ask::StopAll).await;
    drop(one);
    is_stopped(&mut other, chat, "Look", NINE).await;
    assert!(desk.prompts().is_empty() && near.work.ends_with_its_windows());
  });
}

#[test]
fn later_message_goes_with_the_next_runner_only_if_that_is_there_at_its_time() {
  let (folder, desk, clock) = (tempfile::tempdir().unwrap(), Desk::new(), Played::anywhere());
  let mut chat = 0;
  near_at(folder.path(), &desk, &clock, async |near, _| {
    let set = set(near).await;
    chat = set.chat;
    for (words, at) in [("Before", "2026-12-10T08:57"), ("After", NINE)] {
      set.one.done(plan(chat, &set.account, words, at, None)).await;
    }
    set.one.done(Ask::StopAll).await;
  });
  // Without the stop both would only be a little late.
  clock.sleeps_until("2026-12-10T08:59");
  near_at(folder.path(), &desk, &clock, async |near, clock| {
    let mut one = Screen::following(near).await;
    one.open(chat).await;
    until_rows(&mut one, chat, &[("Before", NOT_SENT)]).await;
    let was_for = Some(millis("2026-12-10T08:57"));
    one.until(|one| one.shown(chat).chat.missed == was_for).await;
    until_planned(&mut one, chat, &[("After", millis(NINE))]).await;
    clock.passes(1);
    desk.ends(1);
    one.until_ended(chat, 1).await;
  });
  assert_eq!(desk.prompts(), ["After"]);
}
