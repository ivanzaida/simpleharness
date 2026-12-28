use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use serde_json::json;
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Standing, Steps, Turn};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::tools::ToolCall;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::messages::Ask;
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, Theme};
use simpleharness_link::turn::{Ended, FailureKind};
use simpleharness_link::woken::Held;
use tokio::sync::watch;

use super::near::{near, near_in, until};
use super::screen::{Screen, is_a_sentence, with};
use super::{means, project};
use crate::support::model::Say;

fn starts(command: &str) -> Say {
  Say::call("run_command", json!({"command": command, "run_in_background": true}))
}

fn woken(screen: &Screen, chat: ChatId) -> usize {
  let entries = screen.open[&chat].entries.iter();
  entries.filter(|entry| matches!(entry.what, What::Woken(_))).count()
}

#[test]
fn runner_stays_until_an_agent_has_heard_of_its_task_though_no_window_is_there() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      starts("sleep 2; echo done"),
      Say::text("I wait for it."),
      Say::text("It is done."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Start it.").await;
    screen.until_ended(chat, 1).await;
    drop(screen);
    // It would end at the first moment in which nothing works.
    until(|| !near.work.works()).await;
    let mut screen = Screen::following(near).await;
    screen.open(chat).await;
    screen.until_ended(chat, 2).await;
    assert_eq!(woken(&screen, chat), 1);
    assert_eq!(screen.open[&chat].ends(), [Ended::Done, Ended::Done]);
    let asked = model.asked().pop().unwrap();
    let last = asked.body["messages"].as_array().unwrap().last().unwrap().to_string();
    assert!(
      last.contains("Background task 1, `sleep 2; echo done`, has ended"),
      "{last}"
    );
  });
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
  Good,
  SignedOut,
  Silent,
}

struct Desk {
  is: watch::Sender<Is>,
  asked: AtomicUsize,
  prompts: Mutex<Vec<(String, String)>>,
}

struct Seats(Arc<Desk>);

struct Seated {
  desk: Arc<Desk>,
  account: String,
}

impl Agents for Seats {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    account: &'a str,
    _: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let agent: Arc<dyn Agent> = Arc::new(Seated {
      desk: self.0.clone(),
      account: account.into(),
    });
    Box::pin(async { Ok(agent) })
  }
}

impl Agent for Seated {
  fn run(&self, turn: Turn, _: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let starts = turn.prompt.ends_with("Start it.");
    let given = (self.account.clone(), turn.prompt);
    self.desk.prompts.lock().unwrap().push(given);
    Box::pin(async move {
      if starts {
        let call = ToolCall {
          id: "1".into(),
          tool: "run_command".into(),
          arguments: json!({"command": "'done'", "run_in_background": true}),
        };
        let answer = turn.tools.call("Scripted", call).await;
        assert!(!answer.failed, "{}", answer.text);
      }
      Ok(Ran::default())
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    self.desk.asked.fetch_add(1, Ordering::SeqCst);
    let mut is = self.desk.is.subscribe();
    Box::pin(async move {
      let is = *is.wait_for(|is| *is != Is::Silent).await.unwrap();
      match is {
        Is::SignedOut => Err(AgentError::SignedOut {
          agent: "Scripted",
          command: "scripted login",
        }),
        _ => Ok(Standing::default()),
      }
    })
  }
}

impl Desk {
  fn new() -> Arc<Self> {
    Arc::new(Self {
      is: watch::Sender::new(Is::Good),
      asked: AtomicUsize::new(0),
      prompts: Mutex::default(),
    })
  }

  fn accounts(&self) -> Vec<String> {
    let prompts = self.prompts.lock().unwrap();
    prompts.iter().map(|(account, _)| account.clone()).collect()
  }
}

async fn until_held(screen: &mut Screen, chat: ChatId) -> (u64, Held) {
  screen
    .until(|screen| screen.open[&chat].untold.iter().any(|untold| untold.held.is_some()))
    .await;
  let untold = &screen.open[&chat].untold;
  assert_eq!(untold.len(), 1, "{untold:?}");
  (untold[0].number, untold[0].held.clone().unwrap())
}

fn tell_now(chat: ChatId, untold: u64, account: Option<&str>) -> Ask {
  Ask::TellNow {
    chat,
    untold,
    with: account.map(with),
  }
}

#[test]
fn runner_stops_the_turn_that_a_task_is_just_about_to_begin() {
  let desk = Desk::new();
  near(Arc::new(Seats(desk.clone())), async |near| {
    let mut one = Screen::following(near).await;
    let account = one.add_account("Main", "http://127.0.0.1:1").await;
    let project = one.add_project(&project(&near.folder)).await;
    for how in ["stop", "stop everything", "delete"] {
      let chat = one.begin(&project, Some(Mode::Autopilot)).await;
      one.open(chat).await;
      desk.is.send_replace(Is::Silent);
      let asked = desk.asked.load(Ordering::SeqCst);
      let turns = desk.accounts().len() + 1;
      one.say(chat, &account, "Start it.").await;
      until(|| desk.asked.load(Ordering::SeqCst) > asked).await;
      match how {
        "stop" | "stop everything" => {
          let stop = if how == "stop" { Ask::Stop(chat) } else { Ask::StopAll };
          one.done(stop).await;
          let (untold, held) = until_held(&mut one, chat).await;
          assert_eq!((held, woken(&one, chat)), (Held::UntilAWord, 0));
          desk.is.send_replace(Is::Good);
          until(|| !near.work.works()).await;
          assert_eq!(desk.accounts().len(), turns);
          one.done(Ask::KeepWorking).await;
          // Two presses at once are one.
          for _ in 0..2 {
            one.done(tell_now(chat, untold, None)).await;
          }
          one.until_ended(chat, 2).await;
          assert_eq!(woken(&one, chat), 1);
          assert!(one.open[&chat].untold.is_empty());
          assert_eq!(desk.accounts().len(), turns + 1);
        }
        _ => {
          one.done(Ask::Delete(chat)).await;
          desk.is.send_replace(Is::Good);
          until(|| !near.work.works()).await;
          assert_eq!(desk.accounts().len(), turns);
        }
      }
    }
  });
}

#[test]
fn runner_says_why_nobody_is_woken_and_tells_with_another_account() {
  let desk = Desk::new();
  let folder = tempfile::tempdir().unwrap();
  let mut at = (0, String::new(), 0, None);
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let mut one = Screen::following(near).await;
    let account = one.add_account("Main", "http://127.0.0.1:1").await;
    let other = one.add_account("Other", "http://127.0.0.1:1").await;
    let project = one.add_project(&project(&near.folder)).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    desk.is.send_replace(Is::SignedOut);
    one.say(chat, &account, "Start it.").await;
    let (untold, held) = until_held(&mut one, chat).await;
    let Held::Refused(why) = held else { panic!("{held:?}") };
    assert_eq!(why.kind, FailureKind::SignedOut);
    is_a_sentence(&why);
    let refused = one.refused(tell_now(chat, untold, None)).await;
    assert_eq!(refused, why);
    until(|| !near.work.works()).await;
    at = (chat, other, untold, Some(why));
  });
  let (chat, other, untold, why) = at;
  near_in(folder.path(), means(Arc::new(Seats(desk.clone()))), async |near| {
    let mut one = Screen::following(near).await;
    one.open(chat).await;
    let (number, held) = until_held(&mut one, chat).await;
    assert_eq!((number, held), (untold, Held::Refused(why.clone().unwrap())));
    assert!(!near.work.works());
    desk.is.send_replace(Is::Good);
    one.done(tell_now(chat, untold, Some(&other))).await;
    one.until_ended(chat, 2).await;
    assert_eq!(desk.accounts()[1..], [other]);
    // It comes behind all that was to be saved before it.
    one.change(Change::Theme(Theme::Light)).await;
    let fresh = Screen::following(near).await;
    assert_eq!(
      fresh.settings.unwrap().general.last.unwrap().account,
      desk.accounts()[0]
    );
    assert!(one.open[&chat].untold.is_empty());
  });
  let prompts = desk.prompts.lock().unwrap();
  assert!(prompts[1].1.contains("done"), "{}", prompts[1].1);
}
