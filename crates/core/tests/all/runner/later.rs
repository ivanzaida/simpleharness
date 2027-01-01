use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_link::approval::{Mode, Need};
use simpleharness_link::chat::{ChatId, Goes, Message, Now, Question, Waiting, What};
use simpleharness_link::later::{Every, First, When};
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, Theme};
use simpleharness_link::turn::{Ended, FailureKind, Step};

use super::means;
use super::near::{Near, asks, near_in, until};
use super::screen::{Screen, is_a_sentence, with};
use super::waiting::{Desk, Is, NOT_SENT, Seats, Set, number, said, set, take_out, until_rows};
use crate::support::clock::Played;
use crate::support::model::Say;

fn near(agents: Arc<dyn Agents>, test: impl AsyncFnOnce(&Near, &Played)) {
  let folder = tempfile::tempdir().unwrap();
  near_at(folder.path(), agents, &Played::anywhere(), test);
}

fn near_at(folder: &Path, agents: Arc<dyn Agents>, clock: &Arc<Played>, test: impl AsyncFnOnce(&Near, &Played)) {
  let means = Means {
    clock: clock.clone(),
    ..means(agents)
  };
  near_in(folder, means, async |near| test(near, clock).await);
}

pub fn plan(chat: ChatId, account: &str, words: &str, first: &str, every: Option<Every>) -> Ask {
  Ask::Plan {
    chat,
    message: message(words),
    with: with(account),
    when: at(first, every),
  }
}

fn at(first: &str, every: Option<Every>) -> When {
  let first = First::At(first.into());
  When { first, every }
}

fn message(words: &str) -> Message {
  Message {
    text: words.into(),
    images: Vec::new(),
    command: None,
    device: None,
  }
}

pub fn millis(said: &str) -> u64 {
  millis_in(said, "Europe/Berlin")
}

fn millis_in(said: &str, zone: &str) -> u64 {
  let zone = jiff::tz::TimeZone::get(zone).unwrap();
  let clock = simpleharness_core::times::clock(said).unwrap();
  clock.to_zoned_datetime(zone).unwrap().timestamp().as_millisecond() as u64
}

fn planned(screen: &Screen, chat: ChatId) -> Vec<(String, u64)> {
  let planned = screen.open[&chat].planned.iter();
  planned
    .map(|planned| (planned.words.clone(), planned.times.next))
    .collect()
}

pub async fn until_planned(screen: &mut Screen, chat: ChatId, all: &[(&str, u64)]) {
  let all: Vec<_> = all.iter().map(|(words, next)| ((*words).to_owned(), *next)).collect();
  screen
    .until(|screen| screen.open[&chat].waiting.is_some() && planned(screen, chat) == all)
    .await;
}

pub const MORNING: &str = "2026-12-10T09:00";

#[test]
fn later_message_goes_by_itself_when_its_time_has_come() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let in_an_hour = Ask::Plan {
      chat,
      message: message("In an hour"),
      with: with(&other_account),
      when: When {
        first: First::InMinutes(60),
        every: None,
      },
    };
    one.done(in_an_hour).await;
    one
      .done(plan(chat, &account, "Look", MORNING, Some(Every::Weekday)))
      .await;
    let both = [("In an hour", millis("2026-12-09T15:20")), ("Look", millis(MORNING))];
    for screen in [&mut one, &mut other] {
      until_planned(screen, chat, &both).await;
      screen
        .until(|screen| screen.shown(chat).chat.next_planned == Some(both[0].1))
        .await;
      assert_eq!(screen.shown(chat).chat.title, "In an hour");
    }
    assert!(!near.work.works());
    let why = near.work.stays_for().unwrap();
    assert!(why.ends_with("the next one for 2026-12-09 15:20"), "{why}");

    clock.passes(59);
    clock.passes(1);
    desk.ends(1);
    for screen in [&mut one, &mut other] {
      screen.until_ended(chat, 1).await;
      until_planned(screen, chat, &both[1..]).await;
      assert_eq!(said(screen, chat), ["In an hour"]);
    }
    clock.sleeps_until("2026-12-10T09:04");
    desk.ends(1);
    one.until_ended(chat, 2).await;
    until_planned(&mut one, chat, &[("Look", millis("2026-12-11T09:00"))]).await;
    clock.sleeps_until("2026-12-11T09:10");
    desk.ends(1);
    one.until_ended(chat, 3).await;
    until_planned(&mut one, chat, &[("Look", millis("2026-12-14T09:00"))]).await;
    let accounts = one.open[&chat].entries.iter().filter_map(|entry| match &entry.what {
      What::Begun(by) => Some(by.account.clone()),
      _ => None,
    });
    assert_eq!(accounts.collect::<Vec<_>>(), [&*other_account, &*account, &*account]);
    // It comes behind all that was to be saved before it.
    one.change(Change::Theme(Theme::Light)).await;
    let fresh = Screen::following(near).await;
    let settings = fresh.settings.unwrap();
    assert!(settings.general.last.is_none() && settings.projects[0].last.is_none());
  });
  assert_eq!(desk.prompts().len(), 3);
}

#[test]
fn later_message_that_the_computer_has_slept_through_is_not_sent() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.done(plan(chat, &account, "Once", "2026-12-09T18:30", None)).await;
    one.done(plan(chat, &account, "Look", MORNING, Some(Every::Day))).await;
    clock.sleeps_until("2026-12-10T10:00");
    until_rows(&mut one, chat, &[("Once", NOT_SENT), ("Look", NOT_SENT)]).await;
    until_planned(&mut one, chat, &[("Look", millis("2026-12-11T09:00"))]).await;
    let was_for: Vec<_> = one.open[&chat]
      .waiting
      .iter()
      .flatten()
      .map(|row| row.was_for)
      .collect();
    assert_eq!(was_for, [Some(millis("2026-12-09T18:30")), Some(millis(MORNING))]);
    one
      .until(|one| one.shown(chat).chat.missed == Some(millis(MORNING)))
      .await;
    assert_eq!(one.now(chat), Some(Now::Idle));
    until(|| !near.work.works()).await;
    assert!(desk.prompts().is_empty());

    let once = number(&one, chat, "Once");
    one.done(Ask::SendNow { chat, waiting: once }).await;
    desk.ends(1);
    one.until_ended(chat, 1).await;
    let look = number(&one, chat, "Look");
    assert!(take_out(&one, chat, look).await.is_some());
    one.until(|one| one.shown(chat).chat.missed.is_none()).await;
    until_planned(&mut one, chat, &[("Look", millis("2026-12-11T09:00"))]).await;
  });
  assert_eq!(desk.prompts(), ["Once"]);
}

#[test]
fn later_message_follows_the_clock_into_another_zone_and_when_it_is_set() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.done(plan(chat, &account, "Look", MORNING, Some(Every::Day))).await;
    until_planned(&mut one, chat, &[("Look", millis(MORNING))]).await;
    clock.is_in("America/New_York");
    let there = |said: &str| millis_in(said, "America/New_York");
    until_planned(&mut one, chat, &[("Look", there(MORNING))]).await;
    clock.is_set_to(MORNING);
    desk.ends(1);
    one.until_ended(chat, 1).await;
    until_planned(&mut one, chat, &[("Look", there("2026-12-11T09:00"))]).await;

    // Somebody sets the clock right that was years ahead for a moment.
    clock.is_set_to("2031-05-05T12:00");
    until_rows(&mut one, chat, &[("Look", NOT_SENT)]).await;
    clock.is_set_to("2026-12-11T08:00");
    until_planned(&mut one, chat, &[("Look", there("2026-12-11T09:00"))]).await;
    clock.passes(60);
    desk.ends(1);
    one.until_ended(chat, 2).await;
  });
}

#[test]
fn later_message_whose_account_or_folder_is_gone_says_why() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      project,
    } = set(near).await;
    one
      .done(plan(chat, &other_account, "Gone", MORNING, Some(Every::Day)))
      .await;
    one.done(plan(chat, &account, "There", MORNING, None)).await;
    one.change(Change::RemoveAccount(other_account.clone())).await;
    clock.sleeps_until("2026-12-10T09:01");
    desk.ends(1);
    one.until_ended(chat, 1).await;
    let gone = one.refused(super::screen::say(chat, &other_account, "To whom?")).await;
    until_rows(&mut one, chat, &[("Gone", Goes::NotSent(Some(gone.clone())))]).await;
    one
      .until(|one| one.shown(chat).chat.missed == Some(millis(MORNING)))
      .await;
    assert_eq!(desk.prompts(), ["There"]);

    clock.sleeps_until("2026-12-11T09:01");
    let next_day = Some(millis("2026-12-11T09:00"));
    one
      .until(|one| {
        let rows = one.open[&chat].waiting.iter().flatten();
        let is_of_the_next = |row: &Waiting| row.was_for == next_day && matches!(row.goes, Goes::NotSent(Some(_)));
        rows.map(is_of_the_next).eq([true])
      })
      .await;

    let alone = one.begin(&project, None).await;
    one.open(alone).await;
    for words in ["One", "Two"] {
      one.done(plan(alone, &account, words, "2026-12-12T08:00", None)).await;
    }
    std::fs::remove_dir_all(&project).unwrap();
    clock.sleeps_until("2026-12-12T08:01");
    one
      .until(|one| {
        let rows = one.open[&alone].waiting.iter().flatten();
        let has_a_reason =
          |goes: &Goes| matches!(goes, Goes::NotSent(Some(why)) if why.told.sentence.contains("no longer there"));
        rows.map(|row| has_a_reason(&row.goes)).eq([true, true])
      })
      .await;
    until(|| !near.work.works()).await;
  });
}

#[test]
fn later_message_of_a_signed_out_account_waits_for_the_person() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.done(plan(chat, &account, "Look", MORNING, None)).await;
    desk.is.send_replace(Is::SignedOut);
    clock.sleeps_until(MORNING);
    let is_signed_out = |goes: &Goes| {
      matches!(
        goes,
        Goes::NotSent(Some(Refusal {
          kind: FailureKind::SignedOut,
          ..
        }))
      )
    };
    one
      .until(|one| {
        let rows = one.open[&chat].waiting.iter().flatten();
        rows.map(|row| is_signed_out(&row.goes)).eq([true])
      })
      .await;
    desk.is.send_replace(Is::Good);
    let waiting = number(&one, chat, "Look");
    one.done(Ask::SendNow { chat, waiting }).await;
    desk.ends(1);
    one.until_ended(chat, 1).await;
  });
}

#[test]
fn later_messages_of_a_removed_project_rest_until_it_is_back() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    one.done(plan(chat, &account, "Look", MORNING, Some(Every::Day))).await;
    assert!(near.work.stays_for().is_some());
    one.change(Change::RemoveProject(project.clone())).await;
    assert_eq!(near.work.stays_for(), None, "nobody would see it");
    is_a_sentence(&one.refused(plan(chat, &account, "Look", MORNING, None)).await);
    clock.sleeps_until("2026-12-10T09:00");
    clock.sleeps_until("2026-12-10T12:00");
    until_planned(&mut one, chat, &[("Look", millis(MORNING))]).await;
    one.change(Change::AddProject(project)).await;
    until_rows(&mut one, chat, &[("Look", NOT_SENT)]).await;
    until_planned(&mut one, chat, &[("Look", millis("2026-12-11T09:00"))]).await;
    assert!(near.work.stays_for().is_some());
  });
  assert!(desk.prompts().is_empty());
}

#[test]
fn later_twenty_messages_that_are_due_at_once_all_go() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    for minute in 0..20 {
      let first = format!("2026-12-10T09:{:02}", minute % 5);
      one.done(plan(chat, &account, &minute.to_string(), &first, None)).await;
    }
    is_a_sentence(&one.refused(plan(chat, &account, "One more", MORNING, None)).await);
    let mut others = Vec::new();
    for _ in 0..19 {
      let other = one.begin(&project, None).await;
      one.done(plan(other, &account, "Look", MORNING, None)).await;
      others.push(other);
    }
    clock.sleeps_until("2026-12-10T09:09");
    desk.ends(39);
    one.until_ended(chat, 20).await;
    let mut in_time_order: Vec<_> = (0..20).collect();
    in_time_order.sort_by_key(|minute| (minute % 5, *minute));
    let in_time_order: Vec<_> = in_time_order.iter().map(ToString::to_string).collect();
    assert_eq!(said(&one, chat), in_time_order);
    until(|| desk.prompts().len() == 39).await;
    let done = |one: &Screen| others.iter().all(|other| one.now(*other) == Some(Now::Idle));
    one.until(done).await;
    until(|| !near.work.works()).await;
    assert_eq!(near.work.stays_for(), None);
  });
}

#[test]
fn later_message_is_changed_by_one_window_at_a_time() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one
      .done(plan(chat, &account, "Look", MORNING, Some(Every::Weekday)))
      .await;
    let look = ("Look", millis(MORNING));
    until_planned(&mut one, chat, &[look]).await;
    until_planned(&mut other, chat, &[look]).await;
    let planned = one.open[&chat].planned[0].number;
    let hold = || Ask::HoldPlanned { chat, planned };
    let (first, second) = tokio::join!(one.ask(hold()), other.ask(hold()));
    let held = [first, second].map(|reply| match reply {
      Ok(Reply::TookOut(held)) => held,
      reply => panic!("{reply:?}"),
    });
    let (holder, held) = match held {
      [Some(held), None] => (&one, held),
      [None, Some(held)] => (&other, held),
      held => panic!("{held:?}"),
    };
    assert_eq!((&*held.message.text, &held.with.account), ("Look", &account));
    let times = held.times.unwrap();
    assert_eq!(
      (times.next, times.every, &*times.clock),
      (look.1, Some(Every::Weekday), "09:00")
    );
    assert_eq!(take_out(holder, chat, planned).await, None);
    drop(other);
    // If it was the other one that held it, it is back because that one is gone.
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    let _ = one.ask(Ask::LetGoPlanned { chat, planned }).await;
    until_planned(&mut one, chat, &[look]).await;

    for _ in 0..2 {
      assert!(matches!(one.ask(hold()).await, Ok(Reply::TookOut(Some(_)))));
    }
    until_planned(&mut other, chat, &[]).await;
    let change = |words: &str, when: Option<When>| Ask::ChangePlanned {
      chat,
      planned,
      message: message(words),
      with: with(&other_account),
      when,
    };
    is_a_sentence(&other.refused(change("Mine", None)).await);
    is_a_sentence(&one.refused(change(" ", None)).await);
    is_a_sentence(
      &one
        .refused(change("Look well", Some(at("2026-12-09T14:00", None))))
        .await,
    );
    one.done(change("Look well", None)).await;
    until_planned(&mut other, chat, &[("Look well", look.1)]).await;
    assert_eq!(other.open[&chat].planned[0].by.account, other_account);
    other
      .done(change("Look late", Some(at("2026-12-10T18:30", None))))
      .await;
    until_planned(&mut one, chat, &[("Look late", millis("2026-12-10T18:30"))]).await;

    // A window that goes while it holds one gives it back, and what was due meanwhile is then only a little late.
    assert!(matches!(other.ask(hold()).await, Ok(Reply::TookOut(Some(_)))));
    until_planned(&mut one, chat, &[]).await;
    clock.sleeps_until("2026-12-10T18:31");
    assert!(desk.prompts().is_empty());
    drop(other);
    desk.ends(1);
    one.until_ended(chat, 1).await;
    assert_eq!(said(&one, chat), ["Look late"]);
    is_a_sentence(&one.refused(change("Too late", None)).await);
  });
}

#[test]
fn later_message_is_taken_out_for_good_and_sent_before_its_time() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    for words in ["One", "Two"] {
      one.done(plan(chat, &account, words, MORNING, Some(Every::Day))).await;
    }
    until_planned(&mut one, chat, &[("One", millis(MORNING)), ("Two", millis(MORNING))]).await;
    let [first, second] = [0, 1].map(|at| one.open[&chat].planned[at].number);
    let taken = take_out(&one, chat, first).await;
    assert!(matches!(taken, Some(TakenOut { times: Some(_), .. })), "{taken:?}");
    assert_eq!(take_out(&one, chat, first).await, None);
    until_planned(&mut one, chat, &[("Two", millis(MORNING))]).await;
    // Two presses at once are two, for a series can go as often as one likes.
    let twice = [(); 2].map(|()| asks(&one, Ask::SendNow { chat, waiting: second }));
    for sent in twice {
      assert_eq!(sent.reply().await, Ok(Reply::Done));
    }
    desk.ends(2);
    one.until_ended(chat, 2).await;
    one.done(Ask::StopAll).await;
    one.done(Ask::KeepWorking).await;
    clock.sleeps_until(MORNING);
    desk.ends(1);
    one.until_ended(chat, 3).await;
    assert_eq!(said(&one, chat), ["Two", "Two", "Two"]);
    let is_no_time = |first: &str, every| {
      let refused = one.refused(plan(chat, &account, "Look", first, every));
      async move { is_a_sentence(&refused.await) }
    };
    is_no_time("2027-02-29T09:00", None).await;
    is_no_time("2026-12-09T09:00", None).await;
    is_no_time("2026-12-20T09:00", Some(Every::Minutes(4))).await;
    is_a_sentence(
      &one
        .refused(plan(chat, "nobody", "Look", "2026-12-20T09:00", None))
        .await,
    );
    is_a_sentence(&one.refused(plan(999, &account, "Look", "2026-12-20T09:00", None)).await);
  });
}

#[test]
fn later_message_goes_with_the_next_runner() {
  let (folder, desk, clock) = (tempfile::tempdir().unwrap(), Desk::new(), Played::anywhere());
  let (mut chat, mut archived) = (0, 0);
  near_at(folder.path(), Arc::new(Seats(desk.clone())), &clock, async |near, _| {
    let set = set(near).await;
    chat = set.chat;
    archived = set.one.begin(&set.project, None).await;
    for chat in [chat, archived] {
      set.one.done(plan(chat, &set.account, "Look", MORNING, None)).await;
    }
    let away = Ask::PutAway {
      chat: archived,
      away: true,
    };
    set.one.done(away).await;
  });
  clock.sleeps_until("2026-12-10T09:06");
  desk.ends(2);
  near_at(folder.path(), Arc::new(Seats(desk.clone())), &clock, async |near, _| {
    until(|| desk.prompts().len() == 2).await;
    until(|| !near.work.works()).await;
    assert_eq!(near.work.stays_for(), None);
    let mut one = Screen::following(near).await;
    for chat in [chat, archived] {
      one.open(chat).await;
      one.until_ended(chat, 1).await;
      assert_eq!(one.open[&chat].ends(), [Ended::Done]);
      assert!(!one.shown(chat).chat.put_away, "it is seen again");
    }
  });
  assert_eq!(desk.prompts(), ["Look", "Look"]);
}

#[test]
fn later_message_that_was_missed_brings_its_archived_chat_back() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near, clock| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.done(plan(chat, &account, "Once", MORNING, None)).await;
    one
      .done(plan(chat, &account, "Look", "2026-12-11T09:00", Some(Every::Day)))
      .await;
    one.until(|one| one.now(chat).is_some()).await;
    for day in ["2026-12-10", "2026-12-11", "2026-12-12"] {
      one.done(Ask::PutAway { chat, away: true }).await;
      one.until(|one| one.shown(chat).chat.put_away).await;
      clock.sleeps_until(&format!("{day}T10:00"));
      let was_for = Some(millis(&format!("{day}T09:00")));
      one.until(|one| one.shown(chat).chat.missed == was_for).await;
      assert!(!one.shown(chat).chat.put_away, "{day}");
    }
  });
  assert!(desk.prompts().is_empty());
}

#[test]
fn later_message_goes_in_the_mode_that_the_chat_has_then() {
  let plans = || {
    let arguments = json!({"action": "plan", "message": "Write it.", "at": "09:00"});
    Say::call("schedule", arguments)
  };
  let writes = || Say::call("write_file", json!({"path": "a.txt", "content": "a"}));
  near(Arc::new(OfSettings), async |near, clock| {
    let script = [plans(), Say::text("Planned."), writes(), Say::text("Written.")];
    let (mut one, model, account, project) = near.set_up(script).await;
    // In Autopilot nobody was asked about it, and later it may do no more than the person allows then.
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.say(chat, &account, "Plan it.").await;
    one.until_ended(chat, 1).await;
    until_planned(&mut one, chat, &[("Write it.", millis(MORNING))]).await;
    assert_eq!(one.open[&chat].planned[0].planned_by.as_deref(), Some("Scripted"));
    one.done(Ask::Mode { chat, mode: Mode::Read }).await;
    clock.sleeps_until(MORNING);
    let question = one.until_asked(chat).await;
    let asked = one.open[&chat].entries.iter().find(|entry| entry.number == question);
    let What::Asked {
      question: Question::Approval(approval),
      ..
    } = &asked.unwrap().what
    else {
      panic!("{asked:?}")
    };
    assert!(matches!(&approval.needs[..], [Need::Change { .. }]));
    one.allow(chat, question).await;
    one.until_ended(chat, 2).await;
    let planned_by = one.open[&chat]
      .entries
      .iter()
      .rfind(|entry| matches!(entry.what, What::Said(_)));
    let planned_by = planned_by.unwrap().planned_by.as_ref();
    assert_eq!(planned_by.map(|by| &*by.agent), Some("Scripted"));
    let told = model.asked()[2].body.to_string();
    assert!(told.contains("The user has not written it"), "{told}");
    let calls = one.open[&chat]
      .entries
      .iter()
      .filter(|entry| matches!(entry.what, What::Step(Step::ToolCall(_))));
    assert_eq!(calls.count(), 2);
  });
}

fn plans_every_five_minutes(first: &str, times: u32) -> Say {
  let when = json!({"action": "plan", "message": "Look.", "at": first, "every": "5 minutes", "times": times});
  Say::call("schedule", when)
}

fn nth_time(nth: usize) -> String {
  let minutes = 9 * 60 + 5 * nth;
  format!("2026-12-10T{:02}:{:02}", minutes / 60, minutes % 60)
}

#[test]
fn later_message_planned_in_autopilot_goes_to_its_end_however_long_nobody_says_anything() {
  goes_to_its_end(Mode::Autopilot);
}

#[test]
fn later_message_with_a_yes_goes_to_its_end_however_long_nobody_says_anything() {
  goes_to_its_end(Mode::Write);
}

fn goes_to_its_end(mode: Mode) {
  const TIMES: usize = 42;
  near(Arc::new(OfSettings), async |near, clock| {
    let script = [plans_every_five_minutes("09:00", TIMES as u32)];
    let script = script.into_iter().chain((0..=TIMES).map(|_| Say::text("I see.")));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(mode)).await;
    one.open(chat).await;
    one.say(chat, &account, "Look every five minutes.").await;
    if mode == Mode::Write {
      let question = one.until_asked(chat).await;
      one.allow(chat, question).await;
    }
    one.until_ended(chat, 1).await;
    for nth in 0..TIMES {
      clock.sleeps_until(&nth_time(nth));
      one.until_ended(chat, nth + 2).await;
    }
    until_planned(&mut one, chat, &[]).await;
    until_rows(&mut one, chat, &[]).await;
  });
}

#[test]
fn later_message_planned_in_autopilot_in_a_turn_that_began_by_itself_goes_twenty_times() {
  goes_when_planned_in_a_turn_that_began_by_itself(Mode::Autopilot, 20);
}

#[test]
fn later_message_with_a_yes_in_a_turn_that_began_by_itself_goes_to_its_end() {
  goes_when_planned_in_a_turn_that_began_by_itself(Mode::Write, 25);
}

fn goes_when_planned_in_a_turn_that_began_by_itself(mode: Mode, goes: usize) {
  const TIMES: usize = 25;
  near(Arc::new(OfSettings), async |near, clock| {
    let first = json!({"action": "plan", "message": "Plan the rest.", "at": "2026-12-09T18:00"});
    let script = [
      Say::call("schedule", first),
      Say::text("Planned."),
      plans_every_five_minutes("2026-12-10T09:00", TIMES as u32),
    ];
    let script = script.into_iter().chain((0..=TIMES).map(|_| Say::text("I see.")));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.say(chat, &account, "Plan it.").await;
    one.until_ended(chat, 1).await;
    one.done(Ask::Mode { chat, mode }).await;
    clock.sleeps_until("2026-12-09T18:00");
    if mode == Mode::Write {
      let question = one.until_asked(chat).await;
      one.allow(chat, question).await;
    }
    one.until_ended(chat, 2).await;
    for nth in 0..goes {
      clock.sleeps_until(&nth_time(nth));
      one.until_ended(chat, nth + 3).await;
    }
    if goes < TIMES {
      clock.sleeps_until(&nth_time(goes));
      let is_stopped = |one: &Screen| {
        let mut rows = one.open[&chat].waiting.iter().flatten();
        rows.any(|row| matches!(&row.goes, Goes::NotSent(Some(why)) if why.told.key == "chat.alone"))
      };
      one.until(is_stopped).await;
    }
  });
}
