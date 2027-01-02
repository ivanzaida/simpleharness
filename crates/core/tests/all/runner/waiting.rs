use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Standing, Steps, Turn};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::work::room::Agents;
use simpleharness_link::chat::{ChatId, Goes, Message, Now, What};
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, Theme};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind, Image, Step};
use simpleharness_link::wire::{LONGEST, LONGEST_MESSAGE};
use tokio::sync::{Semaphore, watch};

use super::means;
use super::near::{asks, near, near_in, near_with_the_longest, until};
use super::screen::{FOR_THE_LONGEST, Screen, is_a_sentence, say, with};

#[derive(Clone, Copy, PartialEq)]
pub enum Is {
  Good,
  SignedOut,
  Unknown,
  Silent,
}

pub struct Desk {
  goes_on: Semaphore,
  prompts: Mutex<Vec<String>>,
  pub is: watch::Sender<Is>,
  asked: AtomicUsize,
  takes: AtomicBool,
}

pub struct Seats(pub Arc<Desk>);

struct Seated(Arc<Desk>);

impl Desk {
  pub fn new() -> Arc<Self> {
    Arc::new(Self {
      goes_on: Semaphore::new(0),
      prompts: Mutex::default(),
      is: watch::Sender::new(Is::Good),
      asked: AtomicUsize::new(0),
      takes: AtomicBool::new(false),
    })
  }

  /// Of an agent that takes messages, only a step if one waits.
  pub fn ends(&self, turns: usize) {
    self.goes_on.add_permits(turns);
  }

  pub fn prompts(&self) -> Vec<String> {
    self.prompts.lock().unwrap().clone()
  }

  pub fn asked(&self) -> usize {
    self.asked.load(Ordering::SeqCst)
  }
}

impl Agents for Seats {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    _: &'a str,
    _: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let agent: Arc<dyn Agent> = Arc::new(Seated(self.0.clone()));
    Box::pin(async { Ok(agent) })
  }
}

impl Agent for Seated {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    self.0.prompts.lock().unwrap().push(turn.prompt);
    Box::pin(async move {
      steps.send(Step::Text("I work.".into())).await;
      loop {
        self.0.goes_on.acquire().await.unwrap().forget();
        let all = match self.takes_messages() {
          true => steps.mail().waiting().await,
          false => Vec::new(),
        };
        if all.is_empty() {
          return Ok(Ran::default());
        }
        for message in all {
          steps.took(message.number).await;
        }
      }
    })
  }

  fn takes_messages(&self) -> bool {
    self.0.takes.load(Ordering::SeqCst)
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    self.0.asked.fetch_add(1, Ordering::SeqCst);
    let mut is = self.0.is.subscribe();
    Box::pin(async move {
      let is = *is.wait_for(|is| *is != Is::Silent).await.unwrap();
      match is {
        Is::SignedOut => Err(AgentError::SignedOut {
          agent: "Scripted",
          command: "scripted login",
        }),
        Is::Unknown => Err(AgentError::Failed(Told::said("Nobody knows."))),
        Is::Good | Is::Silent => Ok(Standing::default()),
      }
    })
  }
}

type Row = (String, Goes);

fn rows(screen: &Screen, chat: ChatId) -> Option<Vec<Row>> {
  let rows = screen.open[&chat].waiting.as_ref()?;
  Some(rows.iter().map(|row| (row.words.clone(), row.goes.clone())).collect())
}

pub async fn until_rows(screen: &mut Screen, chat: ChatId, all: &[(&str, Goes)]) {
  let all: Vec<Row> = all
    .iter()
    .map(|(words, goes)| ((*words).to_owned(), goes.clone()))
    .collect();
  screen.until(|screen| rows(screen, chat).as_ref() == Some(&all)).await;
}

pub fn number(screen: &Screen, chat: ChatId, words: &str) -> u64 {
  let mut rows = screen.open[&chat].waiting.iter().flatten();
  rows.find(|row| row.words == words).unwrap().number
}

pub fn said(screen: &Screen, chat: ChatId) -> Vec<&str> {
  let entries = screen.open[&chat].entries.iter();
  let said = entries.filter_map(|entry| match &entry.what {
    What::Said(text) => Some(&**text),
    _ => None,
  });
  said.collect()
}

fn said_meanwhile(screen: &Screen, chat: ChatId) -> Vec<&str> {
  let entries = screen.open[&chat].entries.iter();
  let said = entries.filter_map(|entry| match &entry.what {
    What::SaidMeanwhile(text) => Some(&**text),
    _ => None,
  });
  said.collect()
}

fn after_it() -> Goes {
  Goes::AfterTurn("Scripted".into())
}

pub const NOT_SENT: Goes = Goes::NotSent(None);

pub struct Set {
  pub one: Screen,
  pub chat: ChatId,
  pub account: String,
  pub other_account: String,
  pub project: String,
}

pub async fn set(near: &super::near::Near) -> Set {
  let mut one = Screen::following(near).await;
  let account = one.add_account("Main", "http://127.0.0.1:1").await;
  let other_account = one.add_account("Other", "http://127.0.0.1:1").await;
  let project = one.add_project(&super::project(&near.folder)).await;
  let chat = one.begin(&project, None).await;
  one.open(chat).await;
  Set {
    one,
    chat,
    account,
    other_account,
    project,
  }
}

#[test]
fn runner_begins_the_turns_of_what_waits_one_after_the_other() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Two").await;
    one.say(chat, &other_account, "Three").await;
    // It comes behind all that was to be saved before it.
    one.change(Change::Theme(Theme::Light)).await;
    let newest = Screen::following(near).await;
    assert_eq!(newest.settings.unwrap().general.last.unwrap().account, other_account);
    let both = [("Two", after_it()), ("Three", after_it())];
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &both).await;
    }
    desk.is.send_replace(Is::Unknown);
    desk.ends(1);
    // Until its turn begins it is asked whether its agent can be used at all.
    until(|| desk.prompts().len() == 2).await;
    assert_eq!(desk.asked(), 1);
    until_rows(&mut one, chat, &[("Three", after_it())]).await;
    assert_eq!(one.now(chat), Some(Now::Working));
    let refusal = one
      .refused(Ask::TryAgain {
        chat,
        with: with(&account),
      })
      .await;
    assert!(refusal.told.sentence.starts_with("An agent is still working"));
    desk.ends(2);
    for screen in [&mut one, &mut other] {
      screen.until_ended(chat, 3).await;
      until_rows(screen, chat, &[]).await;
      assert_eq!(said(screen, chat), ["One", "Two", "Three"]);
      assert_eq!(screen.open[&chat].ends(), [Ended::Done, Ended::Done, Ended::Done]);
    }
    until(|| !near.work.works()).await;
  });
  assert_eq!(desk.prompts().len(), 3);
}

#[test]
fn runner_hands_a_message_over_after_a_step_to_the_one_who_works() {
  let desk = Desk::new();
  desk.takes.store(true, Ordering::SeqCst);
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Queued").await;
    one.done(super::screen::steer(chat, &account, "Two")).await;
    one.done(super::screen::steer(chat, &other_account, "Three")).await;
    let mut large = super::screen::steer(chat, &account, "Four");
    if let Ask::Steer { with, .. } = &mut large {
      with.model = Some("large".into());
    }
    one.done(large).await;
    let rows = [
      ("Two", Goes::Unread),
      ("Queued", after_it()),
      ("Three", after_it()),
      ("Four", after_it()),
    ];
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &rows).await;
    }
    desk.ends(1);
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &rows[1..]).await;
      assert_eq!(said_meanwhile(screen, chat), ["Two"]);
    }
    // The next of them ends the turn, and the other three have one each.
    desk.ends(4);
    one.until_ended(chat, 4).await;
    until_rows(&mut one, chat, &[]).await;
    assert_eq!(said(&one, chat), ["One", "Queued", "Three", "Four"]);
    assert_eq!(said_meanwhile(&one, chat), ["Two"]);
  });
  assert_eq!(desk.prompts().len(), 4);
}

#[test]
fn runner_reopens_with_two_unread_messages_larger_together_than_one_update() {
  let desk = Desk::new();
  desk.takes.store(true, Ordering::SeqCst);
  near_with_the_longest(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.patience = FOR_THE_LONGEST;
    one.say(chat, &account, "Go").await;
    one.close(chat).await;
    let size = 33 * 1024 * 1024;
    for word in ["a", "b"] {
      one.done(super::screen::steer(chat, &account, &word.repeat(size))).await;
    }
    one.open(chat).await;
    one
      .until(|screen| {
        let open = &screen.open[&chat];
        assert_eq!(open.lost, None);
        open.waiting.is_some()
      })
      .await;
    let waiting = one.open[&chat].waiting.as_ref().unwrap();
    assert_eq!(waiting.len(), 2);
    for (row, letter) in waiting.iter().zip(b"ab") {
      assert_eq!(row.goes, Goes::Unread);
      assert_eq!(row.words.len(), size);
      assert!(row.words.bytes().all(|byte| byte == *letter));
    }
    let numbers: Vec<_> = waiting.iter().map(|row| row.number).collect();
    desk.ends(2);
    one.until_ended(chat, 1).await;
    let open = &one.open[&chat];
    let read = open
      .entries
      .iter()
      .filter(|entry| matches!(entry.what, What::SaidMeanwhile(_)));
    let expected: Vec<_> = numbers.into_iter().zip(read.map(|entry| entry.number)).collect();
    assert_eq!(expected.len(), 2);
    assert_eq!(open.entered, expected);
    assert!(open.waiting.as_ref().unwrap().is_empty());
  });
}

async fn unread(screen: &mut Screen, chat: ChatId, text: &str) -> u64 {
  screen
    .until(|screen| {
      let open = &screen.open[&chat];
      assert_eq!(open.lost, None);
      open
        .waiting
        .as_ref()
        .is_some_and(|rows| rows.iter().any(|row| row.goes == Goes::Unread))
    })
    .await;
  let rows = screen.open[&chat].waiting.as_ref().unwrap();
  assert_eq!(rows.len(), 1);
  assert!(rows[0].words == text);
  rows[0].number
}

#[test]
fn runner_refuses_a_model_that_would_leave_no_room_to_take_the_message_out() {
  let desk = Desk::new();
  near_with_the_longest(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.patience = FOR_THE_LONGEST;
    one.say(chat, &account, "Go").await;
    let send = |text, model| {
      let mut by = with(&account);
      by.model = Some(model);
      Ask::Say {
        chat,
        message: Message {
          text,
          ..Message::default()
        },
        with: by,
        place: None,
        thinking_since: None,
      }
    };
    // The request fits exactly, but the pencil's reply would be larger.
    let empty = send(String::new(), String::new());
    let envelope = serde_json::json!({"ask": {"id": 0, "ask": empty}}).to_string().len();
    let ask = send(
      "x".repeat(LONGEST_MESSAGE),
      "m".repeat(LONGEST - LONGEST_MESSAGE - envelope),
    );
    let refusal = one.refused(ask).await;
    assert_eq!(refusal.told.key, "chat.choice_too_long");
    is_a_sentence(&refusal);

    one.say(chat, &account, "Next").await;
    until_rows(&mut one, chat, &[("Next", after_it())]).await;
    desk.ends(2);
    one.until_ended(chat, 2).await;
    assert_eq!(said(&one, chat), ["Go", "Next"]);
  });
}

#[test]
fn runner_keeps_the_agents_default_while_a_message_waits() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.say(chat, &account, "One").await;
    let mut next = say(chat, &account, "Two");
    let Ask::Say { with: by, .. } = &mut next else {
      unreachable!()
    };
    *by = with(&account).fixed();
    one.done(next).await;
    one
      .change(Change::AccountModel {
        account: account.clone(),
        model: Some("another".into()),
        effort: Some("high".into()),
      })
      .await;
    let settings = Screen::following(near).await.settings.unwrap();
    assert_eq!(settings.general.last, Some(with(&account)));
    desk.ends(2);
    one.until_ended(chat, 2).await;
    let choices = one.open[&chat].entries.iter().filter_map(|entry| match &entry.what {
      What::Begun(by) => Some((by.model.as_deref(), by.effort.as_deref())),
      _ => None,
    });
    assert_eq!(choices.collect::<Vec<_>>(), [(Some("scripted"), None), (None, None)]);
  });
}

#[test]
fn runner_counts_the_encoded_model_and_effort_inherited_from_the_account() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set { one, chat, account, .. } = set(near).await;
    let half = (LONGEST - LONGEST_MESSAGE) / 8;
    one
      .change(Change::AccountModel {
        account: account.clone(),
        model: Some("m".repeat(half)),
        effort: Some("\"".repeat(half / 2)),
      })
      .await;
    let refusal = one.refused(super::screen::steer(chat, &account, "Go")).await;
    assert_eq!(refusal.told.key, "chat.choice_too_long");
    assert!(desk.prompts().is_empty());
  });
}

#[test]
fn runner_keeps_the_longest_message_through_steering_editing_and_delivery() {
  let desk = Desk::new();
  desk.takes.store(true, Ordering::SeqCst);
  near_with_the_longest(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.patience = FOR_THE_LONGEST;
    one.say(chat, &account, "Go").await;
    let text = "x".repeat(LONGEST_MESSAGE);
    one.say(chat, &account, &text).await;
    one
      .until(|s| s.open[&chat].waiting.as_ref().is_some_and(|rows| !rows.is_empty()))
      .await;
    let row = &one.open[&chat].waiting.as_ref().unwrap()[0];
    assert_eq!(row.goes, after_it());
    let waiting = row.number;
    one.done(Ask::SendNow { chat, waiting }).await;
    assert_eq!(unread(&mut one, chat, &text).await, waiting);
    one.close(chat).await;
    one.open(chat).await;
    assert_eq!(unread(&mut one, chat, &text).await, waiting);

    let taken = take_out(&one, chat, waiting).await.unwrap();
    assert!(taken.message.text == text);
    until_rows(&mut one, chat, &[]).await;
    one
      .done(Ask::PutBack {
        chat,
        waiting,
        message: taken.message,
        with: taken.with,
        once: None,
      })
      .await;
    assert_eq!(unread(&mut one, chat, &text).await, waiting);

    let taken = take_out(&one, chat, waiting).await.unwrap();
    assert!(taken.message.text == text);
    until_rows(&mut one, chat, &[]).await;
    one
      .done(Ask::Say {
        chat,
        message: taken.message,
        with: taken.with,
        place: Some(waiting),
        thinking_since: None,
      })
      .await;
    unread(&mut one, chat, &text).await;
    desk.ends(2);
    one.until_ended(chat, 1).await;
    assert!(said_meanwhile(&one, chat) == [text.as_str()]);
  });
}

#[test]
fn runner_begins_a_turn_with_the_longest_steer_and_refuses_an_extra_encoded_byte() {
  let desk = Desk::new();
  desk.takes.store(true, Ordering::SeqCst);
  near_with_the_longest(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.patience = FOR_THE_LONGEST;
    one.say(chat, &account, "Go").await;
    let mut text = "x".repeat(LONGEST_MESSAGE - 1);
    text.push('\n');
    let too_long = one.refused(super::screen::steer(chat, &account, &text)).await;
    assert_eq!(too_long.told.key, "chat.message_too_long");
    is_a_sentence(&too_long);
    text.replace_range(..1, "");
    one.done(super::screen::steer(chat, &account, &text)).await;
    unread(&mut one, chat, &text).await;
    desk.takes.store(false, Ordering::SeqCst);
    desk.ends(2);
    one.until_ended(chat, 2).await;
    assert!(said(&one, chat) == ["Go", text.as_str()]);
    assert!(said_meanwhile(&one, chat).is_empty());
  });
}

#[test]
fn runner_does_not_send_what_no_agent_can_get() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let refusal = one.refused(say(chat, "nobody", "To whom?")).await;
    is_a_sentence(&refusal);
    let gone = refusal;

    one.say(chat, &account, "One").await;
    one.say(chat, &other_account, "Two").await;
    one.say(chat, &account, "Three").await;
    let refusal = one.refused(say(chat, "nobody", "To whom?")).await;
    assert_eq!(refusal, gone);
    one.change(Change::RemoveAccount(other_account)).await;
    desk.ends(1);
    until_rows(
      &mut one,
      chat,
      &[("Two", Goes::NotSent(Some(gone.clone()))), ("Three", NOT_SENT)],
    )
    .await;
    until(|| !near.work.works()).await;
    let two = number(&one, chat, "Two");
    let refusal = one.refused(Ask::SendNow { chat, waiting: two }).await;
    assert_eq!(refusal, gone);

    desk.is.send_replace(Is::SignedOut);
    let three = number(&one, chat, "Three");
    let refusal = one.refused(Ask::SendNow { chat, waiting: three }).await;
    is_a_sentence(&refusal);
    assert_eq!(refusal.kind, FailureKind::SignedOut);
    let both = [
      ("Three", Goes::NotSent(Some(refusal))),
      ("Two", Goes::NotSent(Some(gone))),
    ];
    until_rows(&mut one, chat, &both).await;

    desk.is.send_replace(Is::Good);
    one.done(Ask::SendNow { chat, waiting: three }).await;
    one.done(Ask::SendNow { chat, waiting: three }).await;
    desk.ends(1);
    one.until_ended(chat, 2).await;
    assert_eq!(said(&one, chat), ["One", "Three"]);
    assert_eq!(one.open[&chat].waiting.as_ref().unwrap().len(), 1);
  });
  assert_eq!(desk.prompts().len(), 2);
}

#[test]
fn runner_stops_a_message_whose_turn_is_about_to_begin() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let mut turns = 0;
    for how in ["stop", "take out", "remove", "delete"] {
      one.say(chat, &account, "One").await;
      one.say(chat, &account, "Two").await;
      until_rows(&mut one, chat, &[("Two", after_it())]).await;
      desk.is.send_replace(Is::Silent);
      let asked = desk.asked();
      desk.ends(1);
      until(|| desk.asked() > asked).await;
      until_rows(&mut one, chat, &[("Two", Goes::Now)]).await;
      turns += 1;
      let two = number(&one, chat, "Two");
      match how {
        "stop" => {
          one.done(Ask::Stop(chat)).await;
          until_rows(&mut one, chat, &[("Two", NOT_SENT)]).await;
          assert!(matches!(take_out(&one, chat, two).await, Some(TakenOut { .. })));
          one.done(Ask::LetGo { chat, waiting: two }).await;
        }
        "take out" => {
          assert!(take_out(&one, chat, two).await.is_some());
          one.done(Ask::LetGo { chat, waiting: two }).await;
        }
        "remove" => {
          one.change(Change::RemoveProject(project.clone())).await;
          until_rows(&mut one, chat, &[("Two", NOT_SENT)]).await;
          one.refused(Ask::SendNow { chat, waiting: two }).await;
          // The person can still have it and think again.
          let taken_out = take_out(&one, chat, two).await.unwrap();
          let back = Ask::PutBack {
            chat,
            waiting: two,
            message: taken_out.message,
            with: taken_out.with,
            once: None,
          };
          one.done(back).await;
          until_rows(&mut one, chat, &[("Two", NOT_SENT)]).await;
          assert!(take_out(&one, chat, two).await.is_some());
          one.change(Change::AddProject(project.clone())).await;
        }
        _ => one.done(Ask::Delete(chat)).await,
      }
      desk.is.send_replace(Is::Good);
      until(|| !near.work.works()).await;
      assert_eq!(desk.prompts().len(), turns, "{how}");
    }
  });
}

#[test]
fn runner_sends_the_first_that_waits_and_says_nothing_if_there_is_none() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    let is_away = |one: &Screen| one.shown(chat).chat.put_away;
    one.say(chat, &account, "Zero").await;
    desk.ends(1);
    one.until_ended(chat, 1).await;
    until(|| !near.work.works()).await;
    one.done(Ask::PutAway { chat, away: true }).await;
    one.until(is_away).await;
    one.change(Change::RemoveProject(project.clone())).await;
    assert_eq!(one.ask(Ask::SendFirst { chat }).await, Ok(Reply::SentFirst(false)));
    one.change(Change::AddProject(project.clone())).await;
    one.until(|one| one.now(chat).is_some()).await;
    assert!(is_away(&one), "nothing has happened");

    for words in ["One", "Two", "Three", "Four"] {
      one.say(chat, &account, words).await;
    }
    until_rows(
      &mut one,
      chat,
      &["Two", "Three", "Four"].map(|words| (words, after_it())),
    )
    .await;
    one.done(Ask::Stop(chat)).await;
    until_rows(&mut one, chat, &["Two", "Three", "Four"].map(|words| (words, NOT_SENT))).await;
    until(|| !near.work.works()).await;
    one.done(Ask::PutAway { chat, away: true }).await;
    one.until(is_away).await;
    let twice = [(); 2].map(|()| asks(&one, Ask::SendFirst { chat }));
    for sent in twice {
      assert_eq!(sent.reply().await, Ok(Reply::SentFirst(true)));
    }
    one.until(|one| !is_away(one)).await;
    desk.ends(2);
    one.until_ended(chat, 4).await;
    until_rows(&mut one, chat, &[("Four", NOT_SENT)]).await;
    assert_eq!(said(&one, chat), ["Zero", "One", "Two", "Three"]);
    until(|| !near.work.works()).await;

    let [first, second] = [(); 2].map(|()| asks(&one, Ask::SendFirst { chat }));
    let both = [first.reply().await, second.reply().await];
    assert!(both.contains(&Ok(Reply::SentFirst(true))) && both.contains(&Ok(Reply::SentFirst(false))));
    desk.ends(1);
    one.until_ended(chat, 5).await;
    until(|| !near.work.works()).await;
  });
}

pub async fn take_out(screen: &Screen, chat: ChatId, waiting: u64) -> Option<TakenOut> {
  match screen.ask(Ask::TakeOut { chat, waiting }).await {
    Ok(Reply::TookOut(taken_out)) => taken_out,
    Ok(Reply::AgentHasIt) => None,
    other => panic!("{other:?}"),
  }
}

#[test]
fn runner_gives_a_message_that_waits_to_one_window_and_takes_it_back() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    for words in ["One", "Two", "Three"] {
      one.say(chat, &account, words).await;
    }
    let both = [("Two", after_it()), ("Three", after_it())];
    until_rows(&mut one, chat, &both).await;
    let two = number(&one, chat, "Two");
    let (first, second) = tokio::join!(take_out(&one, chat, two), take_out(&other, chat, two));
    let taken_out = first.xor(second).expect("one of them has it");
    assert_eq!(taken_out.message.text, "Two");
    assert_eq!(taken_out.with.account, account);
    // What the account had set is told, for that is with whom it goes back.
    assert_eq!(taken_out.with.model.as_deref(), Some("scripted"));
    until_rows(&mut other, chat, &both[1..]).await;

    let empty = Ask::PutBack {
      chat,
      waiting: two,
      message: Message {
        text: " ".into(),
        images: Vec::new(),
        command: None,
        device: None,
      },
      with: taken_out.with.clone(),
      once: None,
    };
    is_a_sentence(&other.refused(empty).await);
    let back = Ask::PutBack {
      chat,
      waiting: two,
      message: taken_out.message,
      with: taken_out.with,
      once: None,
    };
    other.done(back).await;
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &both).await;
    }

    let taken_out = take_out(&other, chat, two).await.unwrap();
    let back = Ask::PutBackChanged {
      chat,
      waiting: two,
      message: Message {
        text: "Two, and".into(),
        ..taken_out.message
      },
      with: taken_out.with,
      once: None,
    };
    other.done(back).await;
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &[("Two, and", after_it()), ("Three", after_it())]).await;
    }

    take_out(&other, chat, two).await.unwrap();
    let mut changed = say(chat, &account, "Two, but");
    if let Ask::Say { place, .. } = &mut changed {
      *place = Some(two);
    }
    other.done(changed).await;
    for screen in [&mut one, &mut other] {
      until_rows(screen, chat, &[("Two, but", after_it()), ("Three", after_it())]).await;
    }
    until(|| desk.prompts() == ["One"]).await;
    one.done(Ask::Stop(chat)).await;
  });
  assert_eq!(desk.prompts(), ["One"]);
}

#[test]
fn runner_says_that_the_agent_has_a_message_that_a_window_asks_back_too_late() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Two").await;
    until_rows(&mut one, chat, &[("Two", after_it())]).await;
    let two = number(&one, chat, "Two");
    desk.ends(1);
    until_rows(&mut one, chat, &[]).await;
    let asked = |waiting| Ask::TakeOut { chat, waiting };
    assert_eq!(one.ask(asked(two)).await, Ok(Reply::AgentHasIt));
    assert_eq!(one.ask(asked(4711)).await, Ok(Reply::TookOut(None)));
    one.done(Ask::Stop(chat)).await;
  });
}

#[test]
fn runner_that_comes_next_has_what_waits_and_sends_nothing() {
  let folder = tempfile::tempdir().unwrap();
  let desk = Desk::new();
  let mut at = (0, String::new());
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Two").await;
    until_rows(&mut one, chat, &[("Two", after_it())]).await;
    at = (chat, account);
  });
  let (chat, account) = at;
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let mut one = Screen::following(near).await;
    one.open(chat).await;
    until_rows(&mut one, chat, &[("Two", NOT_SENT)]).await;
    assert!(!near.work.works());
    desk.ends(1);
    one.say(chat, &account, "Three").await;
    one.until_ended(chat, 2).await;
    until(|| !near.work.works()).await;
    until_rows(&mut one, chat, &[("Two", NOT_SENT)]).await;
    let two = number(&one, chat, "Two");
    desk.ends(1);
    // Two presses at once are one.
    let twice = [(); 2].map(|()| asks(&one, Ask::SendNow { chat, waiting: two }));
    for sent in twice {
      assert_eq!(sent.reply().await, Ok::<_, Refusal>(Reply::Done));
    }
    one.until_ended(chat, 3).await;
    assert_eq!(said(&one, chat), ["One", "Three", "Two"]);
    until_rows(&mut one, chat, &[]).await;
  });
}

#[test]
fn runner_holds_back_what_waits_behind_one_in_a_box_until_its_window_lets_go_or_is_gone() {
  for how in ["lets go", "is gone", "puts it back", "sends it changed"] {
    let desk = Desk::new();
    near(Arc::new(Seats(desk.clone())), async |near| {
      let Set {
        mut one, chat, account, ..
      } = set(near).await;
      let other = Screen::following(near).await;
      for words in ["One", "Two", "Three", "Four"] {
        one.say(chat, &account, words).await;
      }
      until_rows(
        &mut one,
        chat,
        &["Two", "Three", "Four"].map(|words| (words, after_it())),
      )
      .await;
      let two = number(&one, chat, "Two");
      let taken_out = take_out(&other, chat, two).await.unwrap();
      one.done(Ask::LetGo { chat, waiting: two }).await;
      desk.ends(1);
      until_rows(&mut one, chat, &[("Three", NOT_SENT), ("Four", NOT_SENT)]).await;
      until(|| !near.work.works()).await;
      assert_eq!(desk.prompts().len(), 1, "it is in the box of the other window");

      let expected: &[&str] = match how {
        "lets go" => {
          other.done(Ask::LetGo { chat, waiting: two }).await;
          &["One", "Three", "Four"]
        }
        "is gone" => {
          drop(other);
          &["One", "Three", "Four"]
        }
        "puts it back" => {
          let back = Ask::PutBack {
            chat,
            waiting: two,
            message: taken_out.message,
            with: taken_out.with,
            once: None,
          };
          other.done(back).await;
          &["One", "Two", "Three", "Four"]
        }
        _ => {
          let mut changed = say(chat, &account, "Two, but");
          if let Ask::Say { place, .. } = &mut changed {
            *place = Some(two);
          }
          other.done(changed).await;
          &["One", "Two, but", "Three", "Four"]
        }
      };
      desk.ends(1);
      one.until_ended(chat, 2).await;
      until_rows(&mut one, chat, &[]).await;
      assert_eq!(said(&one, chat), expected, "{how}");
      assert_eq!(desk.prompts().len(), 2, "{how}");
    });
  }
}

#[test]
fn runner_puts_a_message_back_as_it_was_before_it_refuses_its_change() {
  let image = |bytes: Vec<u8>| Image {
    media_type: "image/png".into(),
    bytes: bytes.into(),
  };
  let mut png = std::io::Cursor::new(Vec::new());
  image::DynamicImage::new_rgb8(2, 1)
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
  let picture = image(png.into_inner());
  let changes = [
    ("Two, and", vec![picture.clone(); 21], "chat.too_many_pictures"),
    ("Two, and", vec![image(vec![0; 9])], "chat.picture_not_sent"),
    (" ", Vec::new(), "chat.empty_message"),
  ];
  for (text, images, why) in changes {
    let desk = Desk::new();
    near(Arc::new(Seats(desk.clone())), async |near| {
      let Set {
        mut one, chat, account, ..
      } = set(near).await;
      one.say(chat, &account, "One").await;
      let mut two = say(chat, &account, "Two");
      if let Ask::Say { message, .. } = &mut two {
        message.images = vec![picture.clone()];
      }
      one.done(two).await;
      one.say(chat, &account, "Three").await;
      let both = [("Two", after_it()), ("Three", after_it())];
      until_rows(&mut one, chat, &both).await;
      let two = number(&one, chat, "Two");
      let taken_out = take_out(&one, chat, two).await.unwrap();
      let changed = Ask::PutBackChanged {
        chat,
        waiting: two,
        message: Message {
          text: text.into(),
          images,
          command: None,
          device: None,
        },
        with: taken_out.with,
        once: None,
      };
      for _ in 0..2 {
        assert_eq!(one.refused(changed.clone()).await.told.key, why);
      }
      until_rows(&mut one, chat, &both).await;
      desk.ends(2);
      one.until_ended(chat, 2).await;
      until_rows(&mut one, chat, &[]).await;
      assert_eq!(one.refused(changed).await.told.key, why);
      until_rows(&mut one, chat, &[]).await;
      assert_eq!(said(&one, chat), ["One", "Two", "Three"]);
      let entries = &one.open[&chat].entries;
      let pictures = entries.iter().map(|entry| entry.pictures.len()).sum::<usize>();
      assert_eq!(pictures, 1, "it still has its own");
    });
  }
}

enum Breaks {
  BeforeItWasHeard,
  WhileItWaits,
  OnceItWasRead,
}

/// What the window asks over the next connection is what it asks if no answer to its change has come.
#[test]
fn runner_keeps_a_message_once_wherever_the_connection_of_its_window_breaks_off() {
  for breaks in [Breaks::OnceItWasRead, Breaks::WhileItWaits, Breaks::BeforeItWasHeard] {
    for change in ["refused", "taken", "none"] {
      for ends in [false, true] {
        breaks_off_and_asks_again(&breaks, change, ends);
      }
    }
  }
}

fn breaks_off_and_asks_again(breaks: &Breaks, change: &str, ends: bool) {
  let folder = tempfile::tempdir().unwrap();
  let desk = Desk::new();
  let mut left = None;
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Two").await;
    until_rows(&mut one, chat, &[("Two", after_it())]).await;
    let two = number(&one, chat, "Two");
    let TakenOut { message, with, .. } = take_out(&one, chat, two).await.unwrap();
    let back = Ask::PutBack {
      chat,
      waiting: two,
      message: message.clone(),
      with: with.clone(),
      once: Some(1),
    };
    let changed = |text: &str| Ask::PutBackChanged {
      chat,
      waiting: two,
      message: Message {
        text: text.into(),
        ..message
      },
      with,
      once: Some(1),
    };
    let asked = match change {
      "refused" => changed(" "),
      "taken" => changed("Two, and"),
      _ => back.clone(),
    };
    let words = if change == "taken" { "Two, and" } else { "Two" };
    if !matches!(breaks, Breaks::BeforeItWasHeard) {
      let answer = one.ask(asked.clone()).await;
      assert_eq!(answer.is_err(), change == "refused");
      until_rows(&mut one, chat, &[(words, after_it())]).await;
    }
    if matches!(breaks, Breaks::OnceItWasRead) {
      desk.ends(2);
      one.until_ended(chat, 2).await;
      until(|| !near.work.works()).await;
    }
    if !ends {
      let mut one = one.back(near).await;
      asks_again(&mut one, chat, breaks, change, [asked, back], words, after_it()).await;
      one.done(Ask::Stop(chat)).await;
      return;
    }
    one.done(Ask::Stop(chat)).await;
    left = Some((chat, asked, back, words));
  });
  if let Some((chat, asked, back, words)) = left {
    near_in(folder.path(), means(Arc::new(Seats(desk))), async |near| {
      let mut one = Screen::following(near).await;
      one.open(chat).await;
      asks_again(&mut one, chat, breaks, change, [asked, back], words, NOT_SENT).await;
    });
  }
}

async fn asks_again(
  one: &mut Screen,
  chat: ChatId,
  breaks: &Breaks,
  change: &str,
  [asked, back]: [Ask; 2],
  words: &str,
  goes: Goes,
) {
  let again = match breaks {
    Breaks::BeforeItWasHeard => Reply::Done,
    Breaks::WhileItWaits | Breaks::OnceItWasRead => Reply::WentBackBefore,
  };
  if change == "refused" {
    assert_eq!(one.refused(asked).await.told.key, "chat.empty_message");
    assert_eq!(one.ask(back).await, Ok(again));
  } else {
    assert_eq!(one.ask(asked).await, Ok(again));
  }
  match breaks {
    Breaks::OnceItWasRead => {
      until_rows(one, chat, &[]).await;
      assert_eq!(said(one, chat), ["One", words]);
    }
    Breaks::WhileItWaits | Breaks::BeforeItWasHeard => {
      until_rows(one, chat, &[(words, goes)]).await;
      assert_eq!(said(one, chat), ["One"]);
    }
  }
}

/// While the first window is cut off, another one takes the message.
#[test]
fn runner_answers_a_window_that_asks_again_whatever_another_one_has_done_with_the_message_since_then() {
  std::thread::scope(|all| {
    for how in [
      "puts it back",
      "holds it",
      "throws it away",
      "sends it",
      "it is read",
      "sends it at once",
    ] {
      all.spawn(move || {
        for change in ["refused", "taken", "none"] {
          for ends in [false, true] {
            another_takes_it(how, change, ends);
          }
        }
      });
    }
  });
}

fn another_takes_it(how: &str, change: &str, ends: bool) {
  let case = format!("{how}, {change}, {ends}");
  let folder = tempfile::tempdir().unwrap();
  let desk = Desk::new();
  let mut left = None;
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    one.say(chat, &account, "One").await;
    one.say(chat, &account, "Two").await;
    until_rows(&mut one, chat, &[("Two", after_it())]).await;
    let two = number(&one, chat, "Two");
    let TakenOut { message, with, .. } = take_out(&one, chat, two).await.unwrap();
    let back = |once| Ask::PutBack {
      chat,
      waiting: two,
      message: message.clone(),
      with: with.clone(),
      once: Some(once),
    };
    let changed = |text: &str| Ask::PutBackChanged {
      chat,
      waiting: two,
      message: Message {
        text: text.into(),
        ..message.clone()
      },
      with: with.clone(),
      once: Some(1),
    };
    let asked = match change {
      "refused" => changed(" "),
      "taken" => changed("Two, and"),
      _ => back(1),
    };
    assert_eq!(one.ask(asked.clone()).await.is_err(), change == "refused", "{case}");
    let mut before = one.open[&chat].clone();
    before.waiting = None;
    drop(one);

    if how == "sends it at once" {
      other.done(Ask::Stop(chat)).await;
      until(|| !near.work.works()).await;
    }
    assert!(take_out(&other, chat, two).await.is_some(), "{case}");
    let mut sent = say(chat, &account, "Two, but");
    if let Ask::Say { place, .. } = &mut sent {
      *place = Some(two);
    }
    let rows: &[(&str, Goes)] = match how {
      "puts it back" => {
        other.done(back(2)).await;
        &[("Two", after_it())]
      }
      "throws it away" => {
        other.done(Ask::LetGo { chat, waiting: two }).await;
        &[]
      }
      "sends it" => {
        other.done(sent).await;
        &[("Two, but", after_it())]
      }
      "it is read" => {
        other.done(sent).await;
        desk.ends(1);
        &[]
      }
      "sends it at once" => {
        other.done(sent).await;
        &[]
      }
      _ => &[],
    };
    until_rows(&mut other, chat, rows).await;
    let is_read = how == "it is read" || how == "sends it at once";
    if is_read {
      other.until(|other| said(other, chat) == ["One", "Two, but"]).await;
    }
    if ends {
      if how != "holds it" {
        other.done(Ask::Stop(chat)).await;
        let rows: Vec<_> = rows.iter().map(|(words, _)| (*words, NOT_SENT)).collect();
        until_rows(&mut other, chat, &rows).await;
        left = Some((chat, two, asked, back(1), rows, is_read));
      }
      return;
    }
    let mut one = Screen::following(near).await;
    one.look_at(chat, before).await;
    until_rows(&mut one, chat, rows).await;
    let knows = one.open[&chat].entered.iter().any(|(waited_as, _)| *waited_as == two);
    assert_eq!(knows, is_read, "{case}");
    changes_nothing(&mut one, chat, change, [asked, back(1)], rows, &case).await;
    other.done(Ask::Stop(chat)).await;
  });
  if let Some((chat, two, asked, back, rows, is_read)) = left {
    near_in(folder.path(), means(Arc::new(Seats(desk))), async |near| {
      let mut one = Screen::following(near).await;
      one.open(chat).await;
      until_rows(&mut one, chat, &rows).await;
      let knows = one.open[&chat].entered.iter().any(|(waited_as, _)| *waited_as == two);
      assert_eq!(knows, is_read, "{case}");
      changes_nothing(&mut one, chat, change, [asked, back], &rows, &case).await;
    });
  }
}

async fn changes_nothing(
  one: &mut Screen,
  chat: ChatId,
  change: &str,
  [asked, back]: [Ask; 2],
  rows: &[(&str, Goes)],
  case: &str,
) {
  if change == "refused" {
    assert_eq!(one.refused(asked).await.told.key, "chat.empty_message", "{case}");
  } else {
    assert_eq!(one.ask(asked).await, Ok(Reply::WentBackBefore), "{case}");
  }
  assert_eq!(one.ask(back).await, Ok(Reply::WentBackBefore), "{case}");
  one.close(chat).await;
  one.open(chat).await;
  until_rows(one, chat, rows).await;
}
