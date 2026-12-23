use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use lurq::core::Effect;
use simpleharness::desk::Desk;
use simpleharness::known::{Said, SignInTo};
use simpleharness_link::agent::Standing;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::settings::{Account, AgentKind, Change, NewAccount, deepseek};
use url::Url;

use super::{Writes, comes_back, hidden_window, is_there};
use crate::support::scene::{CLAUDE, DEEPSEEK, NORTHWIND};
use crate::support::stage::Stage;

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
fn known_asks_again_for_an_account_with_another_key_or_address() {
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
    account.agent = AgentKind::Api {
      name: "DeepSeek".to_owned(),
      address: Url::parse("https://example.com").unwrap(),
      images: false,
    };
  });
  assert_eq!(moved, (3, 3));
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
      matches!(standing.get_untracked(), Said::Refused(refused) if refused.sentence.contains("has stopped"))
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
      Ok(Reply::Standing(Standing {
        name,
        ..Standing::default()
      }))
    })
  });
  let standing = desk.known.standing(CLAUDE);
  stage.until("it is asked", || asked(&stage, CLAUDE).0 == 1);
  stage.settle();
  desk.known.ask_again(CLAUDE);
  let is_last = || matches!(standing.get_untracked(), Said::Is(is) if is.name.as_deref() == Some("Number 1"));
  stage.until("the second one is there", is_last);
  older.go();
  stage.settle();
  assert!(is_last(), "{:?}", standing.get_untracked());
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
      refused.is_some_and(|refused| refused.sentence == "Figma did not let you in.")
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
  assert!(!refused.sentence.is_empty());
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
  assert!(refused.sentence.contains("has stopped"), "{}", refused.sentence);
  answers.go();
  stage.until("both are removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert_eq!(accounts(&desk).len(), before);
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
  let was_shown = Arc::new(AtomicBool::new(false));
  let _watching = {
    let (settings, was_shown) = (next.known.settings().clone(), was_shown.clone());
    Effect::new(move || {
      let is_shown = settings.with(|settings| settings.account(&id).is_some());
      was_shown.fetch_or(is_shown, Ordering::Relaxed);
    })
  };
  is_there(&stage, &next);
  stage.until("it is removed", || at_the_runner(&stage) == before);
  stage.settle();
  assert_eq!(accounts(&next).len(), before);
  assert!(!was_shown.load(Ordering::Relaxed));
}
