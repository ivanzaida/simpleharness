use std::future::pending;
use std::pin::pin;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use simpleharness_core::conversation::{Sent, TakenBack, ToPlan};
use simpleharness_core::times::{Last, Rule, Wrong, clock};
use simpleharness_link::chat::Goes;
use simpleharness_link::commands::{Command, Whose};
use simpleharness_link::goal::{By, Checked, OfGoal};
use simpleharness_link::later::{Every, First, OneOf, Planned, PlannedBy, When};
use simpleharness_link::messages::{Refusal, Until};
use simpleharness_link::scripts::ScriptNews;
use simpleharness_link::turn::FailureKind as Kind;
use simpleharness_link::woken::Held;
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back, pictures};
use super::meanwhile::{Played, read};
use super::picked::codex;
use super::waiting::{Shown, after, begins_next, begun_by, waits};
use super::woken::{of_task, tells, until_untold, wakes};
use super::*;

const NOT_SENT: Goes = Goes::NotSent(None);

pub(super) fn at(said: &str) -> ZonedDateTime {
  let zone = TimeZone::get("Europe/Berlin").unwrap();
  clock(said).unwrap().to_zoned_datetime(zone).unwrap()
}

pub(super) fn morning(minute: u8) -> ZonedDateTime {
  at(&format!("2026-12-10T09:{minute:02}"))
}

pub(super) fn when(first: &str, every: Option<Every>) -> When {
  let first = First::At(first.into());
  When { first, every }
}

pub(super) fn now() -> ZonedDateTime {
  at("2026-12-09T14:20")
}

async fn plans(chat: &Chat, message: Message, agent: &str, when: &When) -> Planned {
  let to_plan = ToPlan {
    message,
    by: begun_by(agent),
    rule: Rule::of(when, &now()).unwrap(),
    agent: None,
  };
  in_time(chat.plan(to_plan, &now())).await.unwrap()
}

pub(super) async fn once(chat: &Chat, words: &str, first: &str) -> u64 {
  plans(chat, message(words), "Codex", &when(first, None)).await.number
}

/// As one from a runner that did not keep yet whether the person has allowed it.
pub(super) async fn plans_unallowed(chat: &Chat, words: &str, when: &When) -> u64 {
  let to_plan = ToPlan {
    message: message(words),
    by: begun_by("Codex"),
    rule: Rule::of(when, &now()).unwrap(),
    agent: Some("Codex".into()),
  };
  in_time(chat.plan(to_plan, &now())).await.unwrap().number
}

async fn daily(chat: &Chat, words: &str) -> u64 {
  let daily = when("2026-12-10T09:00", Some(Every::Day));
  plans(chat, message(words), "Codex", &daily).await.number
}

pub(super) async fn looks(chat: &Chat, now: &ZonedDateTime) -> bool {
  in_time(chat.look_at_the_clock(now, Some(Timestamp::MIN)))
    .await
    .unwrap()
}

fn planned(shown: &Shown) -> Vec<(&str, u64)> {
  let planned = shown.planned.iter();
  planned.map(|planned| (&*planned.words, planned.times.next)).collect()
}

fn millis(said: &str) -> u64 {
  at(said).timestamp().as_millisecond() as u64
}

fn until(go: &CancellationToken) -> Part {
  let go = go.clone();
  part(async move |_: Steps| {
    go.cancelled().await;
    Ok(())
  })
}

fn signed_out() -> Refusal {
  Refusal {
    kind: Kind::SignedOut,
    told: Told::said("Codex is signed out."),
  }
}

/// Before them stands what was said until then, for these agents have no conversation of their own.
fn last_words(agent: &Script) -> Vec<String> {
  let prompts = agent.prompts().into_iter();
  prompts
    .map(|prompt| prompt.rsplit("\n\n").next().unwrap().to_owned())
    .collect()
}

fn rows(runner: &Runner, table: &str) -> i64 {
  let count = format!("SELECT count(*) FROM {table}");
  runner.look().query_row(&count, [], |row| row.get(0)).unwrap()
}

#[tokio::test]
async fn later_message_is_planned_and_there_for_the_next_runner() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let picture = Message {
    images: vec![image(b"red")],
    ..message("Look at the log.\nMend it.")
  };
  let weekdays = when("2026-12-10T09:00", Some(Every::Weekday));
  let series = plans(&chat, picture.clone(), "Codex", &weekdays).await;
  once(&chat, "Review it.", "2026-12-09T18:30").await;
  let both = [
    ("Review it.", millis("2026-12-09T18:30")),
    ("Look at the log.\nMend it.", millis("2026-12-10T09:00")),
  ];
  shown.until(|shown| planned(shown) == both).await;
  assert_eq!(shown.words(), Vec::<String>::new());
  assert_eq!(shown.planned[1], series);
  assert_eq!(shown.planned[1].pictures.len(), 1);
  assert_eq!(shown.planned[1].times.every, Some(Every::Weekday));
  let listed = runner.chats.listed(chat.id()).await.unwrap();
  assert_eq!((listed.next_planned, listed.missed), (Some(both[0].1), None));
  assert_eq!(listed.title, "Look at the log.");
  assert!(chat.newest() == 0 && !chat.works());

  let (id, before) = (chat.id(), shown.planned.clone());
  drop((chat, shown));
  let runner = runner.restart().await;
  let listed = runner.chats.listed(id).await.unwrap();
  assert_eq!(listed.next_planned, Some(both[0].1), "before anybody has opened it");
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  shown.until(|shown| shown.planned == before).await;
  let next = once(&chat, "And this.", "2026-12-09T20:00").await;
  assert!(before.iter().all(|planned| planned.number != next));
  let (message, by, times) = in_time(chat.take_planned_out(series.number)).await.unwrap().unwrap();
  assert_eq!((message, by, times), (picture, begun_by("Codex"), series.times));
  assert_eq!(in_time(chat.take_planned_out(series.number)).await.unwrap(), None);
  shown
    .until(|shown| planned(shown) == [both[0], ("And this.", millis("2026-12-09T20:00"))])
    .await;
  runner.is_quiet().await;
  assert_eq!(pictures(&runner), Vec::<Vec<u8>>::new());
}

#[tokio::test]
async fn later_message_begins_a_turn_at_its_time() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("I see."), answers("Again.")]);
  let number = once(&chat, "Review it.", "2026-12-10T08:00").await;
  daily(&chat, "Look at the log.").await;
  runner.chats.put_away(chat.id(), true).await.unwrap();
  assert!(!looks(&chat, &at("2026-12-10T07:59")).await);
  assert!(looks(&chat, &at("2026-12-10T08:00")).await);
  assert!(chat.works());
  assert!(!looks(&chat, &at("2026-12-10T08:01")).await);
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, number);
  shown.until_ended(1).await;
  assert!(!looks(&chat, &at("2026-12-10T08:01")).await);
  assert_eq!(shown.planned.len(), 1);
  assert!(
    !runner.chats.listed(chat.id()).await.unwrap().put_away,
    "it is seen again"
  );
  assert_eq!(last_words(&agent), ["Review it."]);

  assert!(looks(&chat, &morning(3)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  shown
    .until(|shown| planned(shown) == [("Look at the log.", millis("2026-12-11T09:00"))])
    .await;
  let mut said = shown.entries.iter().filter(|entry| matches!(entry.what, What::Said(_)));
  assert!(
    said
      .clone()
      .all(|entry| entry.planned_by.is_none() && entry.was_planned)
  );
  assert_eq!(said.clone().count(), 2);
  assert_eq!(last_words(&agent)[1], "Look at the log.");
  let goes_last = said.next_back().unwrap().at;
  runner.is_quiet().await;
  assert_eq!(runner.chats.listed(chat.id()).await.unwrap().written, goes_last);
}

#[tokio::test]
async fn later_message_waits_like_any_other_while_an_agent_works() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([until(&go), answers("Two."), answers("Three.")]);
  chat.say(message("One"), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Two", "Codex").await;
  let every = when("2026-12-10T09:00", Some(Every::Minutes(5)));
  plans(&chat, message("Look."), "Codex", &every).await;
  for minute in [0, 5, 10] {
    assert!(!looks(&chat, &morning(minute)).await);
    let next = millis("2026-12-10T09:05") + u64::from(minute) * 60_000;
    shown.until(|shown| planned(shown) == [("Look.", next)]).await;
    // One waits already, and that goes for all of them.
    shown
      .until_waiting(&[("Two", after("Codex")), ("Look.", after("Codex"))])
      .await;
  }
  let was_for = shown.waiting.as_ref().unwrap()[1].was_for;
  assert_eq!(was_for, Some(millis("2026-12-10T09:00")));
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  assert_eq!(last_words(&agent), ["One", "Two", "Look."]);
}

#[tokio::test]
async fn later_message_that_was_missed_is_not_sent_and_its_series_goes_on() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("Now.")]);
  let once = once(&chat, "Review it.", "2026-12-10T08:00").await;
  daily(&chat, "Look.").await;
  assert!(!looks(&chat, &morning(11)).await);
  shown
    .until_waiting(&[("Review it.", NOT_SENT), ("Look.", NOT_SENT)])
    .await;
  assert_eq!(planned(&shown), [("Look.", millis("2026-12-11T09:00"))]);
  assert!(!chat.works() || !chat.is_answering());
  runner.is_quiet().await;
  let missed = async || runner.chats.listed(chat.id()).await.unwrap().missed;
  assert_eq!(missed().await, Some(millis("2026-12-10T09:00")));

  assert!(!looks(&chat, &at("2026-12-12T12:00")).await);
  let was_for = |shown: &Shown| {
    let waiting = shown.waiting.iter().flatten();
    waiting.map(|waiting| waiting.was_for).collect::<Vec<_>>()
  };
  let both = [millis("2026-12-10T08:00"), millis("2026-12-12T09:00")].map(Some);
  shown.until(|shown| was_for(shown) == both).await;
  runner.is_quiet().await;
  assert_eq!(missed().await, Some(millis("2026-12-12T09:00")));

  assert!(chat.send_now(once).unwrap());
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(1).await;
  let missed_one = shown.number("Look.");
  assert!(chat.take_out(missed_one, pending()).await.unwrap().is_some());
  runner.is_quiet().await;
  assert_eq!(missed().await, None);
  assert_eq!(planned(&shown), [("Look.", millis("2026-12-13T09:00"))]);
  assert_eq!(last_words(&agent), ["Review it."]);
}

#[tokio::test]
async fn later_message_goes_neither_twice_nor_never_when_the_runner_is_killed() {
  let agent = Script::new([hangs(vec![]), hangs(vec![])]);
  for is_series in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    match is_series {
      true => daily(&chat, "Look.").await,
      false => once(&chat, "Look.", "2026-12-10T09:00").await,
    };
    let id = chat.id();
    assert!(looks(&chat, &morning(0)).await);
    in_time(chat.all_saved()).await;
    drop(chat);

    let runner = runner.crash().await;
    assert!(runner.chats.timetable().borrow().contains_key(&id));
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_waiting(&[]).await;
    assert_eq!(planned(&shown), [("Look.", millis("2026-12-10T09:00"))]);
    assert!(looks(&chat, &morning(5)).await);
    begins_next(&chat, by("Codex", &agent)).await;
    in_time(chat.all_saved()).await;
    drop((chat, shown));

    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_ended(1).await;
    shown.until_waiting(&[]).await;
    assert!(!looks(&chat, &morning(9)).await);
    let next = is_series.then(|| ("Look.", millis("2026-12-11T09:00")));
    assert_eq!(planned(&shown), Vec::from_iter(next));
    let said = shown.entries.iter().filter(|entry| matches!(entry.what, What::Said(_)));
    assert_eq!(said.count(), 1);
  }
}

#[tokio::test]
async fn later_message_still_goes_into_the_turn_before_one_sent_now_to_another_agent() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let first = Script::new([until(&CancellationToken::new())]);
  chat.say(message("Go."), by("Codex", &first)).await.unwrap();
  waits(&chat, "Not sent", "Codex").await;
  waits(&chat, "Pressed", "Claude Code").await;
  in_time(chat.stop()).await;
  let (work, mut plays) = Played::new();
  let second = Script::taking([work]);
  chat.say(message("Go on."), by("Codex", &second)).await.unwrap();
  daily(&chat, "Planned").await;
  assert!(!looks(&chat, &morning(0)).await);
  shown
    .until(|shown| shown.words() == ["Not sent", "Pressed", "Planned"])
    .await;
  chat.send_now(shown.number("Pressed")).unwrap();
  shown
    .until(|shown| shown.words() == ["Not sent", "Planned", "Pressed"])
    .await;
  plays.sends(read("a")).await;
  let taken = plays.takes().await;
  assert_eq!(taken.iter().map(|one| &*one.text).collect::<Vec<_>>(), ["Planned"]);
  shown.until(|shown| shown.words() == ["Not sent", "Pressed"]).await;
  drop(plays);
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn later_messages_are_passed_over_for_the_first_that_waits() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  once(&chat, "Missed", "2026-12-10T08:00").await;
  daily(&chat, "Planned").await;
  assert!(!looks(&chat, &at("2026-12-10T08:30")).await);
  shown.until_waiting(&[("Missed", NOT_SENT)]).await;
  assert_eq!(chat.send_first().unwrap(), None);
  let first = Script::new([until(&CancellationToken::new())]);
  chat.say(message("Go."), by("Codex", &first)).await.unwrap();
  assert!(!looks(&chat, &morning(0)).await);
  waits(&chat, "Ordinary", "Codex").await;
  shown
    .until_waiting(&[
      ("Missed", NOT_SENT),
      ("Planned", after("Codex")),
      ("Ordinary", after("Codex")),
    ])
    .await;
  in_time(chat.stop()).await;

  let (work, mut plays) = Played::new();
  let second = Script::taking([work]);
  chat.say(message("Go on."), by("Codex", &second)).await.unwrap();
  let rows = ["Missed", "Planned", "Ordinary"].map(|words| (words, NOT_SENT));
  shown.until_waiting(&rows).await;
  let passed_over = |shown: &Shown| -> Vec<_> {
    let rows = shown.waiting.iter().flatten();
    rows.map(|row| row.was_planned).collect()
  };
  assert_eq!(passed_over(&shown), [true, true, false]);
  assert_eq!(chat.send_first().unwrap(), Some(false));
  shown
    .until_waiting(&[("Ordinary", Goes::Unread), rows[0].clone(), rows[1].clone()])
    .await;
  plays.sends(read("a")).await;
  plays.takes().await;
  shown.until_waiting(&rows[..2]).await;
  assert!(!chat.has_first_to_send() && chat.send_first().unwrap().is_none());
  assert_eq!(shown.words(), ["Missed", "Planned"]);
  let by_hand = daily(&chat, "By hand").await;
  let by_hand_too = daily(&chat, "By hand too").await;
  for number in [by_hand, by_hand_too] {
    chat.send_now(number).unwrap();
  }
  shown
    .until(|shown| shown.words() == ["By hand", "By hand too", "Missed", "Planned"])
    .await;
  drop(plays);
  in_time(chat.stop()).await;
  shown
    .until(|shown| {
      let rows = shown.waiting.iter().flatten();
      rows.filter(|row| row.goes == NOT_SENT).count() == 4
    })
    .await;
  let by_hand = shown
    .waiting
    .iter()
    .flatten()
    .find(|row| row.words == "By hand")
    .unwrap();
  assert!(by_hand.was_planned && by_hand.was_for.is_none());
  assert!(!chat.has_first_to_send());
}

#[tokio::test]
async fn later_message_that_waited_when_the_runner_was_killed_comes_with_the_next() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("One"), by("Codex", &agent)).await.unwrap();
  let number = once(&chat, "Look.", "2026-12-10T09:00").await;
  assert!(!looks(&chat, &morning(0)).await);
  in_time(chat.all_saved()).await;
  let id = chat.id();
  drop(chat);
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  shown.until(|shown| planned(shown).len() == 1).await;
  assert!(!looks(&chat, &morning(30)).await);
  shown.until_waiting(&[("Look.", NOT_SENT)]).await;
  assert_eq!((shown.number("Look."), shown.planned.len()), (number, 0));
}

#[tokio::test]
async fn later_message_that_an_agent_was_given_when_the_runner_was_killed_is_said_once() {
  for has_it in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let (first, mut plays) = Played::new();
    let agent = Script::taking([first]);
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    let to_plan = ToPlan {
      message: message("Look."),
      by: begun_by("Codex"),
      rule: Rule::of(&when("2026-12-10T09:00", Some(Every::Day)), &now()).unwrap(),
      agent: Some("Codex".into()),
    };
    chat.plan(to_plan, &now()).await.unwrap();
    assert!(!looks(&chat, &morning(0)).await);
    plays.sends(read("a")).await;
    let given = plays.looks().await;
    let told = &given[0].text;
    assert!(
      told.starts_with("[`Codex` has planned") && told.ends_with("\n\nLook."),
      "{told}"
    );
    if has_it {
      plays.has(&given[0]).await;
      runner.has_saved("said_meanwhile").await;
    } else {
      runner.has_saved("tool_result").await;
    }
    let id = chat.id();
    drop(chat);
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_waiting(&[]).await;
    assert!(!looks(&chat, &morning(5)).await);
    let said = shown
      .entries
      .iter()
      .filter(|entry| entry.what == What::SaidMeanwhile("Look.".into()));
    let by: Vec<_> = said.map(|entry| entry.planned_by.clone()).collect();
    assert_eq!(by, [planned_by_codex(None)], "{has_it}");
    assert_eq!(planned(&shown), [("Look.", millis("2026-12-11T09:00"))]);
  }
}

#[tokio::test]
async fn later_message_that_somebody_has_stopped_is_not_missed() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  once(&chat, "Look.", "2026-12-10T09:00").await;
  assert!(looks(&chat, &morning(0)).await);
  in_time(chat.stop()).await;
  shown.until_waiting(&[("Look.", NOT_SENT)]).await;
  runner.is_quiet().await;
  assert_eq!(runner.chats.listed(chat.id()).await.unwrap().missed, None);
  assert_eq!((rows(&runner, "chat_later"), rows(&runner, "chat_waiting")), (0, 1));
  assert!(!looks(&chat, &morning(1)).await, "it does not come back by itself");
}

#[tokio::test]
async fn later_message_that_cannot_go_holds_no_other_one_up() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("Two."), answers("Three.")]);
  for words in ["One", "Two", "Three"] {
    once(&chat, words, "2026-12-10T09:00").await;
  }
  assert!(looks(&chat, &morning(1)).await);
  chat.cannot_begin(signed_out());
  shown
    .until_waiting(&[
      ("One", Goes::NotSent(Some(signed_out()))),
      ("Two", Goes::Now),
      ("Three", after("Codex")),
    ])
    .await;
  begins_next(&chat, by("Codex", &agent)).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  assert_eq!(last_words(&agent), ["Two", "Three"]);
  runner.is_quiet().await;
  let missed = runner.chats.listed(chat.id()).await.unwrap().missed;
  assert_eq!(missed, Some(millis("2026-12-10T09:00")));
}

#[tokio::test]
async fn later_message_does_not_go_while_a_window_changes_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("I see.")]);
  let number = once(&chat, "Look.", "2026-12-10T09:00").await;
  let (held, _, times) = chat.hold_planned(number, 1).await.unwrap().unwrap();
  assert_eq!((held.text.as_str(), times.next), ("Look.", millis("2026-12-10T09:00")));
  shown.until(|shown| shown.planned.is_empty()).await;
  let upcoming = runner.chats.timetable().borrow()[&chat.id()].clone();
  assert_eq!(upcoming.wakes, None);
  assert_eq!(chat.hold_planned(number, 2).await.unwrap(), None);
  assert_eq!(chat.take_planned_out(number).await.unwrap(), None);
  assert!(!chat.send_now(number).unwrap());
  let changes = async |holder, words: &str, when: Option<&When>, now: &ZonedDateTime| {
    let change = chat.change_planned(number, holder, message(words), begun_by("Codex"), when, now);
    in_time(change).await
  };
  let refused = changes(2, "Mine.", None, &now()).await;
  assert!(matches!(refused, Err(ChatError::PlanHeld)));
  chat.let_go_planned(number, 2);
  assert!(!looks(&chat, &morning(2)).await, "it is still held");

  let over = when("2026-12-10T09:01", None);
  let refused = changes(1, "Look well.", Some(&over), &morning(2)).await;
  assert!(matches!(refused, Err(ChatError::Later(Wrong::Over(_)))));
  let refused = changes(1, "Look well.", None, &morning(11)).await;
  assert!(matches!(refused, Err(ChatError::Later(Wrong::Over(_)))));
  assert!(shown.planned.is_empty(), "the window has it still");

  changes(1, "Look well.", None, &morning(2)).await.unwrap();
  assert!(looks(&chat, &morning(2)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(1).await;
  assert_eq!(last_words(&agent), ["Look well."]);
  let refused = changes(1, "Look well.", None, &morning(3)).await;
  assert!(matches!(refused, Err(ChatError::NotPlanned)));
}

#[tokio::test]
async fn later_message_is_back_as_it_was_when_its_window_is_gone() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let number = daily(&chat, "Look.").await;
  shown.until(|shown| shown.planned.len() == 1).await;
  let before = shown.planned.clone();
  chat.hold_planned(number, 1).await.unwrap().unwrap();
  shown.until(|shown| shown.planned.is_empty()).await;
  chat.let_go_planned(number, 1);
  in_time(chat.is_let_go(number, 1)).await;
  shown.until(|shown| shown.planned == before).await;

  chat.hold_planned(number, 1).await.unwrap().unwrap();
  assert!(!looks(&chat, &morning(20)).await);
  chat.let_go_planned(number, 1);
  assert!(!looks(&chat, &morning(20)).await);
  shown.until_waiting(&[("Look.", NOT_SENT)]).await;
  assert_eq!(planned(&shown), [("Look.", millis("2026-12-11T09:00"))]);

  chat.hold_planned(number, 1).await.unwrap().unwrap();
  let id = chat.id();
  in_time(chat.all_saved()).await;
  drop((chat, shown));
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  shown.until(|shown| planned(shown).len() == 1).await;
  // The window that held it has come back, and still has the text.
  let (evening, now) = (when("2026-12-11T18:30", None), now());
  let change = chat.change_planned(
    number,
    7,
    message("Look well."),
    begun_by("Codex"),
    Some(&evening),
    &now,
  );
  in_time(change).await.unwrap();
  shown
    .until(|shown| planned(shown) == [("Look well.", millis("2026-12-11T18:30"))])
    .await;
  assert_eq!(shown.planned[0].number, number);
}

#[tokio::test]
async fn later_message_can_be_sent_before_its_time() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("One."), answers("Two."), answers("Three.")]);
  let once = once(&chat, "Once.", "2026-12-10T09:00").await;
  let series = daily(&chat, "Look.").await;
  assert!(chat.send_now(once).unwrap());
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, once);
  shown.until_ended(1).await;
  assert_eq!(planned(&shown), [("Look.", millis("2026-12-10T09:00"))]);
  assert!(!chat.send_now(once).unwrap(), "it has gone");
  assert!(chat.send_now(series).unwrap());
  assert_ne!(begins_next(&chat, by("Codex", &agent)).await, series);
  shown.until_ended(2).await;
  assert_eq!(planned(&shown), [("Look.", millis("2026-12-10T09:00"))]);
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  assert_eq!(last_words(&agent), ["Once.", "Look.", "Look."]);
}

pub(super) fn plans_by_itself(chat: &Arc<Chat>) -> Part {
  plans_for(chat, when("2026-12-10T09:00", None), false)
}

fn plans_for(chat: &Arc<Chat>, when: When, said_yes: bool) -> Part {
  let plans = chat.plans();
  part(async move |_: Steps| {
    let rule = Rule::of(&when, &now()).unwrap();
    let planned = plans.plan("Look at the log.".into(), rule, said_yes, &now()).await;
    planned.unwrap();
    Ok(())
  })
}

#[tokio::test]
async fn later_compact_of_the_person_is_known_as_planned_and_one_sent_at_once_is_not() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("Fixed."), answers("1. Fixed."), answers("1. Still fixed.")]);
  chat.say(message("Fix it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  let compact = Message {
    command: Some(Command::Compact),
    ..message("/compact the numbers")
  };
  let number = plans(&chat, compact, "Codex", &when("2026-12-10T09:00", None))
    .await
    .number;
  assert!(looks(&chat, &morning(0)).await);
  assert!(in_time(chat.follows()).await);
  assert!(in_time(chat.send_compact(number, by("Codex", &agent))).await.unwrap());
  let has_ended = |many: usize| {
    move |shown: &Shown| {
      let ended = shown
        .entries
        .iter()
        .filter(|entry| matches!(entry.what, What::Compacted(_)));
      ended.count() == many
    }
  };
  shown.until(has_ended(1)).await;
  in_time(chat.compact(String::new(), by("Codex", &agent))).await.unwrap();
  shown.until(has_ended(2)).await;
  let begun = shown.entries.iter().filter_map(|entry| match &entry.what {
    What::Compacts { keep, .. } => Some((&**keep, entry.was_planned)),
    _ => None,
  });
  assert_eq!(begun.collect::<Vec<_>>(), [("the numbers", true), ("", false)]);
}

#[tokio::test]
async fn later_message_of_an_agent_does_not_pass_for_one_of_the_person() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([
    plans_by_itself(&chat),
    answers("I see."),
    answers("You have planned it."),
  ]);
  chat.say(message("Look tomorrow."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  shown.until(|shown| shown.planned.len() == 1).await;
  assert_eq!(shown.planned[0].planned_by.as_deref(), Some("Codex"));
  assert_eq!(shown.planned[0].by, begun_by("Codex"));
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let said = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Said(_)));
  let said = said.unwrap();
  assert_eq!(said.planned_by, planned_by_codex(None));
  assert_eq!(said.what, What::Said("Look at the log.".into()));
  let note = "[`Codex` has planned this message";
  let prompt = agent.prompts()[1].clone();
  assert!(
    prompt.contains(note) && prompt.ends_with("\n\nLook at the log."),
    "{prompt}"
  );
  assert!(!prompt.contains("the user's new message"), "{prompt}");

  chat
    .say(message("Who has said that?"), by("Claude Code", &agent))
    .await
    .unwrap();
  shown.until_ended(3).await;
  let prompt = agent.prompts()[2].clone();
  assert!(prompt.contains(note), "{prompt}");
  assert!(prompt.contains("This is the user's new message to you:"), "{prompt}");
}

fn planned_by_codex(one_of: Option<(u32, u32)>) -> Option<PlannedBy> {
  Some(PlannedBy {
    agent: "Codex".into(),
    one_of: one_of.map(|(number, all)| OneOf { number, all }),
  })
}

fn plans_three_days(chat: &Arc<Chat>) -> Part {
  let plans = chat.plans();
  part(async move |_: Steps| {
    let now = now();
    let daily = Rule::of(&when("2026-12-10T09:00", Some(Every::Day)), &now).unwrap();
    let three = daily.ending(Last::After { times: 3 }, now.time_zone()).unwrap();
    plans.plan("Look at the log.".into(), three, false, &now).await.unwrap();
    Ok(())
  })
}

fn said_by(entries: &[Entry]) -> Vec<Option<PlannedBy>> {
  let said = entries.iter().filter(|entry| matches!(entry.what, What::Said(_)));
  said.map(|entry| entry.planned_by.clone()).collect()
}

#[tokio::test]
async fn later_message_of_an_agent_says_which_one_of_its_series_it_is() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new(
    [plans_three_days(&chat)]
      .into_iter()
      .chain((0..4).map(|_| answers("I see."))),
  );
  chat.say(message("Look at it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  shown.until(|shown| shown.planned.len() == 1).await;
  let series = shown.planned[0].number;
  let goes = async |chat: &Arc<Chat>| {
    begins_next(chat, by("Codex", &agent)).await;
    while chat.is_answering() {
      tokio::task::yield_now().await;
    }
  };
  assert!(!looks(&chat, &morning(20)).await);
  shown.until_waiting(&[("Look at the log.", NOT_SENT)]).await;
  let missed = shown.waiting.as_ref().unwrap()[0].number;
  drop(shown);
  assert!(chat.send_now(missed).unwrap());
  in_time(goes(&chat)).await;
  assert!(looks(&chat, &at("2026-12-11T09:00")).await);
  in_time(goes(&chat)).await;

  let id = chat.id();
  drop(chat);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert!(chat.send_now(series).unwrap());
  in_time(goes(&chat)).await;
  let listed = runner.chats.listed(id).await.unwrap();
  assert!(listed.next_planned.is_some() && listed.agent_has_planned);
  assert!(looks(&chat, &at("2026-12-12T09:00")).await);
  in_time(goes(&chat)).await;
  let of_three = |number| planned_by_codex(Some((number, 3)));
  let by = [None, of_three(1), of_three(2), planned_by_codex(None), of_three(3)];
  assert_eq!(said_by(&all(&chat).await), by);
  let listed = runner.chats.listed(id).await.unwrap();
  assert_eq!((listed.next_planned, listed.agent_has_planned), (None, false));
}

#[tokio::test]
async fn later_message_of_an_agent_brings_the_person_no_words_that_are_not_theirs() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_three_days(&chat), answers("I see."), answers("Mended.")]);
  let picture = Message {
    images: vec![image(b"red")],
    ..message("")
  };
  chat.say(picture, by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let title = async || runner.chats.listed(chat.id()).await.unwrap().title;
  assert_eq!(title().await, "", "it would be found by words that nobody has written");
  runner.is_quiet().await;
  let written = runner.chats.listed(chat.id()).await.unwrap().written;
  assert_eq!(written, shown.entries[0].at, "only the first is of the person");
  chat.say(message("Mend it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(3).await;
  assert_eq!(title().await, "Mend it.");

  let is_of_the_agent = |entry: &&Entry| entry.planned_by.is_some();
  let before = shown.entries.iter().find(is_of_the_agent).unwrap().number;
  let through = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Begun(_)));
  let whole = runner
    .chats
    .begin_from(chat.id(), Until::ThroughReply(through.unwrap().number));
  let whole = runner.chats.chat(whole.await.unwrap().chat.id).await.unwrap();
  assert_eq!(said_by(&all(&whole).await), said_by(&shown.entries));
  let forked = runner.chats.begin_from(chat.id(), Until::BeforeMessage(before));
  assert_eq!(forked.await.unwrap().left_out, Some(Message::default()));
  assert_eq!(go_back(&chat, before).await.unwrap(), Message::default());
}

#[tokio::test]
async fn later_message_that_the_person_has_changed_is_theirs() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_three_days(&chat), answers("I see.")]);
  chat.say(message("Look at it."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  shown.until(|shown| shown.planned.len() == 1).await;
  let number = shown.planned[0].number;
  let has_planned = async || runner.chats.listed(chat.id()).await.unwrap().agent_has_planned;
  assert!(has_planned().await);
  chat.hold_planned(number, 1).await.unwrap().unwrap();
  assert!(has_planned().await, "nothing is changed yet");
  let now = now();
  let change = chat.change_planned(number, 1, message("Look well."), begun_by("Codex"), None, &now);
  in_time(change).await.unwrap();
  assert!(!has_planned().await);
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  assert_eq!(said_by(&shown.entries), [None, None]);
  assert_eq!(last_words(&agent)[1], "Look well.");
}

#[tokio::test]
async fn later_messages_of_an_agent_that_nobody_has_allowed_go_twenty_times_without_a_word_of_the_person() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let is_done = async || {
    while chat.is_answering() {
      tokio::task::yield_now().await;
    }
  };
  let agent = Script::new((0..25).map(|_| answers("I see.")));
  chat.say(message("Look at it."), by("Codex", &agent)).await.unwrap();
  in_time(is_done()).await;
  plans_unallowed(&chat, "Look.", &every_five_minutes()).await;
  for nth in 0..20 {
    assert!(looks(&chat, &nth_time(nth)).await);
    begins_next(&chat, by("Codex", &agent)).await;
    in_time(is_done()).await;
  }
  assert!(looks(&chat, &nth_time(20)).await);
  let (next, ..) = chat.next_to_send().unwrap();
  let refused = in_time(chat.send(next, by("Codex", &agent))).await.unwrap_err();
  assert!(matches!(refused, ChatError::Alone), "{refused}");
  chat.cannot_begin(signed_out());

  let mine = once(&chat, "Mine.", "2026-12-10T11:00").await;
  assert!(looks(&chat, &at("2026-12-10T11:00")).await);
  let next = chat.next_to_send().unwrap().0;
  chat.cannot_go(next, signed_out());
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, mine);
  in_time(is_done()).await;
  assert!(looks(&chat, &at("2026-12-10T11:05")).await);
  begins_next(&chat, by("Codex", &agent)).await;
  in_time(is_done()).await;
  assert_eq!(agent.prompts().len(), 23);
}

fn every_five_minutes() -> When {
  when("2026-12-10T09:00", Some(Every::Minutes(5)))
}

fn nth_time(nth: i64) -> ZonedDateTime {
  let since = jiff::SignedDuration::from_mins(5 * nth);
  morning(0).checked_add(since).unwrap()
}

struct Alone {
  chat: Arc<Chat>,
  agent: Arc<Script>,
  shown: Shown,
  turns: usize,
  tasks: u32,
}

impl Alone {
  fn new(chat: &Arc<Chat>, parts: impl IntoIterator<Item = Part>) -> Self {
    let more = (0..100).map(|_| answers("I see."));
    Self::with(chat, Script::new(parts.into_iter().chain(more)))
  }

  fn with(chat: &Arc<Chat>, agent: Arc<Script>) -> Self {
    Self {
      chat: chat.clone(),
      agent,
      shown: Shown::of(chat),
      turns: 0,
      tasks: 0,
    }
  }

  fn by(&self) -> Answerer {
    codex(&self.agent)
  }

  async fn ends(&mut self) {
    self.turns += 1;
    self.shown.until_ended(self.turns).await;
  }

  async fn says(&mut self, words: &str) {
    self.chat.say(message(words), self.by()).await.unwrap();
    self.ends().await;
  }

  async fn sets_goal(&mut self) {
    let goal = Message {
      command: Some(Command::Goal),
      ..message("/goal All tests pass")
    };
    self.chat.say(goal, self.by()).await.unwrap();
    self.ends().await;
  }

  async fn tries_again(&mut self) {
    in_time(self.chat.try_again(self.by())).await.unwrap();
    self.ends().await;
  }

  async fn hears_of_a_task(&mut self) {
    self.tasks += 1;
    tells(&self.chat, "Codex", &of_task(self.tasks));
    assert!(wakes(&self.chat, self.by()).await);
    self.ends().await;
  }

  async fn is_held_back(&mut self) {
    self.tasks += 1;
    tells(&self.chat, "Codex", &of_task(self.tasks));
    until_untold(&mut self.shown, &[(self.tasks, Some(Held::Enough(20)))]).await;
    assert!(!self.chat.is_answering());
  }

  async fn next_goes(&mut self) -> u64 {
    let number = begins_next(&self.chat, self.by()).await;
    self.ends().await;
    number
  }

  async fn next_is_refused(&mut self) {
    assert!(in_time(self.chat.follows()).await);
    let (next, ..) = self.chat.next_to_send().unwrap();
    let refused = in_time(self.chat.send(next, self.by())).await.unwrap_err();
    assert!(matches!(refused, ChatError::Alone), "{refused}");
    let why = Refusal {
      kind: Kind::Other,
      told: refused.told(),
    };
    assert!(self.chat.cannot_go(next, why));
  }

  async fn goes_beyond_the_limit(&mut self, time: &str) -> bool {
    for _ in 0..20 {
      self.hears_of_a_task().await;
    }
    assert!(looks(&self.chat, &at(time)).await);
    let (next, ..) = self.chat.next_to_send().unwrap();
    match in_time(self.chat.send(next, self.by())).await {
      Ok(goes) => goes,
      Err(ChatError::Alone) => false,
      Err(error) => panic!("{error}"),
    }
  }
}

#[tokio::test]
async fn later_message_that_the_person_has_allowed_goes_on_and_counts_for_nothing() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut alone = Alone::new(&chat, [plans_for(&chat, every_five_minutes(), true)]);
  alone.says("Look at it.").await;
  for nth in 0..45 {
    assert!(looks(&chat, &nth_time(nth)).await);
    alone.next_goes().await;
  }
  for _ in 0..20 {
    alone.hears_of_a_task().await;
  }
  alone.is_held_back().await;
  assert!(looks(&chat, &nth_time(45)).await);
  alone.next_goes().await;
  alone.is_held_back().await;
  let told = alone.agent.prompts();
  assert!(told[45].contains("[`Codex` has planned this message"), "{}", told[45]);
}

#[tokio::test]
async fn later_message_that_nobody_has_allowed_is_stopped_beside_one_that_is() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  plans_unallowed(&chat, "Not allowed.", &every_five_minutes()).await;
  let mut alone = Alone::new(&chat, [plans_for(&chat, every_five_minutes(), true)]);
  alone.says("Look at it.").await;
  for nth in 0..20 {
    assert!(looks(&chat, &nth_time(nth)).await);
    alone.next_goes().await;
    alone.next_goes().await;
  }
  for nth in 20..23 {
    assert!(looks(&chat, &nth_time(nth)).await);
    alone.next_is_refused().await;
    alone.next_goes().await;
    assert_eq!(alone.shown.words(), ["Not allowed."]);
    assert_eq!(last_words(&alone.agent).last().unwrap(), "Look at the log.");
  }
}

#[tokio::test]
async fn later_message_that_nobody_has_allowed_is_not_read_in_a_turn_of_one_that_is() {
  for has_goal in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let (reads, mut plays) = Played::new();
    let parts = [plans_for(&chat, every_five_minutes(), true)];
    let tasks = (0..20).map(|_| answers("I see."));
    let mut alone = Alone::with(&chat, Script::taking(parts.into_iter().chain(tasks).chain([reads])));
    match has_goal {
      true => alone.sets_goal().await,
      false => alone.says("Look at it.").await,
    }
    plans_unallowed(&chat, "Not allowed.", &when("2026-12-10T09:00", None)).await;
    for _ in 0..20 {
      alone.hears_of_a_task().await;
    }
    assert_eq!(
      looks(&chat, &nth_time(0)).await,
      !has_goal,
      "a goal at work goes on already"
    );
    begins_next(&chat, alone.by()).await;
    let goes = if has_goal { Goes::AfterStep } else { after("Codex") };
    alone.shown.until_waiting(&[("Not allowed.", goes)]).await;
    plays.sends(read("a")).await;
    let given = plays.takes().await;
    assert_eq!(given.len(), usize::from(has_goal), "{given:?}");
    drop(plays);
    alone.ends().await;
    if !has_goal {
      alone.next_is_refused().await;
      let is_refused = |shown: &Shown| {
        let mut rows = shown.waiting.iter().flatten();
        rows.any(|row| matches!(row.goes, Goes::NotSent(Some(_))))
      };
      alone.shown.until(is_refused).await;
    }
  }
}

#[tokio::test]
async fn later_message_planned_while_an_agent_goes_on_for_a_goal_is_not_allowed() {
  for fails_first in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let plans = plans_for(&chat, when("2026-12-10T10:00", None), false);
    let broken = fails_first.then(|| fails(vec![], at_limit()));
    let parts = [answers("Not yet.")].into_iter().chain(broken).chain([plans]);
    let mut alone = Alone::new(&chat, parts);
    alone.sets_goal().await;
    let run = chat.begins_run("tidy".into(), Whose::Person, "tidy.js".into(), "/tidy".into());
    let run = run.unwrap().run;
    let checked = Checked {
      condition: "All tests pass".into(),
      by: By::Command {
        command: "cargo test".into(),
        folder: None,
        code: 1,
      },
      holds: false,
      said: "Two fail.".into(),
      took: 1,
    };
    chat.goal_was_checked(&chat.goal_is_due().unwrap(), checked, true);
    chat.of_run(run, ScriptNews::Shows("Tidied.".into()));
    let due = chat.goal_is_due().unwrap();
    assert!(in_time(chat.goes_on_for_goal(&due, alone.by())).await.unwrap());
    alone.ends().await;
    if fails_first {
      alone.tries_again().await;
    }
    in_time(chat.change_goal(OfGoal::End, None)).await.unwrap();
    assert_eq!(chat.plans().all().len(), 1);
    assert!(!alone.goes_beyond_the_limit("2026-12-10T10:00").await);
  }
}

#[tokio::test]
async fn later_message_that_is_allowed_goes_behind_a_command_that_is_stopped() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let go = CancellationToken::new();
  let parts = [plans_for(&chat, every_five_minutes(), true)];
  let tasks = (0..20).map(|_| answers("I see."));
  let mut alone = Alone::new(&chat, parts.into_iter().chain(tasks).chain([until(&go)]));
  alone.says("Look at it.").await;
  let run = chat.begins_run("tidy".into(), Whose::Person, "tidy.js".into(), "/tidy".into());
  let run = run.unwrap();
  for _ in 0..20 {
    alone.hears_of_a_task().await;
  }
  let refused = in_time(chat.say_for_run(run.clone(), message("Tidy."), alone.by())).await;
  assert!(matches!(refused, Err(ChatError::Alone)));

  assert!(looks(&chat, &nth_time(0)).await);
  begins_next(&chat, alone.by()).await;
  let waits = in_time(chat.wait_for_run(run, message("Tidy."), begun_by("Codex"))).await;
  assert!(matches!(waits.unwrap(), Some(Sent::Waits(_))));
  assert!(!looks(&chat, &nth_time(1)).await);
  go.cancel();
  alone.ends().await;
  alone.next_is_refused().await;
  alone.next_goes().await;
  assert_eq!(alone.shown.words(), ["Tidy."]);
}

#[tokio::test]
async fn later_message_is_still_allowed_for_the_next_runner_but_not_one_of_an_older_one() {
  for is_older in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut alone = Alone::new(&chat, [plans_by_itself(&chat)]);
    alone.says("Look at it.").await;
    runner.is_quiet().await;
    let id = chat.id();
    drop((alone, chat));
    if is_older {
      let forget = "UPDATE chat_later SET plan = json_remove(plan, '$.is_allowed')";
      assert_eq!(runner.look().execute(forget, []).unwrap(), 1);
    }
    let runner = runner.restart().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut alone = Alone::new(&chat, []);
    alone.turns = 1;
    assert_eq!(alone.goes_beyond_the_limit("2026-12-10T09:00").await, !is_older);
  }
}

#[tokio::test]
async fn later_message_planned_without_a_question_is_allowed_only_in_a_turn_of_the_person() {
  const TEN: &str = "2026-12-10T10:00";
  let runner = Runner::new().await;
  let plans = |chat: &Arc<Chat>, said_yes| plans_for(chat, when(TEN, None), said_yes);
  let broken = || fails(vec![], at_limit());

  let chat = runner.chat().await;
  let mut alone = Alone::new(&chat, [plans(&chat, false)]);
  alone.says("Plan it.").await;
  assert!(alone.goes_beyond_the_limit(TEN).await, "a message of the person");

  for said_yes in [false, true] {
    let chat = runner.chat().await;
    let mut alone = Alone::new(&chat, [answers("Yes."), plans(&chat, said_yes)]);
    alone.says("Go.").await;
    alone.hears_of_a_task().await;
    alone.says("Go on.").await;
    assert_eq!(
      alone.goes_beyond_the_limit(TEN).await,
      said_yes,
      "a task that has ended"
    );
  }

  let chat = runner.chat().await;
  let mut alone = Alone::new(&chat, [plans_by_itself(&chat), plans(&chat, false)]);
  alone.says("Plan it.").await;
  assert!(looks(&chat, &morning(0)).await);
  alone.next_goes().await;
  assert!(!alone.goes_beyond_the_limit(TEN).await, "a message that was planned");

  let chat = runner.chat().await;
  once(&chat, "Mine.", "2026-12-10T09:00").await;
  let mut alone = Alone::new(&chat, [plans(&chat, false)]);
  assert!(looks(&chat, &morning(0)).await);
  alone.next_goes().await;
  assert!(
    alone.goes_beyond_the_limit(TEN).await,
    "one that the person has planned"
  );

  let chat = runner.chat().await;
  let mut alone = Alone::new(&chat, [broken(), broken(), plans(&chat, false)]);
  alone.says("Plan it.").await;
  let run = chat.begins_run("tidy".into(), Whose::Person, "tidy.js".into(), "/tidy".into());
  chat.of_run(run.unwrap().run, ScriptNews::Shows("Tidied.".into()));
  alone.tries_again().await;
  tells(&chat, "Codex", &of_task(100));
  chat.cannot_wake(&begun_by("Codex"), &signed_out());
  alone.tries_again().await;
  assert!(
    alone.goes_beyond_the_limit(TEN).await,
    "a message of the person, tried again"
  );

  let chat = runner.chat().await;
  let mut alone = Alone::new(&chat, [answers("Yes."), broken(), plans(&chat, false)]);
  alone.says("Go.").await;
  alone.hears_of_a_task().await;
  alone.tries_again().await;
  assert!(!alone.goes_beyond_the_limit(TEN).await, "a task, tried again");
}

#[tokio::test]
async fn later_message_of_an_agent_goes_with_the_part_in_which_it_was_planned() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_by_itself(&chat), plans_by_itself(&chat)]);
  let mut before = Vec::new();
  for (words, turn) in [("One", 1), ("Two", 2)] {
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    shown.until_ended(turn).await;
    let said = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Said(_)));
    before.push(said.unwrap().number);
  }
  once(&chat, "Mine.", "2026-12-10T10:00").await;
  shown.until(|shown| shown.planned.len() == 3).await;

  let copy = runner.chats.begin_from(chat.id(), Until::ThroughReply(before[1] + 1));
  let copy = copy.await.unwrap().chat;
  assert_eq!(copy.next_planned, None);
  let copy = runner.chats.chat(copy.id).await.unwrap();
  assert!(copy.plans().all().is_empty(), "or it would go twice");

  for (before, planned) in [(before[1], 2), (before[0], 1)] {
    go_back(&chat, before).await.unwrap();
    shown.until(|shown| shown.planned.len() == planned).await;
  }
  assert_eq!(shown.planned[0].words, "Mine.");
  runner.is_quiet().await;
  assert_eq!(rows(&runner, "chat_later"), 1);
}

#[tokio::test]
async fn later_message_that_a_window_holds_goes_with_its_part_and_the_window_can_ask() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_by_itself(&chat)]);
  chat.say(message("One"), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  shown.until(|shown| shown.planned.len() == 1).await;
  let number = shown.planned[0].number;
  let held = chat.hold_planned(number, 1).await.unwrap();
  assert!(held.is_some());
  assert_eq!(chat.hold_planned(number, 1).await.unwrap(), held, "it is still there");
  assert_eq!(chat.hold_planned(number, 2).await.unwrap(), None);

  let said = shown.entries.iter().find(|entry| matches!(entry.what, What::Said(_)));
  go_back(&chat, said.unwrap().number).await.unwrap();
  assert_eq!(chat.hold_planned(number, 1).await.unwrap(), None);
  let now = now();
  let change = chat.change_planned(number, 1, message("Mine."), begun_by("Codex"), None, &now);
  assert!(matches!(in_time(change).await, Err(ChatError::NotPlanned)));
  assert!(chat.plans().all().is_empty());
}

#[tokio::test]
async fn later_message_of_an_agent_that_was_missed_goes_with_its_part_too() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_by_itself(&chat), plans_by_itself(&chat)]);
  let mut before = Vec::new();
  for (words, turn) in [("One", 1), ("Two", 2)] {
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    shown.until_ended(turn).await;
    let said = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Said(_)));
    before.push(said.unwrap().number);
  }
  once(&chat, "Mine.", "2026-12-10T09:00").await;
  assert!(!looks(&chat, &morning(30)).await);
  let (log, mine) = (("Look at the log.", NOT_SENT), ("Mine.", NOT_SENT));
  shown.until_waiting(&[log.clone(), log.clone(), mine.clone()]).await;
  let id = chat.id();
  drop((chat, shown, agent));

  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  for (before, left) in [(before[1], vec![log, mine.clone()]), (before[0], vec![mine])] {
    go_back(&chat, before).await.unwrap();
    shown.until_waiting(&left).await;
    runner.is_quiet().await;
    assert_eq!(rows(&runner, "chat_waiting"), left.len() as i64);
  }
  let missed = runner.chats.listed(id).await.unwrap().missed;
  assert_eq!(missed, Some(millis("2026-12-10T09:00")));
}

#[tokio::test]
async fn later_message_that_is_due_while_somebody_goes_back_waits_behind_the_new_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([answers("One."), until(&go), answers("Look.")]);
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  let said = shown.entries[0].number;
  let number = once(&chat, "Look.", "2026-12-10T09:00").await;
  runner.is_quiet().await;

  let nobody_else_writes = runner.look();
  nobody_else_writes.execute_batch("BEGIN IMMEDIATE").unwrap();
  let goes_back = async {
    let instead = chat.say_instead(said, message("1?"), by("Codex", &agent), None, |_| ());
    in_time(instead).await.unwrap();
  };
  let is_due = async {
    while !chat.works() {
      tokio::task::yield_now().await;
    }
    let nine = morning(0);
    let mut look = pin!(chat.look_at_the_clock(&nine, Some(Timestamp::MIN)));
    assert!(
      futures_util::poll!(&mut look).is_pending(),
      "nobody knows yet what stays"
    );
    nobody_else_writes.execute_batch("COMMIT").unwrap();
    in_time(look).await.unwrap()
  };
  let ((), begins) = tokio::join!(goes_back, is_due);
  assert!(!begins);
  assert_eq!(chat.next_to_send(), None);
  assert!(chat.follows().now_or_never().is_none());
  shown.until_waiting(&[("Look.", after("Codex"))]).await;
  go.cancel();
  assert_eq!(begins_next(&chat, by("Codex", &agent)).await, number);
  shown.until_ended(2).await;
  assert_eq!(last_words(&agent), ["One?", "1?", "Look."]);
}

#[tokio::test]
async fn later_picture_of_a_message_goes_with_the_last_that_has_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let go = CancellationToken::new();
  let agent = Script::new([until(&go)]);
  chat.say(message("One"), by("Codex", &agent)).await.unwrap();
  let picture = Message {
    images: vec![image(b"red")],
    ..message("Look.")
  };
  for every in [None, Some(Every::Day)] {
    let number = plans(&chat, picture.clone(), "Codex", &when("2026-12-10T09:00", every)).await;
    assert!(!looks(&chat, &morning(0)).await);
    shown.until_waiting(&[("Look.", after("Codex"))]).await;
    in_time(chat.all_saved()).await;
    assert_eq!((rows(&runner, "chat_later"), rows(&runner, "chat_waiting")), (1, 0));
    let waiting = shown.number("Look.");
    let taken = in_time(chat.take_out(waiting, pending())).await.unwrap();
    assert_eq!(taken.unwrap().0, picture);
    if every.is_some() {
      assert_eq!(pictures(&runner), [b"red"], "the next one of the series has it");
      in_time(chat.take_planned_out(number.number)).await.unwrap().unwrap();
    }
    assert_eq!(pictures(&runner), Vec::<Vec<u8>>::new());
    shown.until_waiting(&[]).await;
  }
  go.cancel();
}

#[tokio::test]
async fn later_an_agent_takes_back_only_what_an_agent_has_planned() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mine = once(&chat, "Mine.", "2026-12-10T10:00").await;
  let agent = Script::new([plans_by_itself(&chat)]);
  chat.say(message("Plan it."), by("Codex", &agent)).await.unwrap();
  runner.is_quiet().await;
  let plans = chat.plans();
  let own = plans.all()[0].number;
  assert!(matches!(plans.take_back(mine).await.unwrap(), TakenBack::OfThePerson));
  let taken = plans.take_back(own).await.unwrap();
  assert!(matches!(taken, TakenBack::Planned(planned) if planned.number == own));
  assert!(matches!(plans.take_back(own).await.unwrap(), TakenBack::NotThere));
  let left: Vec<_> = plans.all().into_iter().map(|planned| planned.number).collect();
  assert_eq!(left, [mine]);
  let rule = Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap();
  let after_its_turn = plans.plan("Once more.".into(), rule, true, &now()).await;
  assert!(matches!(after_its_turn, Err(ChatError::Gone)));
}

#[tokio::test]
async fn later_messages_of_a_chat_are_twenty_at_most_and_go_with_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  for _ in 0..20 {
    once(&chat, "Look.", "2026-12-10T09:00").await;
  }
  let one_more = ToPlan {
    message: message("Look."),
    by: begun_by("Codex"),
    rule: Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap(),
    agent: None,
  };
  let refused = chat.plan(one_more, &now()).await.unwrap_err();
  assert!(
    refused.told().sentence.starts_with("20 messages are planned"),
    "{refused}"
  );

  assert!(looks(&chat, &morning(5)).await);
  shown
    .until(|shown| shown.words().len() == 20 && shown.planned.is_empty())
    .await;
  assert!(!looks(&chat, &morning(5)).await);
  let other = runner.chat().await;
  daily(&other, "Look.").await;
  for chat in [chat, other] {
    runner.chats.delete(chat.id()).await.unwrap();
    assert!(chat.look_at_the_clock(&morning(5), Some(Timestamp::MIN)).await.is_err());
  }
  assert!(runner.chats.timetable().borrow().is_empty());
  assert_eq!((rows(&runner, "chat_later"), rows(&runner, "chat_waiting")), (0, 0));
}

#[tokio::test]
async fn later_message_that_cannot_be_saved_is_refused() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let full = "CREATE TRIGGER full BEFORE INSERT ON chat_later BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
  runner.look().execute_batch(full).unwrap();
  let to_plan = || ToPlan {
    message: message("Look."),
    by: begun_by("Codex"),
    rule: Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap(),
    agent: None,
  };
  let refused = in_time(chat.plan(to_plan(), &now())).await.unwrap_err();
  assert!(matches!(refused, ChatError::NotSaved(_)));
  assert!(chat.plans().all().is_empty());
  runner.take_all_again();
  runner.is_quiet().await;
  assert_eq!(rows(&runner, "chat_later"), 0);
  in_time(chat.plan(to_plan(), &now())).await.unwrap();
  assert_eq!(rows(&runner, "chat_later"), 1);
}
