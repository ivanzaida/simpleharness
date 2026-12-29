use std::mem;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use serde_json::json;
use simpleharness::desk::Desk;
use simpleharness::known::{Mend, Said, SignInTo};
use simpleharness_link::agent::{Checked, Model, Standing, Unsaid};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::server::Server;
use simpleharness_link::settings::{Account, AgentKind, Change, NewAccount, deepseek};
use simpleharness_link::turn::{Failure, FailureKind};
use url::Url;

use super::{Writes, closes, comes_back, hidden_window, is_there};
use crate::support::scene::{CLAUDE, DEEPSEEK, NORTHWIND};
use crate::support::stage::{Reach, Stage};
use crate::support::words;

fn standing_of(account: &'static str) -> impl Fn(&Ask) -> Option<()> {
  move |ask| matches!(ask, Ask::Standing(id) if id == account).then_some(())
}

fn models_of(account: &'static str) -> impl Fn(&Ask) -> Option<()> {
  move |ask| matches!(ask, Ask::Models(id) if id == account).then_some(())
}

fn asked(stage: &Stage, account: &'static str) -> (usize, usize) {
  (
    stage.asked(standing_of(account)).len(),
    stage.asked(models_of(account)).len(),
  )
}

#[test]
fn known_asks_once_for_an_account_when_somebody_wants_to_see_it() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.settle();
  assert_eq!(asked(&stage, CLAUDE), (0, 0));
  let (one, other) = (desk.known.standing(CLAUDE), desk.known.standing(CLAUDE));
  assert_eq!(one.get_untracked(), Said::Asking);
  stage.until("both know it", || {
    matches!(one.get_untracked(), Said::Is(_)) && other.get_untracked() == one.get_untracked()
  });
  desk.known.standing(CLAUDE);
  let models = desk.known.models(CLAUDE);
  stage.until("the models are there", || matches!(models.get_untracked(), Said::Is(_)));
  desk.known.models(CLAUDE);
  stage.settle();
  assert_eq!(asked(&stage, CLAUDE), (1, 1));
}

#[test]
fn known_asks_again_for_what_was_asked_just_before_the_runner_came() {
  let stage = Arc::new(Stage::drawn());
  stage.reach(Reach::Waits);
  let desk = stage.desk();
  stage.rests();
  let ((stands, wait), (goes_on, holds)) = (mpsc::channel(), mpsc::channel());
  let comes = stage.clone();
  let held = stage.runtime().spawn(async move {
    stands.send(()).unwrap();
    holds.recv().unwrap();
    comes.reach(Reach::Works);
  });
  wait.recv().unwrap();
  // All that comes from another thread stands in one line. Behind these it is heard so late that the questions were lost that
  // the runner is there before.
  for _ in 0..20_000 {
    stage.runtime().spawn(async {});
  }
  let (standing, models) = (desk.known.standing(CLAUDE), desk.known.models(CLAUDE));
  goes_on.send(()).unwrap();
  stage.block_on(held).unwrap();
  stage.until("both are there", || {
    matches!(standing.get_untracked(), Said::Is(_)) && matches!(models.get_untracked(), Said::Is(_))
  });
  assert_eq!(asked(&stage, CLAUDE), (1, 1));
}

#[test]
fn known_asks_again_for_an_account_whose_key_or_api_has_changed() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  for account in [CLAUDE, DEEPSEEK] {
    desk.known.standing(account);
    desk.known.models(account);
  }
  let change = |change: fn(&mut Account)| {
    stage.change(|world| {
      let mut accounts = world.settings.accounts.iter_mut();
      change(accounts.find(|account| account.id == DEEPSEEK).unwrap());
    });
    stage.settle();
    asked(&stage, DEEPSEEK)
  };
  assert_eq!(change(|account| account.name = "Another".to_owned()), (1, 1));
  assert_eq!(change(|account| account.key = Some("another".to_owned())), (2, 2));
  let moved = change(|account| {
    if let AgentKind::Api { address, .. } = &mut account.agent {
      *address = Url::parse("https://example.com").unwrap();
    }
  });
  assert_eq!(moved, (3, 3));
  let sees = change(|account| {
    if let AgentKind::Api { images, .. } = &mut account.agent {
      *images = true;
    }
  });
  assert_eq!(sees, (4, 4));
  assert_eq!(asked(&stage, CLAUDE), (1, 1));
}

#[test]
fn known_asks_the_next_runner_what_the_last_one_took_along() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let models = desk.known.models(CLAUDE);
  stage.until("the models are there", || matches!(models.get_untracked(), Said::Is(_)));
  let held = stage.holds(|ask| matches!(ask, Ask::Standing(_)));
  let standing = desk.known.standing(CLAUDE);
  stage.until("it is asked", || asked(&stage, CLAUDE).0 == 1);
  comes_back(&stage, &desk, || {
    stage.crash();
    stage.until("it ends with a sentence", || {
      matches!(standing.get_untracked(), Said::Refused(refused) if refused.told.sentence.contains("has stopped"))
        || asked(&stage, CLAUDE).0 == 2
    });
  });
  held.go();
  stage.until("the next one says it", || {
    matches!(standing.get_untracked(), Said::Is(_))
  });
  assert_eq!(asked(&stage, CLAUDE), (2, 1));
}

#[test]
fn known_passes_over_an_answer_that_is_older_than_the_last_question() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let (first, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
  let older =
    stage.holds_replies(move |ask| matches!(ask, Ask::Standing(_)) && first.fetch_add(1, Ordering::Relaxed) == 0);
  stage.answers(move |ask| {
    matches!(ask, Ask::Standing(_)).then(|| {
      let name = Some(format!("Number {}", count.fetch_add(1, Ordering::Relaxed)));
      let standing = Ok(Standing {
        name,
        ..Standing::default()
      });
      Ok(Reply::Standing(Checked {
        installed: None,
        standing,
      }))
    })
  });
  let standing = desk.known.standing(CLAUDE);
  stage.until("it is asked", || asked(&stage, CLAUDE).0 == 1);
  stage.settle();
  desk.known.ask_again(CLAUDE);
  let is_last = || matches!(standing.get_untracked(), said if said.works().is_some_and(|is| is.name.as_deref() == Some("Number 1")));
  stage.until("the second one is there", is_last);
  older.go();
  stage.settle();
  assert!(is_last(), "{:?}", standing.get_untracked());
}

const FEW_MINUTES: Duration = Duration::from_secs(5 * 60);

struct Shown {
  models: Signal<Said<Arc<[Model]>>>,
  is_open: Signal<bool>,
  _keep_new: [Effect; 2],
}

impl Shown {
  fn by_two_menus(stage: &Stage, desk: &Desk) -> Self {
    let models = desk.known.models(CLAUDE);
    stage.until("the models are there", || matches!(models.get_untracked(), Said::Is(_)));
    let is_open = Signal::new(false);
    let keeps_new = || {
      let is_open = is_open.clone();
      desk.known.keeps_new(move || match is_open.get() {
        true => vec![CLAUDE.to_owned(), DEEPSEEK.to_owned()],
        false => Vec::new(),
      })
    };
    Self {
      models,
      _keep_new: [keeps_new(), keeps_new()],
      is_open,
    }
  }

  fn open_after(&self, stage: &Stage, time: Duration) {
    self.is_open.set(false);
    stage.wait(time);
    self.is_open.set(true);
    stage.settle();
  }

  fn names(&self) -> Vec<String> {
    match self.models.get_untracked() {
      Said::Is(models) => models.iter().map(|model| model.name.clone()).collect(),
      said => panic!("{said:?}"),
    }
  }
}

fn opus_is_new(stage: &Stage) {
  stage.change(|world| {
    let models = world.models.get_mut(CLAUDE).unwrap().as_mut().unwrap();
    models[0].name = "Opus 5.7".to_owned();
  });
}

fn is_signed_out() -> Refusal {
  Refusal {
    kind: FailureKind::SignedOut,
    ..crate::support::world::refusal("It is signed out.")
  }
}

#[test]
fn known_asks_for_the_models_again_when_they_are_shown_and_old() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let shown = Shown::by_two_menus(&stage, &desk);
  let before = shown.names();
  opus_is_new(&stage);
  shown.open_after(&stage, FEW_MINUTES - Duration::from_secs(1));
  assert_eq!((asked(&stage, CLAUDE), shown.names()), ((0, 1), before.clone()));

  let held = stage.holds_replies(|ask| matches!(ask, Ask::Models(_)));
  shown.open_after(&stage, Duration::from_secs(1));
  assert_eq!(asked(&stage, CLAUDE), (0, 2), "once for both menus");
  assert_eq!(asked(&stage, DEEPSEEK), (0, 0), "nobody has wanted its models before");
  assert_eq!(shown.names(), before);
  shown.open_after(&stage, Duration::from_secs(1));
  assert_eq!(asked(&stage, CLAUDE), (0, 2), "it is still about it");
  held.go();
  stage.until("the new one is there", || shown.names()[0] == "Opus 5.7");
  assert_eq!(shown.names()[1..], before[1..]);
}

#[test]
fn known_keeps_the_models_that_it_has_when_new_ones_cannot_be_read() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let shown = Shown::by_two_menus(&stage, &desk);
  let before = shown.names();
  let documented = || {
    vec![Model {
      id: "opus".to_owned(),
      name: "Opus".to_owned(),
      efforts: Vec::new(),
      context_window: None,
      limited_as: None,
      sees_pictures: None,
    }]
  };
  let answers = [
    Err(crate::support::world::refusal("No list today.")),
    Ok(Reply::DocumentedModels(documented())),
    Ok(Reply::Models(Vec::new())),
  ];
  for (times, answer) in answers.into_iter().enumerate() {
    stage.obeys();
    stage.answers(move |ask| matches!(ask, Ask::Models(_)).then(|| answer.clone()));
    shown.open_after(&stage, FEW_MINUTES);
    assert_eq!((asked(&stage, CLAUDE).1, shown.names()), (times + 2, before.clone()));
  }

  stage.answers(move |ask| matches!(ask, Ask::Models(_)).then(|| Ok(Reply::DocumentedModels(documented()))));
  desk.known.ask_again(CLAUDE);
  stage.until(
    "there is nothing better",
    || matches!(shown.models.get_untracked(), Said::Is(models) if models[..] == documented()),
  );
}

#[test]
fn known_asks_with_the_models_whether_somebody_is_still_signed_in() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let shown = Shown::by_two_menus(&stage, &desk);
  let before = shown.names();
  let standing = desk.known.standing(CLAUDE);
  let is_known = || !matches!(standing.get_untracked(), Said::Asking);
  stage.until("it is known", is_known);
  let was = standing.get_untracked();

  stage.answers(|ask| matches!(ask, Ask::Standing(_)).then(|| Err(is_signed_out())));
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Standing(_)));
  shown.open_after(&stage, FEW_MINUTES);
  assert_eq!((asked(&stage, CLAUDE), standing.get_untracked()), ((2, 2), was.clone()));
  held.go();
  stage.until("it is told", || standing.get_untracked() != was);
  assert_eq!(desk.known.mends(CLAUDE), Some(Mend::SignIn));
  assert_eq!(shown.names(), before);

  stage.obeys();
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Standing(_)));
  shown.open_after(&stage, FEW_MINUTES);
  assert_eq!(asked(&stage, CLAUDE), (3, 3));
  assert_eq!(
    desk.known.mends(CLAUDE),
    Some(Mend::SignIn),
    "until something else is known"
  );
  held.go();
  stage.until("somebody has signed in elsewhere", || standing.get_untracked() == was);
}

#[test]
fn known_asks_whether_somebody_is_signed_in_when_the_models_are_refused_for_it() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let shown = Shown::by_two_menus(&stage, &desk);
  let before = shown.names();
  stage.wait(FEW_MINUTES - Duration::from_secs(1));
  let standing = desk.known.standing(CLAUDE);
  stage.until("it is known", || matches!(standing.get_untracked(), Said::Is(_)));
  stage.answers(|ask| matches!(ask, Ask::Models(_) | Ask::Standing(_)).then(|| Err(is_signed_out())));
  shown.open_after(&stage, Duration::from_secs(1));
  stage.until("it is told", || desk.known.mends(CLAUDE) == Some(Mend::SignIn));
  assert_eq!((asked(&stage, CLAUDE), shown.names()), ((2, 2), before));
}

#[test]
fn known_asks_how_an_account_stands_when_something_else_is_refused_for_it() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let (standing, models) = (desk.known.standing(CLAUDE), desk.known.models(CLAUDE));
  let works = || standing.get_untracked().works().is_some();
  stage.until("it is known", || {
    works() && matches!(models.get_untracked(), Said::Is(_))
  });

  let refused = is_signed_out();
  stage.change(|world| {
    world.standings.insert(CLAUDE.to_owned(), Err(refused.clone()));
    world.usage_of(CLAUDE, |own| {
      let Refusal { kind, told } = refused.clone();
      own.unsaid = Some(Unsaid::Failed(Failure { kind, told }));
    });
  });
  stage.until("it is told", || desk.known.mends(CLAUDE) == Some(Mend::SignIn));
  stage.settle();
  assert_eq!(asked(&stage, CLAUDE), (2, 1));

  stage.change(|world| {
    world.models.insert(CLAUDE.to_owned(), Err(refused));
  });
  desk.known.ask_again(CLAUDE);
  stage.until("the models are refused", || {
    matches!(models.get_untracked(), Said::Refused(_))
  });
  stage.settle();
  assert_eq!(asked(&stage, CLAUDE), (3, 2));
  let there = Stage::drawn();
  let (list, standing) = there.world(|world| (world.models[CLAUDE].clone(), world.standings[CLAUDE].clone()));
  stage.change(|world| {
    world.models.insert(CLAUDE.to_owned(), list);
    world.standings.insert(CLAUDE.to_owned(), standing);
  });
  desk.known.renew_all_but(&[]);
  stage.until("somebody has signed in elsewhere", || {
    works() && matches!(models.get_untracked(), Said::Is(_))
  });
  assert_eq!(asked(&stage, CLAUDE), (4, 3));
}

#[test]
fn known_does_not_ask_for_ever_where_the_models_are_refused_though_the_account_stands_well() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.change(|world| {
    world.models.insert(DEEPSEEK.to_owned(), Err(is_signed_out()));
  });
  let (standing, models) = (desk.known.standing(DEEPSEEK), desk.known.models(DEEPSEEK));
  stage.until("both are known", || {
    standing.get_untracked() != Said::Asking && models.get_untracked() != Said::Asking
  });
  stage.settle();
  let (standings, lists) = asked(&stage, DEEPSEEK);
  assert!(standings <= 2 && lists <= 2, "{standings} and {lists}");
  assert!(standing.get_untracked().works().is_some());
  assert_eq!(desk.known.mends(DEEPSEEK), None);
}

#[test]
fn known_asks_the_next_runner_for_new_models_that_the_last_one_took_along() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let shown = Shown::by_two_menus(&stage, &desk);
  let before = shown.names();
  let standing = desk.known.standing(CLAUDE);
  stage.until("it is known", || matches!(standing.get_untracked(), Said::Is(_)));
  let held = stage.holds(|ask| matches!(ask, Ask::Models(_) | Ask::Standing(_)));
  shown.open_after(&stage, FEW_MINUTES);
  assert_eq!(asked(&stage, CLAUDE), (2, 2));
  comes_back(&stage, &desk, || stage.crash());
  assert_eq!(shown.names(), before);
  opus_is_new(&stage);
  held.go();
  stage.until("the next one says it", || {
    shown.names()[0] == "Opus 5.7" && matches!(standing.get_untracked(), Said::Is(_))
  });
  assert_eq!(asked(&stage, CLAUDE), (3, 3));
}

#[derive(Debug, PartialEq)]
enum Did {
  SignIn(SignInTo),
  Cancel(SignInTo),
}

fn did(ask: &Ask) -> Option<Did> {
  Some(match ask {
    Ask::SignIn(id) => Did::SignIn(SignInTo::Account(id.clone())),
    Ask::SignInToServer(name) => Did::SignIn(SignInTo::Server(name.clone())),
    Ask::CancelSignIn(id) => Did::Cancel(SignInTo::Account(id.clone())),
    Ask::CancelSignInToServer(name) => Did::Cancel(SignInTo::Server(name.clone())),
    _ => return None,
  })
}

#[test]
fn known_has_what_the_browser_is_waited_for_and_nothing_of_it_afterwards() {
  for to in [
    SignInTo::Account(NORTHWIND.to_owned()),
    SignInTo::Server("Figma".to_owned()),
  ] {
    let stage = Stage::drawn();
    let desk = stage.desk();
    let known = &desk.known;
    let waits = || known.signing_in().get_untracked().len();
    let begins = || {
      let shown = stage.shown().len();
      known.sign_in(to.clone());
      stage.until("the browser shows the page", || stage.shown().len() == shown + 1);
      assert_eq!(waits(), 1);
      assert_eq!(known.sign_in_of(&to).unwrap().refused, None);
    };
    known.standing(NORTHWIND);

    begins();
    known.cancel(&to);
    assert_eq!(waits(), 0);
    stage.settle();
    assert_eq!(waits(), 0);
    assert_eq!(stage.asked(did), [Did::SignIn(to.clone()), Did::Cancel(to.clone())]);

    begins();
    comes_back(&stage, &desk, || stage.crash());
    stage.settle();
    assert_eq!(waits(), 0);

    begins();
    begins();
    stage.settle();
    assert_eq!(waits(), 1, "the end of the first is not that of the second");
    stage.sign_in_fails(&to, "`Figma` did not let you in.");
    stage.until("it says so", || {
      let refused = known.sign_in_of(&to).and_then(|own| own.refused);
      refused.is_some_and(|refused| *words().told(&refused.told) == *"Figma did not let you in.")
    });
    let before = stage.asked(did).len();
    known.cancel(&to);
    stage.settle();
    assert_eq!((waits(), stage.asked(did).len()), (0, before), "nobody waits any more");

    let asked_before = asked(&stage, NORTHWIND).0;
    begins();
    stage.signs_in(&to);
    stage.until("it is over", || waits() == 0);
    stage.settle();
    let again = usize::from(matches!(to, SignInTo::Account(_)));
    assert_eq!(asked(&stage, NORTHWIND).0, asked_before + again);
  }
}

#[test]
fn known_forgets_why_a_sign_in_failed_once_another_window_has_changed_the_server() {
  type Way = fn(&mut Vec<Server>, usize);
  let ways: [(Way, bool); 5] = [
    (|servers, at| servers[at].on = false, true),
    (|servers, at| servers[at].timeout += Duration::from_secs(1), false),
    (|servers, at| servers[at].name = "Drawings".to_owned(), false),
    (|servers, at| _ = servers.remove(at), false),
    (|servers, at| servers[at].place = servers[0].place.clone(), false),
  ];
  for (number, (changes, is_kept)) in ways.into_iter().enumerate() {
    let stage = Stage::drawn();
    let desk = stage.desk();
    let known = &desk.known;
    let server = |name: &str| SignInTo::Server(name.to_owned());
    let account = SignInTo::Account(NORTHWIND.to_owned());
    for to in [server("Figma"), account.clone()] {
      known.sign_in(to.clone());
      stage.until("the browser shows the page", || !stage.shown().is_empty());
      stage.sign_in_fails(&to, "It did not let you in.");
    }
    let waits = || {
      known
        .signing_in()
        .get_untracked()
        .iter()
        .any(|own| own.refused.is_none())
    };
    stage.until("it says so", || !waits());

    stage.change(|world| {
      let servers = &mut world.settings.servers;
      let figma = servers.iter().position(|server| server.name == "Figma").unwrap();
      changes(servers, figma);
    });
    let now = stage.world(|world| world.settings.clone());
    stage.until("the window knows it", || *known.settings().get_untracked() == now);
    stage.settle();
    assert_eq!(known.sign_in_of(&server("Figma")).is_some(), is_kept, "{number}");
    assert!(known.sign_in_of(&account).is_some());
  }
}

fn new_account(name: &str) -> NewAccount {
  NewAccount {
    name: name.to_owned(),
    agent: deepseek(),
    key: None,
    model: None,
    effort: None,
  }
}

fn accounts(desk: &Desk) -> Vec<String> {
  let settings = desk.known.settings().get_untracked();
  settings.accounts.iter().map(|account| account.id.clone()).collect()
}

fn at_the_runner(stage: &Stage) -> usize {
  stage.world(|world| world.settings.accounts.len())
}

fn removed(ask: &Ask) -> Option<String> {
  match ask {
    Ask::Change(Change::RemoveAccount(id)) => Some(id.clone()),
    _ => None,
  }
}

#[test]
fn known_shows_an_account_only_once_it_is_kept() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = accounts(&desk);
  stage.settle();
  let settings = desk.known.settings().clone();
  let writes = Writes::of(move || settings.with(|_| ()));
  let trying = stage
    .block_on(desk.known.try_account(new_account("Tried")))
    .ok()
    .unwrap();
  let id = trying.account().to_owned();
  stage.settle();
  assert_eq!(at_the_runner(&stage), before.len() + 1);
  assert_eq!((accounts(&desk), writes.take()), (before.clone(), 0));
  let standing = desk.known.standing(&id);
  stage.until("it can be tried", || matches!(standing.get_untracked(), Said::Is(_)));
  trying.keep();
  assert!(accounts(&desk).contains(&id));
  assert_eq!(writes.take(), 1);

  let trying = stage
    .block_on(desk.known.try_account(new_account("Given up")))
    .ok()
    .unwrap();
  let id = trying.account().to_owned();
  drop(trying);
  stage.until("it is removed", || stage.asked(removed) == [id.clone()]);
  stage.settle();
  assert_eq!(at_the_runner(&stage), before.len() + 1);
  assert_eq!((accounts(&desk).len(), writes.take()), (before.len() + 1, 0));

  let refused = stage
    .block_on(desk.known.try_account(new_account("Tried")))
    .err()
    .unwrap();
  assert!(!refused.told.sentence.is_empty());
  stage.settle();
  assert_eq!(at_the_runner(&stage), before.len() + 1);
  stage.change(|world| world.settings.accounts[0].name = "Seen".to_owned());
  stage.until("others are told as before", || writes.take() == 1);
}

#[test]
fn known_gives_an_account_up_that_nobody_waits_for() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = at_the_runner(&stage);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Change(Change::AddAccount(_))));
  let trying = {
    let known = desk.known.clone();
    stage
      .runtime()
      .spawn(async move { known.try_account(new_account("Tried")).await.is_ok() })
  };
  stage.until("it is added", || at_the_runner(&stage) == before + 1);
  trying.abort();
  stage.settle();
  assert_eq!(accounts(&desk).len(), before);
  held.go();
  stage.until("it is removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert_eq!(accounts(&desk).len(), before);
}

#[test]
fn known_removes_what_was_tried_when_the_runner_is_there_again() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = at_the_runner(&stage);
  let trying = stage.block_on(desk.known.try_account(new_account("One"))).ok().unwrap();
  let removing = stage.holds(|ask| removed(ask).is_some());
  drop(trying);
  stage.until("it is to be removed", || stage.asked(removed).len() == 1);
  let answers = stage.holds_replies(|ask| matches!(ask, Ask::Change(Change::AddAccount(_))));
  let other = {
    let known = desk.known.clone();
    stage
      .runtime()
      .spawn(async move { known.try_account(new_account("Two")).await.map(|_| ()) })
  };
  stage.until("the other one is added", || at_the_runner(&stage) == before + 2);
  comes_back(&stage, &desk, || stage.crash());
  removing.go();
  let refused = stage.block_on(other).unwrap().unwrap_err();
  assert!(
    refused.told.sentence.contains("has stopped"),
    "{}",
    refused.told.sentence
  );
  answers.go();
  stage.until("both are removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert_eq!(accounts(&desk).len(), before);
}

#[must_use = "it looks only as long as this is kept"]
struct WasShown(Arc<AtomicBool>, #[expect(dead_code, reason = "it is only kept")] Effect);

impl WasShown {
  fn of(desk: &Desk, account: &str) -> Self {
    let (settings, account) = (desk.known.settings().clone(), account.to_owned());
    let was_shown = Arc::new(AtomicBool::new(false));
    let shown = was_shown.clone();
    let watching = Effect::new(move || {
      let is_shown = settings.with(|settings| settings.account(&account).is_some());
      shown.fetch_or(is_shown, Ordering::Relaxed);
    });
    Self(was_shown, watching)
  }

  fn get(&self) -> bool {
    self.0.load(Ordering::Relaxed)
  }
}

fn tried(stage: &Stage) -> Vec<String> {
  let remembered = stage.world(|world| world.remembered.clone()).unwrap_or_default();
  serde_json::from_value(remembered["tried"].clone()).unwrap_or_default()
}

#[test]
fn known_removes_with_the_next_start_what_the_runner_could_not_remove() {
  let stage = Stage::drawn();
  let before = at_the_runner(&stage);
  let desk = stage.desk();
  stage.refuses(|ask| removed(ask).is_some(), "The key cannot be removed.");
  let trying = stage
    .block_on(desk.known.try_account(new_account("Tried")))
    .ok()
    .unwrap();
  let id = trying.account().to_owned();
  drop(trying);
  stage.until("it was to be removed", || stage.asked(removed).len() == 1);
  stage.settle();
  assert_eq!((at_the_runner(&stage), accounts(&desk).len()), (before + 1, before));
  closes(&stage, desk);
  assert_eq!(tried(&stage), [&*id]);

  let desk = stage.desk_of(hidden_window());
  let was_shown = WasShown::of(&desk, &id);
  is_there(&stage, &desk);
  stage.until("the next one tries it too", || stage.asked(removed).len() == 2);
  stage.settle();
  assert!(!was_shown.get());
  closes(&stage, desk);
  assert_eq!(tried(&stage), [&*id]);

  stage.obeys();
  let desk = stage.desk_of(hidden_window());
  let was_shown = WasShown::of(&desk, &id);
  is_there(&stage, &desk);
  stage.until("it is removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert!(!was_shown.get());
  closes(&stage, desk);
  assert!(tried(&stage).is_empty());
}

#[test]
fn known_forgets_what_was_tried_if_another_window_has_removed_it() {
  for is_given_up_first in [true, false] {
    let stage = Stage::drawn();
    let desk = stage.desk();
    let trying = stage
      .block_on(desk.known.try_account(new_account("Tried")))
      .ok()
      .unwrap();
    let id = trying.account().to_owned();
    stage.settle();
    let held = stage.holds(|ask| removed(ask).is_some());
    let mut trying = Some(trying);
    if is_given_up_first {
      drop(trying.take());
    }
    stage.change(|world| world.settings.accounts.retain(|account| account.id != id));
    stage.settle();
    drop(trying);
    stage.until("it is to be removed", || stage.asked(removed).len() == 1);
    held.go();
    stage.settle();
    closes(&stage, desk);
    assert!(tried(&stage).is_empty(), "{is_given_up_first}");
  }
}

#[test]
fn known_forgets_what_was_tried_if_its_removal_was_never_answered() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = at_the_runner(&stage);
  let trying = stage
    .block_on(desk.known.try_account(new_account("Tried")))
    .ok()
    .unwrap();
  stage.settle();
  let answers = stage.holds_replies(|ask| removed(ask).is_some());
  drop(trying);
  stage.until("it is removed", || at_the_runner(&stage) == before);
  comes_back(&stage, &desk, || stage.crash());
  answers.go();
  stage.until("the next runner is asked", || stage.asked(removed).len() == 2);
  stage.settle();
  closes(&stage, desk);
  assert!(tried(&stage).is_empty());

  let stage = Stage::drawn();
  stage.change(|world| world.remembered = Some(json!({ "tried": ["api-gone"] })));
  let desk = stage.desk();
  stage.settle();
  closes(&stage, desk);
  assert_eq!((tried(&stage).len(), stage.asked(removed).len()), (0, 0));
}

#[test]
fn known_gives_an_account_up_if_nobody_knows_whether_it_was_added() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = accounts(&desk);
  let is_add = |ask: &Ask| matches!(ask, Ask::Change(Change::AddAccount(_)));
  stage.answers(move |ask| is_add(ask).then(|| panic!("the runner has a fault")));
  let held = stage.holds(is_add);
  let trying = {
    let known = desk.known.clone();
    stage
      .runtime()
      .spawn(async move { known.try_account(new_account("Tried")).await.map(|_| ()) })
  };
  stage.until("it is to be added", || {
    !stage.asked(|ask| is_add(ask).then_some(())).is_empty()
  });
  let account = |name: &str| Account {
    id: name.to_lowercase(),
    name: name.to_owned(),
    agent: deepseek(),
    key: None,
    model: None,
    effort: None,
  };
  let of_another_window = account("Another");
  stage.change(|world| {
    let accounts = &mut world.settings.accounts;
    accounts.extend([account("Tried"), of_another_window.clone()]);
  });
  let was_shown = WasShown::of(&desk, "tried");
  held.go();
  let refused = stage.block_on(trying).unwrap().unwrap_err();
  assert!(!refused.told.sentence.is_empty());
  stage.settle();
  stage.wait(Duration::from_secs(1));
  stage.until("it is removed", || stage.asked(removed) == ["tried"]);
  stage.settle();
  assert!(!was_shown.get());
  let now: Vec<String> = before.into_iter().chain([of_another_window.id]).collect();
  assert_eq!(accounts(&desk), now);
}

#[test]
fn known_removes_with_the_next_start_what_a_window_has_only_tried() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let before = at_the_runner(&stage);
  let trying = stage
    .block_on(desk.known.try_account(new_account("Tried")))
    .ok()
    .unwrap();
  let id = trying.account().to_owned();
  stage.settle();
  stage.wait(Duration::from_secs(1));
  stage.until("it is remembered", || {
    stage
      .world(|world| world.remembered.clone())
      .is_some_and(|value| value.to_string().contains(&id))
  });
  // A window that is killed gives nothing up.
  mem::forget(trying);
  let next = stage.desk_of(hidden_window());
  let was_shown = WasShown::of(&next, &id);
  is_there(&stage, &next);
  stage.until("it is removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert_eq!(accounts(&next).len(), before);
  assert!(!was_shown.get());
}
