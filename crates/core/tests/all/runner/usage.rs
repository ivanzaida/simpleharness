use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use futures_util::future::BoxFuture;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::json;
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Source, Standing, Steps, Turn};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::tools::ToolCall;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::Agents;
use simpleharness_link::agent::{AccountUsage, Amount, Money, Quota, Unsaid, UsedLimit};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, Typed};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind};
use tokio::sync::{Notify, oneshot};

use super::near::{Near, near, near_in, until};
use super::screen::{Screen, is_a_sentence, soon};
use super::{means, project};

const CLAUDE: &str = "claude-code";
const CODEX: &str = "codex";
const WEEK: u64 = 7 * 24 * 60;
const A_MOMENT: Duration = Duration::from_millis(500);

type Said = Result<Option<Quota>, &'static str>;
type Work = Box<dyn FnOnce(Turn, Steps) -> BoxFuture<'static, Result<Ran, AgentError>> + Send>;

#[derive(Clone, Default)]
struct Makers(Arc<Mutex<All>>);

#[derive(Default)]
struct All {
  sources: HashMap<String, Source>,
  without_key: HashSet<String>,
  gets_helpers: HashSet<String>,
  asked: Vec<(String, Instant)>,
  waiting: Vec<(String, oneshot::Sender<Said>)>,
  running: Vec<(String, Source)>,
  most_programs: usize,
  turns: VecDeque<Work>,
  signing_in: Option<oneshot::Sender<bool>>,
}

impl Makers {
  fn all(&self) -> MutexGuard<'_, All> {
    self.0.lock().unwrap()
  }

  fn is(&self, account: &str, source: Source) {
    self.all().sources.insert(account.into(), source);
  }

  fn asked(&self, account: &str) -> usize {
    let all = self.all();
    all.asked.iter().filter(|(asked, _)| asked == account).count()
  }

  fn waited_before_the_last_ask(&self, account: &str) -> bool {
    let all = self.all();
    let asked = all.asked.iter().filter(|(asked, _)| asked == account);
    let asked: Vec<_> = asked.map(|(_, at)| *at).collect();
    let [.., before, last] = asked[..] else {
      panic!("{:?}", all.asked)
    };
    // Each was asked a little before it is seen here.
    last - before > A_MOMENT / 2
  }

  fn is_waiting(&self, account: &str) -> bool {
    self.all().waiting.iter().any(|(waiting, _)| waiting == account)
  }

  async fn answers(&self, account: &str, said: Said) {
    until(|| self.is_waiting(account)).await;
    let mut all = self.all();
    let at = all.waiting.iter().position(|(waiting, _)| waiting == account);
    all.waiting.remove(at.unwrap()).1.send(said).unwrap();
  }

  fn turn<F>(&self, does: impl FnOnce(Turn, Steps) -> F + Send + 'static)
  where
    F: Future<Output = ()> + Send + 'static,
  {
    let work: Work = Box::new(|turn, steps| {
      let does = does(turn, steps);
      Box::pin(async {
        does.await;
        Ok(Ran::default())
      })
    });
    self.all().turns.push_back(work);
  }

  async fn signs_in(&self, well: bool) {
    until(|| self.all().signing_in.is_some()).await;
    self.all().signing_in.take().unwrap().send(well).unwrap();
  }
}

impl Agents for Makers {
  fn agent<'a>(
    &'a self,
    _settings: &'a SettingsStore,
    account: &'a str,
    _browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let gone = SettingsError::KeyGone {
      agent: "Scripted".into(),
      account: "Main".into(),
    };
    let made = match self.all().without_key.contains(account) {
      true => Err(gone),
      false => Ok(Arc::new(Maker {
        account: account.into(),
        makers: self.clone(),
      }) as Arc<dyn Agent>),
    };
    Box::pin(async { made })
  }
}

struct Maker {
  account: String,
  makers: Makers,
}

struct Running<'a>(&'a Maker);

impl Drop for Running<'_> {
  fn drop(&mut self) {
    let mut all = self.0.makers.all();
    let at = all.running.iter().position(|(account, _)| *account == self.0.account);
    all.running.remove(at.unwrap());
    all.waiting.retain(|(_, answer)| !answer.is_closed());
  }
}

impl Agent for Maker {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    match self.makers.all().turns.pop_front() {
      Some(work) => work(turn, steps),
      None => Box::pin(async { Ok(Ran::default()) }),
    }
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    let gets_helpers = self.makers.all().gets_helpers.contains(&self.account);
    assert!(gets_helpers, "nobody was to ask who is signed in");
    Box::pin(async { Ok(Standing::default()) })
  }

  fn source_of_usage(&self) -> Source {
    let all = self.makers.all();
    all.sources.get(&self.account).copied().unwrap_or(Source::Program)
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(async {
      let (answer, answered) = oneshot::channel();
      let source = self.source_of_usage();
      let _running = {
        let mut all = self.makers.all();
        all.running.push((self.account.clone(), source));
        let programs = all.running.iter().filter(|(_, source)| *source == Source::Program);
        all.most_programs = programs.count().max(all.most_programs);
        all.asked.push((self.account.clone(), Instant::now()));
        all.waiting.push((self.account.clone(), answer));
        Running(self)
      };
      let said = answered.await.expect("the test has come to its end");
      assert_ne!(said, Err("breaks"));
      said.map_err(|why| AgentError::Failed(Told::said(why)))
    })
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async {
      let (done, signed_in) = oneshot::channel();
      self.makers.all().signing_in = Some(done);
      match signed_in.await.unwrap() {
        true => Ok(()),
        false => Err(AgentError::Failed(Told::said("Nobody was signed in."))),
      }
    })
  }
}

fn week(percent: u8) -> UsedLimit {
  UsedLimit {
    length_in_minutes: Some(WEEK),
    model: None,
    percent,
    resets: None,
  }
}

fn used(percent: u8) -> Said {
  Ok(Some(Quota {
    limits: vec![week(percent)],
    ..Quota::default()
  }))
}

fn usage(account: &str, again: bool) -> Ask {
  let account = account.into();
  Ask::Usage { account, again }
}

fn of<'a>(screen: &'a Screen, account: &str) -> Option<&'a AccountUsage> {
  let all = screen.usage.as_ref()?;
  all.iter().find(|usage| usage.account == account)
}

fn is_asked(screen: &Screen, account: &str) -> bool {
  of(screen, account).is_some_and(|usage| usage.is_asked)
}

fn percent(screen: &Screen, account: &str) -> Option<u8> {
  let said = of(screen, account)?.said.as_ref()?;
  Some(said.quota.limits[0].percent)
}

async fn learns(screen: &mut Screen, makers: &Makers, account: &str, share: u8) {
  screen.done(usage(account, false)).await;
  makers.answers(account, used(share)).await;
  screen.until(|screen| percent(screen, account) == Some(share)).await;
}

async fn takes_a_turn(near: &Near, screen: &mut Screen, account: &str) {
  let chat = begins_a_turn(near, screen, account).await;
  screen.until_ended(chat, 1).await;
}

async fn begins_a_turn(near: &Near, screen: &mut Screen, account: &str) -> u64 {
  let project = screen.add_project(&project(&near.folder)).await;
  let chat = screen.begin(&project, None).await;
  screen.open(chat).await;
  screen.say(chat, account, "Go.").await;
  chat
}

fn new_key(account: &str) -> Change {
  Change::AccountKey {
    account: account.into(),
    key: Some(Typed::new("another-key")),
  }
}

#[test]
fn runner_tells_every_window_how_much_of_an_account_is_used() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    let mut other = Screen::following(near).await;
    assert_eq!(screen.usage, Some(Vec::new()));

    let before = SystemTime::now();
    screen.done(usage(CODEX, false)).await;
    other.done(usage(CODEX, true)).await;
    for screen in [&mut screen, &mut other] {
      screen.until(|screen| is_asked(screen, CODEX)).await;
    }
    makers.answers(CODEX, used(61)).await;
    for screen in [&mut screen, &mut other] {
      screen.until(|screen| percent(screen, CODEX) == Some(61)).await;
    }
    let said = of(&screen, CODEX).unwrap().said.as_ref().unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(said.at);
    assert!(at + Duration::from_secs(1) > before && at <= SystemTime::now());

    assert!(!is_asked(&screen, CODEX));

    screen.done(usage(CODEX, false)).await;
    learns(&mut screen, &makers, CLAUDE, 46).await;
    let asked = (makers.asked(CODEX), makers.asked(CLAUDE));
    assert_eq!(asked, (1, 1), "an answer from before will do");

    let accounts = &screen.settings.as_ref().unwrap().accounts;
    let accounts: Vec<_> = accounts.iter().map(|account| &account.id).collect();
    let told: Vec<_> = screen.usage.iter().flatten().map(|usage| &usage.account).collect();
    assert_eq!(told, accounts);
    assert_eq!(Screen::following(near).await.usage, screen.usage);

    let refusal = screen.refused(usage("nobody", true)).await;
    is_a_sentence(&refusal);
  });
}

#[test]
fn runner_runs_two_programs_at_a_time_for_usage() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    let mut programs = Vec::new();
    for name in ["One", "Two", "Three", "Four", "Five"] {
      programs.push(screen.add_account(name, "http://127.0.0.1:9").await);
    }
    let api = screen.add_account("Six", "http://127.0.0.1:9").await;
    makers.is(&api, Source::Server);
    for account in &programs {
      screen.done(usage(account, false)).await;
    }
    screen
      .until(|screen| programs.iter().all(|account| is_asked(screen, account)))
      .await;
    until(|| makers.all().running.len() == 2).await;
    learns(&mut screen, &makers, &api, 1).await;

    for _ in &programs {
      until(|| !makers.all().waiting.is_empty()).await;
      let (_, next) = makers.all().waiting.remove(0);
      next.send(used(7)).unwrap();
    }
    screen
      .until(|screen| programs.iter().all(|account| percent(screen, account) == Some(7)))
      .await;
    assert_eq!(makers.all().most_programs, 2);
  });
}

#[test]
fn runner_says_why_the_usage_of_an_account_is_not_known() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    let failed = |kind, why: &str| {
      let told = Told::said(why);
      Some(Unsaid::Failed(Failure { kind, told }))
    };
    let fault = "The agent stopped because of a fault in simpleharness.";
    for (account, said, unsaid) in [
      (CODEX, Ok(None), Some(Unsaid::Never)),
      (
        CLAUDE,
        Err("It did not answer"),
        failed(FailureKind::Other, "It did not answer."),
      ),
      ("One", Err("breaks"), failed(FailureKind::Other, fault)),
    ] {
      let account = match account {
        "One" => screen.add_account(account, "http://127.0.0.1:9").await,
        account => account.to_owned(),
      };
      screen.done(usage(&account, false)).await;
      makers.answers(&account, said).await;
      screen
        .until(|screen| of(screen, &account).is_some_and(|usage| !usage.is_asked))
        .await;
      let usage = of(&screen, &account).unwrap();
      let sentence = |unsaid: &Option<Unsaid>| match unsaid {
        Some(Unsaid::Failed(Failure { kind, told })) => Some((kind.clone(), told.sentence.clone())),
        _ => None,
      };
      assert_eq!(sentence(&usage.unsaid), sentence(&unsaid));
      assert_eq!(usage.unsaid == Some(Unsaid::Never), unsaid == Some(Unsaid::Never));
      assert_eq!(usage.said, None);
    }

    let silent = screen.add_account("Two", "http://127.0.0.1:9").await;
    makers.is(&silent, Source::Nobody);
    let without_key = screen.add_account("Three", "http://127.0.0.1:9").await;
    makers.all().without_key.insert(without_key.clone());
    for account in [&silent, &without_key] {
      screen.done(usage(account, false)).await;
      screen.until(|screen| of(screen, account).is_some()).await;
      assert!(!is_asked(&screen, account));
      assert_eq!(makers.asked(account), 0);
    }
    assert_eq!(of(&screen, &silent).unwrap().unsaid, Some(Unsaid::Never));
    let Some(Unsaid::Failed(failure)) = &of(&screen, &without_key).unwrap().unsaid else {
      panic!("{:?}", screen.usage)
    };
    assert_eq!(failure.kind, FailureKind::KeyRefused);
  });
}

#[test]
fn runner_asks_after_a_turn_how_much_is_used() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    makers.all().gets_helpers.insert(CLAUDE.into());
    makers.turn(async |turn, _| {
      let call = ToolCall {
        id: "call_1".into(),
        tool: "delegate".into(),
        arguments: json!({"agent": "Claude Code", "task": "Do it."}),
      };
      turn.tools.call("Codex", call).await;
    });
    takes_a_turn(near, &mut screen, CODEX).await;
    for account in [CODEX, CLAUDE] {
      makers.answers(account, used(12)).await;
      screen.until(|screen| percent(screen, account) == Some(12)).await;
    }

    let api = screen.add_account("Main", "http://127.0.0.1:9").await;
    let (begins, begun) = oneshot::channel();
    makers.turn(async |_, _| {
      begins.send(()).unwrap();
      std::future::pending().await
    });
    let chat = begins_a_turn(near, &mut screen, &api).await;
    // One that is stopped before it was with the agent has used nothing.
    begun.await.unwrap();
    screen.done(Ask::Stop(chat)).await;
    screen.until_ended(chat, 1).await;
    makers.answers(&api, used(13)).await;
    screen.until(|screen| percent(screen, &api) == Some(13)).await;
    assert_eq!(makers.all().asked.len(), 3);
  });
}

fn key_may_spend(dollars: i64) -> Quota {
  let money = Money {
    currency: "USD".into(),
    left: Amount(dollars * 1_000_000),
    paid_in: None,
    given: None,
  };
  Quota {
    money: vec![money],
    ..Quota::default()
  }
}

fn account_has(dollars: i64) -> Quota {
  Quota {
    account_can_pay: dollars > 0,
    ..key_may_spend(dollars)
  }
}

#[test]
fn runner_takes_a_limit_back_once_the_account_says_that_it_has_money() {
  let makers = Makers::default();
  near_that_asks_again_after(Duration::ZERO, &makers, async |near| {
    let mut screen = Screen::following(near).await;
    let api = screen.add_account("Main", "http://127.0.0.1:9").await;
    makers.is(&api, Source::Server);
    let fails = |error| {
      makers
        .all()
        .turns
        .push_back(Box::new(|_, _| Box::pin(async { Err(error) })))
    };
    let agent = || "Main".to_owned();
    let limits = |screen: &Screen| screen.limits.as_ref().unwrap().len();

    fails(AgentError::OutOfMoney { agent: agent() });
    takes_a_turn(near, &mut screen, &api).await;
    let said = |screen: &Screen| Some(of(screen, &api)?.said.as_ref()?.quota.clone());
    for still_nothing in [key_may_spend(10), account_has(0)] {
      makers.answers(&api, Ok(Some(still_nothing.clone()))).await;
      screen
        .until(|screen| said(screen).as_ref() == Some(&still_nothing))
        .await;
      assert_eq!(limits(&Screen::following(near).await), 1, "{still_nothing:?}");
      screen.done(usage(&api, true)).await;
    }
    makers.answers(&api, Ok(Some(account_has(20)))).await;
    screen.until(|screen| limits(screen) == 0).await;

    fails(AgentError::AtLimit {
      agent: agent(),
      model: None,
      until: Some(SystemTime::now() + Duration::from_secs(60 * 60)),
    });
    takes_a_turn(near, &mut screen, &api).await;
    makers.answers(&api, Ok(Some(account_has(19)))).await;
    screen.until(|screen| said(screen) == Some(account_has(19))).await;
    assert_eq!(
      limits(&Screen::following(near).await),
      1,
      "it was not the money that was missing"
    );
  });
}

#[test]
fn runner_asks_after_a_turn_only_if_a_window_wants_to_hear_it() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut not_following = Screen::new(near).await;
    takes_a_turn(near, &mut not_following, CODEX).await;
    let mut screen = Screen::following(near).await;
    takes_a_turn(near, &mut screen, CLAUDE).await;
    makers.answers(CLAUDE, used(1)).await;
    assert_eq!((makers.asked(CODEX), makers.asked(CLAUDE)), (0, 1));
  });
}

fn near_that_asks_again_after_a_moment(makers: &Makers, test: impl AsyncFnOnce(&Near)) {
  near_that_asks_again_after(A_MOMENT, makers, test);
}

fn near_that_asks_again_after(usage_not_twice_within: Duration, makers: &Makers, test: impl AsyncFnOnce(&Near)) {
  let folder = tempfile::tempdir().unwrap();
  let means = Means {
    usage_not_twice_within,
    ..means(Arc::new(makers.clone()))
  };
  near_in(folder.path(), means, test);
}

#[test]
fn runner_waits_after_a_turn_until_it_may_ask_again() {
  let makers = Makers::default();
  near_that_asks_again_after_a_moment(&makers, async |near| {
    let mut screen = Screen::following(near).await;
    learns(&mut screen, &makers, CLAUDE, 46).await;
    takes_a_turn(near, &mut screen, CLAUDE).await;
    makers.answers(CLAUDE, used(47)).await;
    screen.until(|screen| percent(screen, CLAUDE) == Some(47)).await;
    assert!(makers.waited_before_the_last_ask(CLAUDE));
    assert_eq!(makers.asked(CLAUDE), 2);
  });
}

#[test]
fn runner_hears_from_a_turn_how_much_of_one_limit_is_used() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    learns(&mut screen, &makers, CLAUDE, 46).await;
    let said_at = |screen: &Screen| of(screen, CLAUDE).unwrap().said.as_ref().unwrap().at;
    let before = said_at(&screen);
    makers.turn(async |_, steps| steps.renew(week(58)));
    takes_a_turn(near, &mut screen, CLAUDE).await;
    screen.until(|screen| percent(screen, CLAUDE) == Some(58)).await;
    assert_eq!(said_at(&screen), before);

    let (begins, begun) = oneshot::channel();
    let go_on = Arc::new(Notify::new());
    let waits = go_on.clone();
    makers.turn(async move |_, steps| {
      begins.send(()).unwrap();
      waits.notified().await;
      steps.renew(week(99));
    });
    let old = begins_a_turn(near, &mut screen, CLAUDE).await;
    // An agent that begins only after the sign-in works with the new account.
    soon(begun).await.unwrap();
    let (signed_in, ()) = tokio::join!(screen.ask(Ask::SignIn(CLAUDE.into())), makers.signs_in(true));
    signed_in.unwrap();
    learns(&mut screen, &makers, CLAUDE, 5).await;
    go_on.notify_one();
    screen.until_ended(old, 1).await;
    let now = Screen::following(near).await;
    assert_eq!(percent(&now, CLAUDE), Some(5), "that was the account of before");
  });
}

#[test]
fn runner_shows_one_share_for_what_a_turn_and_the_account_round_in_two_ways() {
  let makers = Makers::default();
  near_that_asks_again_after_a_moment(&makers, async |near| {
    let mut screen = Screen::following(near).await;
    let of_this_week = |percent| UsedLimit {
      resets: Some(4_000_000_000_000),
      ..week(percent)
    };
    let used = |percent| {
      Ok(Some(Quota {
        limits: vec![of_this_week(percent)],
        ..Quota::default()
      }))
    };
    screen.done(usage(CLAUDE, false)).await;
    makers.answers(CLAUDE, used(82)).await;
    screen.until(|screen| percent(screen, CLAUDE) == Some(82)).await;
    for _ in 0..2 {
      makers.turn(async move |_, steps| steps.renew(of_this_week(83)));
      takes_a_turn(near, &mut screen, CLAUDE).await;
      screen.until(|screen| is_asked(screen, CLAUDE)).await;
      assert_eq!(percent(&screen, CLAUDE), Some(83));
      makers.answers(CLAUDE, used(82)).await;
      screen.until(|screen| !is_asked(screen, CLAUDE)).await;
      assert_eq!(percent(&screen, CLAUDE), Some(83));
    }
  });
}

#[test]
fn runner_ends_what_asks_for_an_account_that_goes() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    let api = screen.add_account("Main", "http://127.0.0.1:9").await;
    screen.done(usage(&api, false)).await;
    until(|| makers.is_waiting(&api)).await;
    screen.change(Change::RemoveAccount(api.clone())).await;
    assert_eq!(makers.all().running, []);
    screen.until(|screen| screen.usage == Some(Vec::new())).await;
    assert_eq!(makers.asked(&api), 1);

    screen.done(usage(CODEX, false)).await;
    until(|| makers.is_waiting(CODEX)).await;
    near.work.close().await;
    assert_eq!(makers.all().running, []);
    screen.done(usage(CLAUDE, true)).await;
    assert_eq!(makers.asked(CLAUDE), 0);
  });
}

#[test]
fn runner_knows_nothing_of_an_account_with_another_key() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    let mut accounts = Vec::new();
    for name in ["One", "Two"] {
      let account = screen.add_account(name, "http://127.0.0.1:9").await;
      makers.is(&account, Source::Server);
      accounts.push(account);
    }
    let [known, asked] = &accounts[..] else { panic!() };
    learns(&mut screen, &makers, known, 46).await;
    screen.change(new_key(known)).await;
    screen.until(|screen| of(screen, known).is_none()).await;
    learns(&mut screen, &makers, known, 5).await;

    screen.done(usage(asked, false)).await;
    until(|| makers.is_waiting(asked)).await;
    screen.change(new_key(asked)).await;
    until(|| makers.asked(asked) == 2).await;
    makers.answers(asked, used(6)).await;
    screen.until(|screen| percent(screen, asked) == Some(6)).await;
    assert_eq!((makers.asked(known), makers.all().running.len()), (2, 0));
  });
}

#[test]
fn runner_does_not_ask_while_somebody_signs_in() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let mut screen = Screen::following(near).await;
    learns(&mut screen, &makers, CODEX, 61).await;
    let (refused, ()) = tokio::join!(screen.ask(Ask::SignIn(CODEX.into())), makers.signs_in(false));
    refused.unwrap_err();
    let mut other = Screen::following(near).await;
    assert_eq!(percent(&other, CODEX), Some(61));

    let meanwhile = async {
      until(|| makers.all().signing_in.is_some()).await;
      other.done(usage(CODEX, true)).await;
      learns(&mut other, &makers, CLAUDE, 1).await;
      assert_eq!(makers.asked(CODEX), 1);
      makers.signs_in(true).await;
    };
    let (signed_in, ()) = tokio::join!(screen.ask(Ask::SignIn(CODEX.into())), meanwhile);
    signed_in.unwrap();
    screen.until(|screen| is_asked(screen, CODEX)).await;
    assert_eq!(of(&screen, CODEX).unwrap().said, None);
    makers.answers(CODEX, used(5)).await;
    screen.until(|screen| percent(screen, CODEX) == Some(5)).await;
  });
}

async fn begins_to_sign_in_and_fails(screen: &Screen, makers: &Makers, account: &str) {
  let (refused, ()) = tokio::join!(screen.ask(Ask::SignIn(account.into())), makers.signs_in(false));
  refused.unwrap_err();
}

#[test]
fn runner_answers_an_ask_that_was_ended_by_a_change_that_came_to_nothing() {
  let makers = Makers::default();
  near_that_asks_again_after_a_moment(&makers, async |near| {
    let mut screen = Screen::following(near).await;
    let api = screen.add_account("Main", "http://127.0.0.1:9").await;
    makers.is(&api, Source::Server);
    for (account, again) in [(CLAUDE, false), (CODEX, true), (&api, false)] {
      screen.done(usage(account, again)).await;
      until(|| makers.is_waiting(account)).await;
    }

    for account in [CLAUDE, CODEX] {
      begins_to_sign_in_and_fails(&screen, &makers, account).await;
    }
    let nothing = Change::AccountKey {
      account: api.clone(),
      key: Some(Typed::new("")),
    };
    is_a_sentence(&screen.refused(Ask::Change(nothing)).await);
    for (account, share) in [(CLAUDE, 46), (CODEX, 61), (&api, 7)] {
      makers.answers(account, used(share)).await;
      screen.until(|screen| percent(screen, account) == Some(share)).await;
      assert!(makers.waited_before_the_last_ask(account), "{account}");
    }
  });
}

#[test]
fn runner_says_that_it_asks_while_it_waits_to_ask_again() {
  let makers = Makers::default();
  near(Arc::new(makers.clone()), async |near| {
    let screen = Screen::following(near).await;
    screen.done(usage(CLAUDE, false)).await;
    until(|| makers.is_waiting(CLAUDE)).await;
    begins_to_sign_in_and_fails(&screen, &makers, CLAUDE).await;
    let mut other = Screen::following(near).await;
    other.until(|screen| is_asked(screen, CLAUDE)).await;
    assert_eq!((makers.asked(CLAUDE), makers.all().running.len()), (1, 0));
  });
}

fn saved(near: &Near) -> String {
  let database = near.data().join("simpleharness.db");
  let database = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
  let find = "SELECT value FROM remembered WHERE name = 'usage'";
  let found = database.query_row(find, [], |row| row.get(0)).optional();
  found.unwrap().unwrap_or_default()
}

#[test]
fn runner_knows_after_a_new_start_how_much_was_used() {
  let folder = tempfile::tempdir().unwrap();
  let makers = Makers::default();
  let agents = || means(Arc::new(makers.clone()));
  let (mut before, mut api) = (None, String::new());
  near_in(folder.path(), agents(), async |near| {
    let mut screen = Screen::following(near).await;
    api = screen.add_account("Main", "http://127.0.0.1:9").await;
    for (account, share) in [(CODEX, 61), (CLAUDE, 46), (&api, 7)] {
      learns(&mut screen, &makers, account, share).await;
    }
    until(|| saved(near).contains(&api)).await;
    before = screen.usage;
  });
  near_in(folder.path(), agents(), async |near| {
    let mut screen = Screen::following(near).await;
    assert_eq!(screen.usage, before);
    let said = of(&screen, CODEX).unwrap().said.clone();
    learns_nothing_new(&mut screen, &makers, CODEX).await;
    assert_eq!(of(&screen, CODEX).unwrap().said, said);

    screen.change(Change::RemoveAccount(api.clone())).await;
    let (signed_in, ()) = tokio::join!(screen.ask(Ask::SignIn(CLAUDE.into())), makers.signs_in(true));
    signed_in.unwrap();
    before.as_mut().unwrap().retain(|usage| usage.account == CODEX);
  });
  near_in(folder.path(), agents(), async |near| {
    let mut screen = Screen::following(near).await;
    assert_eq!(screen.usage, before, "why it was not said then is of no use any more");
    let saved = saved(near);
    assert!(!saved.contains(&api) && !saved.contains(CLAUDE), "{saved}");
    screen.done(usage(CODEX, false)).await;
    learns(&mut screen, &makers, CLAUDE, 5).await;
    assert_eq!(makers.asked(CODEX), 2, "what was said before the start is not old yet");
  });
}

async fn learns_nothing_new(screen: &mut Screen, makers: &Makers, account: &str) {
  screen.done(usage(account, true)).await;
  makers.answers(account, Err("It did not answer")).await;
  screen
    .until(|screen| of(screen, account).is_some_and(|usage| usage.unsaid.is_some()))
    .await;
}
