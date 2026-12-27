use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::json;
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Standing, Steps, Turn, UsedUpModel};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::tools::ToolCall;
use simpleharness_core::work::room::Agents;
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::{ChatId, Message};
use simpleharness_link::messages::{Ask, Reply, With};
use simpleharness_link::settings::{Change, Typed};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Step};
use tokio::sync::Notify;

use super::near::{Near, near, near_in, until};
use super::screen::Screen;
use super::{means, project};

const CLAUDE: &str = "claude-code";
const CODEX: &str = "codex";

const HOUR: Duration = Duration::from_secs(60 * 60);

enum Does {
  EndsWell,
  EndsWellWith(&'static str),
  Fails,
  Waits(Arc<Notify>, Box<Does>),
  Meets(Met),
  HasNoMoney,
  HandsOnTo(&'static str),
}

#[derive(Default)]
struct Met {
  /// The name in the limit, and what a turn with it says that it ran with, if that is something else.
  model: Option<(&'static str, Option<&'static str>)>,
  ahead: Option<Duration>,
}

#[derive(Clone, Default)]
struct Accounts(Arc<Mutex<HashMap<String, VecDeque<Does>>>>);

struct Account {
  name: String,
  accounts: Accounts,
}

impl Accounts {
  fn next(&self, account: &str, does: Does) {
    let mut all = self.0.lock().unwrap();
    all.entry(account.into()).or_default().push_back(does);
  }

  fn are_left(&self, account: &str) -> usize {
    self.0.lock().unwrap()[account].len()
  }
}

impl Agents for Accounts {
  fn agent<'a>(
    &'a self,
    _settings: &'a SettingsStore,
    account: &'a str,
    _browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let account = Account {
      name: account.into(),
      accounts: self.clone(),
    };
    Box::pin(async { Ok(Arc::new(account) as Arc<dyn Agent>) })
  }
}

impl Account {
  fn does(&self) -> Does {
    let mut all = self.accounts.0.lock().unwrap();
    let mine = all.get_mut(&self.name).and_then(VecDeque::pop_front);
    mine.expect("nobody was to ask this account")
  }
}

impl Agent for Account {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let mut does = self.does();
    Box::pin(async move {
      if let Does::Waits(go_on, then) = does {
        steps.send(Step::Text("I begin.".into())).await;
        go_on.notified().await;
        does = *then;
      }
      match does {
        Does::EndsWell => Ok(Ran::default()),
        Does::EndsWellWith(model) => Ok(Ran {
          model: Some(model.into()),
        }),
        Does::Fails => Err(broken_off()),
        Does::Meets(met) => Err(met.into()),
        Does::HasNoMoney => Err(no_money()),
        Does::Waits(..) => panic!("it has waited already"),
        Does::HandsOnTo(agent) => {
          let call = ToolCall {
            id: "call_1".into(),
            tool: "delegate".into(),
            arguments: json!({"agent": agent, "task": "Do it."}),
          };
          let answer = turn.tools.call("Codex", call).await;
          assert!(answer.text.contains("is at its limit"), "{}", answer.text);
          Ok(Ran::default())
        }
      }
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    let mut does = self.does();
    Box::pin(async move {
      if let Does::Waits(go_on, then) = does {
        go_on.notified().await;
        does = *then;
      }
      match does {
        Does::EndsWell => Ok(Standing::default()),
        Does::Meets(met) => Err(met.into()),
        Does::HasNoMoney => Err(no_money()),
        _ => panic!("that is something for a turn"),
      }
    })
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.name == CODEX
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    let does = self.does();
    Box::pin(async move {
      match does {
        Does::EndsWell => Ok(()),
        Does::Fails => Err(broken_off()),
        _ => panic!("that is something for a turn"),
      }
    })
  }
}

fn broken_off() -> AgentError {
  AgentError::Failed(Told::said("The connection broke off."))
}

fn no_money() -> AgentError {
  AgentError::OutOfMoney {
    agent: "The agent".into(),
  }
}

impl From<Met> for AgentError {
  fn from(met: Met) -> Self {
    Self::AtLimit {
      agent: "The agent".into(),
      model: met.model.map(|(name, ran_as)| UsedUpModel {
        name: name.into(),
        ran_as: ran_as.map(Into::into),
      }),
      until: met.ahead.map(|ahead| SystemTime::now() + ahead),
    }
  }
}

fn at_limit(model: Option<(&'static str, Option<&'static str>)>, ahead: Option<Duration>) -> Does {
  Does::Meets(Met { model, ahead })
}

fn names(limits: &[Limit]) -> Vec<(&str, Option<&str>)> {
  let names = limits.iter().map(|limit| (&*limit.account, limit.model.as_deref()));
  names.collect()
}

struct Ground<'a> {
  near: &'a Near,
  accounts: &'a Accounts,
  screen: Screen,
  project: String,
}

impl<'a> Ground<'a> {
  async fn new(near: &'a Near, accounts: &'a Accounts) -> Self {
    let screen = Screen::following(near).await;
    let project = screen.add_project(&project(&near.folder)).await;
    Self {
      near,
      accounts,
      screen,
      project,
    }
  }

  async fn begins(&mut self, account: &str, model: Option<&str>, does: Does) -> ChatId {
    self.accounts.next(account, does);
    let chat = self.screen.begin(&self.project, None).await;
    self.screen.open(chat).await;
    let message = Message {
      text: "Go.".into(),
      images: Vec::new(),
      command: None,
    };
    let with = With {
      account: account.into(),
      model: model.map(Into::into),
      effort: None,
    };
    let say = Ask::Say {
      thinking_since: None,
      chat,
      message,
      with,
      place: None,
    };
    self.screen.done(say).await;
    chat
  }

  async fn turn(&mut self, account: &str, model: Option<&str>, does: Does) -> Ended {
    let chat = self.begins(account, model, does).await;
    self.screen.until_ended(chat, 1).await;
    self.screen.open[&chat].ends().remove(0)
  }

  async fn begins_and_waits(&mut self, account: &str, go_on: &Arc<Notify>, then: Does) -> ChatId {
    let waits = Does::Waits(go_on.clone(), Box::new(then));
    let chat = self.begins(account, None, waits).await;
    self
      .screen
      .until(|screen| screen.open[&chat].text() == "I begin.")
      .await;
    chat
  }

  async fn asks_for_standing(&self, account: &str, does: Does) -> bool {
    self.accounts.next(account, does);
    match self.screen.ask(Ask::Standing(account.into())).await {
      Ok(Reply::Standing(_)) => true,
      Err(refusal) if matches!(refusal.kind, FailureKind::AtLimit { .. }) => false,
      other => panic!("{other:?}"),
    }
  }

  async fn are(&mut self, expected: &[(&str, Option<&str>)]) {
    let now = Screen::following(self.near).await.limits.unwrap();
    assert_eq!(names(&now), expected);
    self.screen.until(|screen| screen.limits.as_ref() == Some(&now)).await;
  }
}

#[test]
fn runner_tells_every_window_of_a_limit_and_of_its_end() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let mut other = Screen::following(near).await;
    assert_eq!(other.limits, Some(Vec::new()));

    let before = SystemTime::now();
    let ended = ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    let Ended::Failed(failure) = ended else {
      panic!("{ended:?}")
    };
    let FailureKind::AtLimit { until: Some(until) } = failure.kind else {
      panic!("{failure:?}")
    };
    let limit = Limit {
      account: CODEX.into(),
      model: None,
      ran_as: Vec::new(),
      until: Some(until),
    };
    let since = SystemTime::UNIX_EPOCH + Duration::from_millis(until) - HOUR;
    assert!(since + Duration::from_secs(1) > before && since <= SystemTime::now());
    other
      .until(|screen| screen.limits.as_ref() == Some(&vec![limit.clone()]))
      .await;
    ground.are(&[(CODEX, None)]).await;

    ground.turn(CLAUDE, None, at_limit(None, None)).await;
    ground.are(&[(CODEX, None), (CLAUDE, None)]).await;
    assert_eq!(ground.screen.limits.as_ref().unwrap()[1].until, None);

    assert_eq!(ground.turn(CODEX, None, Does::EndsWell).await, Ended::Done);
    ground.are(&[(CLAUDE, None)]).await;
    other
      .until(|screen| {
        screen
          .limits
          .as_ref()
          .is_some_and(|limits| names(limits) == [(CLAUDE, None)])
      })
      .await;
  });
}

#[test]
fn runner_takes_a_limit_back_only_for_a_turn_that_went_well_after_it() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let go_on = Arc::new(Notify::new());
    let long = ground.begins_and_waits(CODEX, &go_on, Does::EndsWell).await;
    ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    ground.are(&[(CODEX, None)]).await;

    go_on.notify_one();
    ground.screen.until_ended(long, 1).await;
    ground.are(&[(CODEX, None)]).await;

    ground.turn(CODEX, None, Does::Fails).await;
    let stopped = ground.begins_and_waits(CODEX, &Arc::default(), Does::EndsWell).await;
    ground.screen.done(Ask::Stop(stopped)).await;
    ground.screen.until_ended(stopped, 1).await;
    ground.turn(CLAUDE, None, Does::EndsWell).await;
    ground.are(&[(CODEX, None)]).await;

    ground.turn(CODEX, None, Does::EndsWell).await;
    ground.are(&[]).await;
  });
}

#[test]
fn runner_tells_a_limit_of_one_model_from_that_of_the_account() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let opus = |ahead| at_limit(Some(("Opus", None)), Some(ahead));
    ground.turn(CLAUDE, Some("opus"), opus(HOUR)).await;
    ground.are(&[(CLAUDE, Some("Opus"))]).await;

    ground.turn(CLAUDE, Some("sonnet"), Does::EndsWellWith("Sonnet")).await;
    ground.turn(CLAUDE, Some("opus"), Does::EndsWellWith("Sonnet")).await;
    ground.turn(CLAUDE, None, Does::EndsWell).await;
    ground.are(&[(CLAUDE, Some("Opus"))]).await;

    ground.turn(CLAUDE, Some("sonnet"), at_limit(None, Some(HOUR))).await;
    ground.are(&[(CLAUDE, Some("Opus")), (CLAUDE, None)]).await;
    ground.turn(CLAUDE, Some("sonnet"), Does::EndsWellWith("Sonnet")).await;
    ground.are(&[(CLAUDE, Some("Opus"))]).await;

    let before = ground.screen.limits.clone().unwrap()[0].until;
    ground.turn(CLAUDE, None, opus(2 * HOUR)).await;
    ground.are(&[(CLAUDE, Some("Opus"))]).await;
    assert!(ground.screen.limits.as_ref().unwrap()[0].until > before);
    ground.turn(CLAUDE, Some("opus"), Does::EndsWellWith("Opus")).await;
    ground.are(&[]).await;
  });
}

#[test]
fn runner_takes_a_limit_back_for_each_model_that_has_met_it() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let of = |model| at_limit(Some(("GPT-Best", Some(model))), None);
    for well in ["gpt-6", "gpt-6-long"] {
      ground.turn(CODEX, Some("gpt-6"), of("gpt-6")).await;
      ground.turn(CODEX, None, of("gpt-6-long")).await;
      ground.turn(CODEX, Some("gpt-6"), of("gpt-6")).await;
      ground.turn(CODEX, Some("gpt-6"), Does::EndsWellWith("gpt-5")).await;
      ground.are(&[(CODEX, Some("GPT-Best"))]).await;
      assert_eq!(
        ground.screen.limits.as_ref().unwrap()[0].ran_as,
        ["gpt-6", "gpt-6-long"]
      );
      ground.turn(CODEX, None, Does::EndsWellWith(well)).await;
      ground.are(&[]).await;
    }

    let other = at_limit(Some(("GPT-5", None)), None);
    ground.turn(CODEX, Some("gpt-6"), other).await;
    ground.turn(CODEX, Some("gpt-6"), Does::EndsWellWith("gpt-6")).await;
    ground.are(&[(CODEX, Some("GPT-5"))]).await;
    ground.turn(CODEX, None, Does::EndsWellWith("gpt-5")).await;
    ground.are(&[]).await;
  });
}

#[test]
fn runner_forgets_a_limit_when_its_time_is_over() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    ground.turn(CLAUDE, None, at_limit(None, Some(HOUR))).await;
    ground
      .turn(CODEX, None, at_limit(None, Some(Duration::from_secs(3))))
      .await;
    ground
      .screen
      .until(|screen| screen.limits.as_ref().unwrap().len() == 2)
      .await;
    let until = ground.screen.limits.as_ref().unwrap()[1].until.unwrap();
    ground
      .screen
      .until(|screen| screen.limits.as_ref().unwrap().len() == 1)
      .await;
    assert!(SystemTime::now() >= SystemTime::UNIX_EPOCH + Duration::from_millis(until));
    ground.are(&[(CLAUDE, None)]).await;
  });
}

#[test]
fn runner_forgets_a_limit_with_its_account() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    ground.turn(CLAUDE, None, at_limit(None, None)).await;
    ground.are(&[(CODEX, None), (CLAUDE, None)]).await;
    ground.screen.change(Change::RemoveAccount(CODEX.into())).await;
    ground
      .screen
      .until(|screen| screen.limits.as_ref().unwrap().len() == 1)
      .await;
    ground.are(&[(CLAUDE, None)]).await;
  });
}

fn new_key(account: &str) -> Change {
  Change::AccountKey {
    account: account.into(),
    key: Some(Typed::new("another-key")),
  }
}

#[test]
fn runner_notes_no_limit_for_a_key_that_came_after_the_agent_was_made() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let api = ground.screen.add_account("Main", "http://127.0.0.1:9").await;
    let (first_ends, is_ready) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let chat = ground.begins_and_waits(&api, &first_ends, Does::EndsWell).await;
    let standing_before_the_turn = Does::Waits(is_ready.clone(), Box::new(Does::EndsWell));
    let turn = at_limit(None, None);
    accounts.next(&api, standing_before_the_turn);
    accounts.next(&api, turn);
    ground.screen.say(chat, &api, "Go on.").await;
    first_ends.notify_one();
    until(|| accounts.are_left(&api) == 1).await;
    ground.screen.change(new_key(&api)).await;
    is_ready.notify_one();
    ground.screen.until_ended(chat, 2).await;
    ground.are(&[]).await;
    ground.turn(&api, None, at_limit(None, None)).await;
    ground.are(&[(&api, None)]).await;
  });
}

#[test]
fn runner_forgets_the_limits_of_an_account_that_was_another_one() {
  let folder = tempfile::tempdir().unwrap();
  let accounts = Accounts::default();
  let agents = || means(Arc::new(accounts.clone()));
  let mut api = String::new();
  near_in(folder.path(), agents(), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    api = ground.screen.add_account("Main", "http://127.0.0.1:9").await;
    let best = Some("GPT-Best");
    ground.turn(&api, None, at_limit(None, None)).await;
    ground.turn(CLAUDE, None, at_limit(None, None)).await;
    ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    let of_one = at_limit(Some(("GPT-Best", None)), Some(HOUR));
    ground.turn(CODEX, None, of_one).await;
    let all = [(&*api, None), (CLAUDE, None), (CODEX, None), (CODEX, best)];
    ground.are(&all).await;

    ground.screen.ask(Ask::Change(new_key(CODEX))).await.unwrap_err();
    accounts.next(CODEX, Does::Fails);
    ground.screen.ask(Ask::SignIn(CODEX.into())).await.unwrap_err();
    ground.are(&all).await;

    let go_on = Arc::new(Notify::new());
    let old = ground.begins_and_waits(&api, &go_on, at_limit(None, None)).await;
    ground.screen.change(new_key(&api)).await;
    ground.are(&all[1..]).await;
    go_on.notify_one();
    ground.screen.until_ended(old, 1).await;
    ground.are(&all[1..]).await;

    accounts.next(CODEX, Does::EndsWell);
    ground.screen.done(Ask::SignIn(CODEX.into())).await;
    ground.are(&all[1..2]).await;
    ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    ground.are(&all[1..3]).await;
    ground.screen.change(Change::RemoveAccount(CODEX.into())).await;
    ground.turn(&api, None, at_limit(None, None)).await;
    ground.are(&[(CLAUDE, None), (&api, None)]).await;
    ground.screen.change(new_key(&api)).await;
  });
  near_in(folder.path(), agents(), async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(names(&screen.limits.unwrap()), [(CLAUDE, None)]);
  });
}

#[test]
fn runner_hears_of_the_limit_of_a_helper() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    accounts.next(CLAUDE, at_limit(None, Some(HOUR)));
    let ended = ground.turn(CODEX, None, Does::HandsOnTo("Claude Code")).await;
    assert_eq!(ended, Ended::Done);
    ground.are(&[(CLAUDE, None)]).await;
  });
}

#[test]
fn runner_goes_by_what_an_account_says_of_itself() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    assert!(!ground.asks_for_standing(CODEX, at_limit(None, None)).await);
    assert!(!ground.asks_for_standing(CLAUDE, at_limit(None, None)).await);
    ground.are(&[(CODEX, None), (CLAUDE, None)]).await;
    assert!(ground.asks_for_standing(CODEX, Does::EndsWell).await);
    assert!(ground.asks_for_standing(CLAUDE, Does::EndsWell).await);
    ground.are(&[(CLAUDE, None)]).await;

    ground.turn(CODEX, None, at_limit(None, Some(HOUR))).await;
    assert!(ground.asks_for_standing(CODEX, Does::EndsWell).await);
    ground.are(&[(CLAUDE, None), (CODEX, None)]).await;
  });
}

#[test]
fn runner_takes_an_account_without_money_for_one_at_its_limit() {
  let accounts = Accounts::default();
  near(Arc::new(accounts.clone()), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let ended = ground.turn(CODEX, Some("small"), Does::HasNoMoney).await;
    let failure = Failure {
      kind: FailureKind::AtLimit { until: None },
      told: told!("agent.out_of_money", agent = "The agent").whole(),
    };
    assert_eq!(ended, Ended::Failed(failure));
    ground.are(&[(CODEX, None)]).await;
    assert!(ground.asks_for_standing(CODEX, Does::EndsWell).await);
    ground.are(&[]).await;
    assert!(!ground.asks_for_standing(CODEX, Does::HasNoMoney).await);
    ground.are(&[(CODEX, None)]).await;
  });
}

fn saved(near: &Near) -> String {
  let database = near.data().join("simpleharness.db");
  let database = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  let find = "SELECT value FROM remembered WHERE name = 'limits'";
  let found = database.query_row(find, [], |row| row.get(0)).optional();
  found.unwrap().unwrap_or_default()
}

#[test]
fn runner_knows_the_limits_after_a_new_start() {
  let folder = tempfile::tempdir().unwrap();
  let accounts = Accounts::default();
  let agents = || means(Arc::new(accounts.clone()));
  let mut over = SystemTime::now();
  let mut before = Vec::new();
  near_in(folder.path(), agents(), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    let best = at_limit(Some(("GPT-Best", Some("gpt-6"))), Some(HOUR));
    ground.turn(CODEX, None, best).await;
    let short = Duration::from_secs(1);
    ground.turn(CODEX, None, at_limit(None, Some(short))).await;
    over = SystemTime::now() + short;
    until(|| saved(near).contains("GPT-Best")).await;
    ground.turn(CLAUDE, None, at_limit(None, None)).await;
    before = Screen::following(near).await.limits.unwrap();
  });
  std::thread::sleep(over.duration_since(SystemTime::now()).unwrap_or_default());
  before.retain(|limit| limit.model.is_some() || limit.account == CLAUDE);

  near_in(folder.path(), agents(), async |near| {
    let mut ground = Ground::new(near, &accounts).await;
    assert_eq!(before[0].ran_as, ["gpt-6"]);
    assert_eq!(ground.screen.limits, Some(before));
    ground.are(&[(CODEX, Some("GPT-Best")), (CLAUDE, None)]).await;
    ground.turn(CODEX, None, Does::EndsWellWith("gpt-5")).await;
    ground.are(&[(CODEX, Some("GPT-Best")), (CLAUDE, None)]).await;
    ground.turn(CODEX, None, Does::EndsWellWith("gpt-6")).await;
    ground.are(&[(CLAUDE, None)]).await;
  });
  near_in(folder.path(), agents(), async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(names(&screen.limits.unwrap()), [(CLAUDE, None)]);
  });
}
