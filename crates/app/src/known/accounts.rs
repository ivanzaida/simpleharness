//! What the runner says of accounts, signing in, and accounts that are only being tried.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use lurq::core::Signal;
use simpleharness_link::agent::{Model, Standing};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::settings::{Change, NewAccount, Settings};

use crate::known::{Known, Said, SignInTo, SigningIn, Trying, lock};
use crate::signals::set;

/// What the runner has said to one question, by the id of the account that it is about.
type Answers<T> = Mutex<HashMap<String, Signal<Said<T>>>>;

#[derive(Default)]
pub struct Asked {
  standings: Answers<Standing>,
  models: Answers<Arc<[Model]>>,
  settings: Mutex<Told>,
}

/// The settings as the runner has told them, and which accounts of them are only being tried.
#[derive(Default)]
struct Told {
  settings: Settings,
  tried: BTreeSet<String>,
  /// How many are being added at this moment. The settings can have them before we know their ids.
  adding: usize,
}

pub fn told(known: &Known, settings: Settings) {
  lock(&known.0.asked.settings).settings = settings;
  publish(known);
}

fn publish(known: &Known) {
  let told = lock(&known.0.asked.settings);
  let mut settings = told.settings.clone();
  let before = known.0.settings.get_untracked();
  let is_new = |id: &str| told.adding > 0 && before.account(id).is_none();
  settings
    .accounts
    .retain(|account| !told.tried.contains(&account.id) && !is_new(&account.id));
  drop(told);
  set(&known.0.settings, Arc::new(settings));
}

pub fn standing(known: &Known, account: &str) -> Signal<Said<Standing>> {
  let mut standings = lock(&known.0.asked.standings);
  if let Some(standing) = standings.get(account) {
    return standing.clone();
  }
  let standing = Signal::new(Said::Asking);
  standings.insert(account.to_owned(), standing.clone());
  drop(standings);
  ask_standing(known, account, standing.clone());
  standing
}

fn ask_standing(known: &Known, account: &str, to: Signal<Said<Standing>>) {
  let ask = Ask::Standing(account.to_owned());
  let known = known.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    match known.ask(ask).await {
      Ok(Reply::Standing(standing)) => set(&to, Said::Is(standing)),
      Ok(_) => {}
      Err(refusal) => set(&to, Said::Refused(refusal)),
    }
  });
}

pub fn models(known: &Known, account: &str) -> Signal<Said<Arc<[Model]>>> {
  let mut models = lock(&known.0.asked.models);
  if let Some(models) = models.get(account) {
    return models.clone();
  }
  let own = Signal::new(Said::Asking);
  models.insert(account.to_owned(), own.clone());
  drop(models);
  ask_models(known, account, own.clone());
  own
}

fn ask_models(known: &Known, account: &str, to: Signal<Said<Arc<[Model]>>>) {
  let ask = Ask::Models(account.to_owned());
  let known = known.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    match known.ask(ask).await {
      Ok(Reply::Models(models)) => set(&to, Said::Is(models.into())),
      Ok(_) => {}
      Err(refusal) => set(&to, Said::Refused(refusal)),
    }
  });
}

pub fn ask_again(known: &Known, account: &str) {
  let standing = lock(&known.0.asked.standings).get(account).cloned();
  if let Some(standing) = standing {
    set(&standing, Said::Asking);
    ask_standing(known, account, standing);
  }
  let models = lock(&known.0.asked.models).get(account).cloned();
  if let Some(models) = models {
    set(&models, Said::Asking);
    ask_models(known, account, models);
  }
}

fn change_signing_in(known: &Known, change: impl FnOnce(&mut Vec<SigningIn>)) {
  let mut all = known.0.signing_in.get_untracked().to_vec();
  change(&mut all);
  set(&known.0.signing_in, all.into());
}

pub fn sign_in(known: &Known, to: SignInTo) {
  change_signing_in(known, |all| {
    all.retain(|other| other.to != to);
    all.push(SigningIn {
      to: to.clone(),
      refused: None,
    });
  });
  let ask = match &to {
    SignInTo::Account(id) => Ask::SignIn(id.clone()),
    SignInTo::Server(name) => Ask::SignInToServer(name.clone()),
  };
  let known = known.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    let refused = known.ask(ask).await.err();
    let is_over = refused.is_none();
    change_signing_in(&known, |all| match refused {
      None => all.retain(|other| other.to != to),
      Some(_) => {
        for own in all.iter_mut().filter(|own| own.to == to) {
          own.refused.clone_from(&refused);
        }
      }
    });
    if let (true, SignInTo::Account(id)) = (is_over, &to) {
      ask_again(&known, id);
    }
  });
}

pub fn cancel(known: &Known, to: &SignInTo) {
  change_signing_in(known, |all| all.retain(|other| other.to != *to));
  let ask = match to {
    SignInTo::Account(id) => Ask::CancelSignIn(id.clone()),
    SignInTo::Server(name) => Ask::CancelSignInToServer(name.clone()),
  };
  let known = known.clone();
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    let _ = known.ask(ask).await;
  });
}

pub async fn try_account(known: &Known, account: NewAccount) -> Result<Trying, Refusal> {
  lock(&known.0.asked.settings).adding += 1;
  let added = known.ask(Ask::Change(Change::AddAccount(account))).await;
  {
    let mut told = lock(&known.0.asked.settings);
    told.adding -= 1;
    if let Ok(Reply::Changed(Some(id))) = &added {
      told.tried.insert(id.clone());
    }
  }
  publish(known);
  let Reply::Changed(Some(account)) = added? else {
    unreachable!("the runner names what it adds")
  };
  Ok(Trying {
    known: known.clone(),
    account,
    is_kept: false,
  })
}

pub fn keep(known: &Known, account: &str) {
  lock(&known.0.asked.settings).tried.remove(account);
  publish(known);
}

pub fn give_up(known: &Known, account: &str) {
  let (known, account) = (known.clone(), account.to_owned());
  let runtime = known.0.runtime.clone();
  runtime.spawn(async move {
    let _ = known.ask(Ask::Change(Change::RemoveAccount(account))).await;
  });
}
