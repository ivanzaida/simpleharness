use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures_util::FutureExt;
use lurq::core::{Effect, Signal};
use simpleharness_link::agent::{Checked, Model};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::server::{Server, ServerStatus};
use simpleharness_link::settings::{Account, AgentKind, Change, NewAccount, Settings};
use simpleharness_link::told::Value;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::signals::{Truth, set, until};
use tokio::sync::oneshot;

use crate::known::connection::{No, another, asking, not_there, surely};
use crate::known::{Known, Said, SignInTo, SigningIn, Trying, chats, coming_back, lock, remembered};

/// An answer can overtake the news that were told before it.
const UNTIL_TOLD: Duration = Duration::from_secs(1);

/// Each time that it is asked can start a program.
const NEW_FOR_MS: u64 = 5 * 60 * 1000;

#[derive(Default)]
pub struct Asked {
  standings: Answers<Checked>,
  models: Answers<Arc<[Model]>>,
  told: OnceLock<Truth<Told, Arc<Settings>>>,
  sign_ins: OnceLock<Truth<SignIns, Arc<[SigningIn]>>>,
  times_signed_in: Mutex<HashMap<SignInTo, Signal<u64>>>,
  questions: AtomicU64,
}

type Answers<T> = Mutex<HashMap<String, Answer<T>>>;

type Shown<T> = (Said<T>, Option<Last<T>>);

struct Answer<T> {
  says: Signal<Said<T>>,
  last: Signal<Option<Last<T>>>,
  stand: Arc<Truth<Stand<T>, Shown<T>>>,
  is_wanted: bool,
}

impl<T> Clone for Answer<T> {
  fn clone(&self) -> Self {
    Self {
      says: self.says.clone(),
      last: self.last.clone(),
      stand: self.stand.clone(),
      is_wanted: self.is_wanted,
    }
  }
}

/// It stays while a newer one is waited for.
#[derive(Clone, Debug, PartialEq)]
pub struct Last<T> {
  pub said: Said<T>,
  /// That of the question, counted over all of them.
  pub number: u64,
}

struct Stand<T> {
  said: Said<T>,
  last: Option<Last<T>>,
  /// Counted over all questions. An answer to an earlier one is passed over.
  number: u64,
  is_open: bool,
  at: u64,
  is_lost: bool,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Answer<T> {
  fn new() -> Self {
    let (says, last) = (Signal::new(Said::Asking), Signal::new(None));
    let stand = Stand {
      said: Said::Asking,
      last: None,
      number: 0,
      is_open: false,
      at: 0,
      is_lost: false,
    };
    let show = {
      let (says, last) = (says.clone(), last.clone());
      move |(said, newest)| {
        set(&last, newest);
        set(&says, said);
      }
    };
    Self {
      says,
      last,
      stand: Arc::new(Truth::new(
        stand,
        |stand| (stand.said.clone(), stand.last.clone()),
        show,
      )),
      is_wanted: false,
    }
  }
}

trait Question: 'static {
  type Is: Clone + PartialEq + Send + Sync + 'static;
  fn answers(asked: &Asked) -> &Answers<Self::Is>;
  fn ask(account: String) -> Ask;
  fn is(reply: Reply) -> Option<Self::Is>;

  fn is_only_better_than_none(_: &Reply) -> bool {
    false
  }
}

struct ItsStanding;

impl Question for ItsStanding {
  type Is = Checked;

  fn answers(asked: &Asked) -> &Answers<Checked> {
    &asked.standings
  }

  fn ask(account: String) -> Ask {
    Ask::Standing(account)
  }

  fn is(reply: Reply) -> Option<Checked> {
    match reply {
      Reply::Standing(checked) => Some(checked),
      _ => None,
    }
  }
}

struct ItsModels;

impl Question for ItsModels {
  type Is = Arc<[Model]>;

  fn answers(asked: &Asked) -> &Answers<Arc<[Model]>> {
    &asked.models
  }

  fn ask(account: String) -> Ask {
    Ask::Models(account)
  }

  fn is(reply: Reply) -> Option<Arc<[Model]>> {
    match reply {
      Reply::Models(models) | Reply::DocumentedModels(models) => Some(models.into()),
      _ => None,
    }
  }

  /// An API that cannot say its models now answers with an empty list.
  fn is_only_better_than_none(reply: &Reply) -> bool {
    match reply {
      Reply::Models(models) => models.is_empty(),
      Reply::DocumentedModels(_) => true,
      _ => false,
    }
  }
}

pub fn standing(known: &Known, account: &str) -> Signal<Said<Checked>> {
  want::<ItsStanding>(known, account)
}

pub fn last_standing(known: &Known, account: &str) -> Signal<Option<Last<Checked>>> {
  let mut answers = lock(&known.0.asked.standings);
  let answer = answers.entry(account.to_owned()).or_insert_with(Answer::new);
  answer.last.clone()
}

/// The version and the oldest one that would do.
pub fn too_old(refusal: &Refusal) -> Option<(&str, &str)> {
  let told = &refusal.told;
  if told.key != "codex.too_old" {
    return None;
  }
  match (told.values.get("version")?, told.values.get("oldest")?) {
    (Value::Text(version), Value::Text(oldest)) => Some((version, oldest)),
    _ => None,
  }
}

/// Whether it says how the account or its program stands, which only [`Checked`] tells the window.
fn is_of_the_account(refusal: &Refusal) -> bool {
  let of_it = matches!(
    refusal.kind,
    FailureKind::SignedOut | FailureKind::KeyRefused | FailureKind::NotInstalled
  );
  of_it || too_old(refusal).is_some()
}

/// It can know what the last answer does not say, if `is_later` than the time at which that was asked for.
pub fn is_refused_elsewhere(known: &Known, account: &str, refusal: &Refusal, is_later: impl Fn(u64) -> bool) {
  if is_of_the_account(refusal) {
    ask_where::<ItsStanding>(known, Before::StaysUntilAnswered, |own, stand| {
      own == account && !stand.is_open && is_later(stand.at) && stand.said.works().is_some()
    });
  }
}

pub fn models(known: &Known, account: &str) -> Signal<Said<Arc<[Model]>>> {
  want::<ItsModels>(known, account)
}

pub fn models_without_asking(known: &Known, account: &str) -> Signal<Said<Arc<[Model]>>> {
  let mut answers = lock(&known.0.asked.models);
  let answer = answers.entry(account.to_owned()).or_insert_with(Answer::new);
  answer.says.clone()
}

fn want<Q: Question>(known: &Known, account: &str) -> Signal<Said<Q::Is>> {
  let answer = {
    let mut answers = lock(Q::answers(&known.0.asked));
    let answer = answers.entry(account.to_owned()).or_insert_with(Answer::new);
    if mem::replace(&mut answer.is_wanted, true) {
      return answer.says.clone();
    }
    answer.clone()
  };
  ask_for::<Q>(known, account, &answer, Before::IsGone, true);
  answer.says
}

#[derive(Clone, Copy, PartialEq)]
enum Before {
  IsGone,
  StaysUntilRenewed,
  /// What does not work too: a menu would show for a moment what it has just taken away.
  StaysUntilAnswered,
}

fn ask_for<Q: Question>(known: &Known, account: &str, answer: &Answer<Q::Is>, before: Before, leads_on: bool) {
  let now = known.0.clock.now();
  let number = answer.stand.change(|stand| {
    stand.number = known.0.asked.questions.fetch_add(1, Ordering::Relaxed) + 1;
    stand.is_open = true;
    let stays = match before {
      Before::IsGone => false,
      Before::StaysUntilRenewed => matches!(stand.said, Said::Is(_)),
      Before::StaysUntilAnswered => true,
    };
    if !stays {
      stand.said = Said::Asking;
    }
    stand.at = now;
    stand.is_lost = false;
    stand.number
  });
  let another = another(known);
  let (asked, stand) = (asking(known, Q::ask(account.to_owned())), answer.stand.clone());
  let (window, account) = (Arc::downgrade(&known.0), account.to_owned());
  known.spawn(async move {
    let said = asked.await;
    let mut is_newest = false;
    let why_not = match &said {
      Err(No::Refused(refusal)) => Some(refusal.clone()),
      _ => None,
    };
    let works = matches!(&said, Ok(Reply::Standing(checked)) if checked.standing.is_ok());
    let has_no_account = stand.change(|stand| {
      if stand.number != number {
        return false;
      }
      is_newest = true;
      stand.is_open = false;
      stand.is_lost = matches!(said, Err(No::Lost(_)));
      let has_some = matches!(stand.said, Said::Is(_));
      match said {
        Ok(reply) if has_some && Q::is_only_better_than_none(&reply) => {}
        Ok(reply) => {
          if let Some(is) = Q::is(reply) {
            stand.said = Said::Is(is);
          }
        }
        Err(No::Lost(_)) if before == Before::StaysUntilAnswered => return false,
        Err(no) => {
          let refusal = no.refusal();
          if has_some && before == Before::StaysUntilRenewed {
            return matches!(refusal.kind, FailureKind::SignedOut | FailureKind::KeyRefused);
          }
          stand.said = Said::Refused(refusal);
        }
      }
      let said = stand.said.clone();
      stand.last = Some(Last { said, number });
      false
    });
    // The old list does not say so, and whoever chose from it would only hear it from the next turn.
    if has_no_account && let Some(known) = window.upgrade().map(Known) {
      ask_where::<ItsStanding>(&known, Before::StaysUntilAnswered, |own, stand| {
        own == account && stand.at < now
      });
    }
    if is_newest
      && leads_on
      && let Some(known) = window.upgrade().map(Known)
    {
      if let Some(refusal) = &why_not {
        is_refused_elsewhere(&known, &account, refusal, |at| at < now);
      }
      if works {
        asks_for_refused_models(&known, &account, number);
      }
    }
    // The next runner can have come before this was known to be lost, and has then asked for the others alone.
    if another.now_or_never().is_some()
      && let Some(known) = window.upgrade().map(Known)
    {
      ask_what_was_lost(&known);
    }
  });
}

/// They were refused for what is no longer so. An API can refuse them all the same, and then it is not asked for ever.
fn asks_for_refused_models(known: &Known, account: &str, before: u64) {
  let models = lock(&known.0.asked.models).get(account).cloned();
  let Some(models) = models.filter(|models| models.is_wanted) else {
    return;
  };
  let is_outdated = models.stand.change(|stand| {
    let is_refused = matches!(&stand.said, Said::Refused(refusal) if is_of_the_account(refusal));
    is_refused && !stand.is_open && stand.number < before
  });
  if is_outdated {
    ask_for::<ItsModels>(known, account, &models, Before::IsGone, false);
  }
}

fn ask_where<Q: Question>(known: &Known, before: Before, which: impl Fn(&str, &mut Stand<Q::Is>) -> bool) {
  let answers: Vec<_> = {
    let answers = lock(Q::answers(&known.0.asked));
    let answers = answers.iter().filter(|(_, answer)| answer.is_wanted);
    answers
      .map(|(account, answer)| (account.clone(), answer.clone()))
      .collect()
  };
  for (account, answer) in answers {
    if answer.stand.change(|stand| which(&account, stand)) {
      ask_for::<Q>(known, &account, &answer, before, true);
    }
  }
}

#[must_use]
pub fn keeps_new(known: &Known, shown: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Effect {
  let window = Arc::downgrade(&known.0);
  Effect::new(move || {
    let (shown, known) = (shown(), window.upgrade().map(Known));
    let Some(known) = known.filter(|_| !shown.is_empty()) else {
      return;
    };
    let now = known.0.clock.now();
    let is_old = |own: &str, at: u64| at.saturating_add(NEW_FOR_MS) <= now && shown.iter().any(|id| id == own);
    ask_where::<ItsModels>(&known, Before::StaysUntilRenewed, |own, stand| {
      matches!(stand.said, Said::Is(_)) && is_old(own, stand.at)
    });
    // Claude Code lists its models whether or not somebody is still signed in.
    ask_where::<ItsStanding>(&known, Before::StaysUntilAnswered, |own, stand| {
      stand.said != Said::Asking && is_old(own, stand.at)
    });
  })
}

pub fn ask_again(known: &Known, account: &str) {
  ask_where::<ItsStanding>(known, Before::IsGone, |own, _| own == account);
  ask_where::<ItsModels>(known, Before::IsGone, |own, _| own == account);
}

/// Of those that have a program, and also where the last question has no answer yet: the program can have been replaced since
/// that was asked.
pub fn renew_all_but(known: &Known, others: &[String]) {
  let settings = known.settings().get_untracked();
  let has_program = |own: &str| {
    let agent = settings.account(own).map(|account| &account.agent);
    matches!(agent, Some(AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. }))
  };
  ask_where::<ItsStanding>(known, Before::StaysUntilAnswered, |own, _| {
    has_program(own) && !others.iter().any(|other| other == own)
  });
}

/// Unless it was asked for after that already: the whole of a chat is read once more when it is opened.
pub fn broke_off(known: &Known, account: &str, at: u64) {
  ask_where::<ItsStanding>(known, Before::IsGone, |own, stand| own == account && stand.at <= at);
  ask_where::<ItsModels>(known, Before::IsGone, |own, stand| own == account && stand.at <= at);
}

pub fn ask_what_was_lost(known: &Known) {
  ask_where::<ItsStanding>(known, Before::IsGone, |_, stand| mem::take(&mut stand.is_lost));
  ask_where::<ItsModels>(known, Before::StaysUntilRenewed, |_, stand| {
    mem::take(&mut stand.is_lost)
  });
}

#[derive(Default)]
struct Told {
  settings: Arc<Settings>,
  /// In no list, and not after they were removed either: until the runner tells it, they are still in the settings.
  tried: BTreeMap<String, Tried>,
  /// The settings can have a new account before the answer says its id. Until then every unknown one is kept back.
  adding: usize,
  unknown: BTreeSet<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tried {
  Now,
  GivenUp,
  Removed,
}

struct Changed {
  accounts: Vec<String>,
  servers: Vec<String>,
}

impl Told {
  fn says(&self) -> Arc<Settings> {
    let is_seen = |account: &Account| !self.tried.contains_key(&account.id) && !self.unknown.contains(&account.id);
    if self.settings.accounts.iter().all(is_seen) {
      return self.settings.clone();
    }
    let mut settings = Settings::clone(&self.settings);
    settings.accounts.retain(is_seen);
    Arc::new(settings)
  }

  fn take_and_find_changed(&mut self, settings: Settings) -> Changed {
    let before = |account: &Account| self.settings.account(&account.id);
    // One that was only switched on or off is still the same.
    let is_as_before = |server: &Server| {
      let now = settings.server(&server.name);
      now.is_some_and(|now| (&now.place, now.timeout) == (&server.place, server.timeout))
    };
    let servers = self.settings.servers.iter().filter(|server| !is_as_before(server));
    let servers = servers.map(|server| server.name.clone()).collect();
    let mut accounts = Vec::new();
    let mut unknown = Vec::new();
    for account in &settings.accounts {
      match before(account) {
        None => unknown.push(account.id.clone()),
        Some(before) if (&before.key, &before.agent) != (&account.key, &account.agent) => {
          accounts.push(account.id.clone());
        }
        Some(_) => {}
      }
    }
    if self.adding > 0 {
      self.unknown.extend(unknown);
    }
    // One that was never in them may only not have been told yet.
    let is_gone = |id: &str| self.settings.account(id).is_some() && settings.account(id).is_none();
    for (_, how) in self.tried.iter_mut().filter(|(id, _)| is_gone(id)) {
      *how = Tried::Removed;
    }
    self.settings = Arc::new(settings);
    Changed { accounts, servers }
  }

  fn has_added(&mut self) {
    self.adding -= 1;
    if self.adding == 0 {
      self.unknown.clear();
    }
  }
}

fn settings(known: &Known) -> &Truth<Told, Arc<Settings>> {
  known.0.asked.told.get_or_init(|| {
    let settings = known.0.settings.clone();
    Truth::new(Told::default(), Told::says, move |told| set(&settings, told))
  })
}

pub fn told(known: &Known, new: Settings) {
  let chosen = chats::marked(
    &known.0.settings.get_untracked(),
    chats::new_chat(known).chosen_servers.get_untracked(),
  );
  let changed = settings(known).change(|told| told.take_and_find_changed(new));
  for account in changed.accounts {
    ask_again(known, &account);
  }
  if !changed.servers.is_empty() {
    forget_why_not(known, &changed.servers);
  }
  chats::switched_for_all(known, chosen);
  remembered::changed(known);
}

pub async fn try_account(known: &Known, account: NewAccount) -> Result<Trying, Refusal> {
  let (give, trying) = oneshot::channel();
  settings(known).change(|told| told.adding += 1);
  let (name, agent) = (account.name.clone(), account.agent.name().to_owned());
  let is_this = move |own: &Account| own.name == name && own.agent.name() == agent;
  let another = another(known);
  let added = asking(known, Ask::Change(Change::AddAccount(account)));
  let window = Arc::downgrade(&known.0);
  // It goes on when nobody waits for it any more: the runner has the account then, and the `Trying` gives it up.
  known.spawn(async move {
    let added = added.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    let answer = match added {
      Ok(Reply::Changed(Some(account))) => {
        settings(&known).change(|told| {
          told.tried.insert(account.clone(), Tried::Now);
          told.has_added();
        });
        remembered::changed(&known);
        Ok(Trying {
          known: known.clone(),
          account,
          is_kept: false,
        })
      }
      Ok(other) => unreachable!("the runner names what it adds, and not {other:?}"),
      Err(no @ No::Refused(_)) => {
        settings(&known).change(Told::has_added);
        Err(no.refusal())
      }
      Err(no) => {
        let told = match no {
          No::Lost(_) => another,
          _ => Box::pin(known.0.clock.after(UNTIL_TOLD)),
        };
        known.0.runtime.spawn(async move {
          told.await;
          if let Some(known) = window.upgrade().map(Known) {
            give_up_what_was_added(&known, is_this);
          }
        });
        Err(no.refusal())
      }
    };
    let _ = give.send(answer);
  });
  trying.await.unwrap_or_else(|_| Err(not_there()))
}

/// The runner has not said the id, but it can have added the account.
fn give_up_what_was_added(known: &Known, is_this: impl Fn(&Account) -> bool) {
  let added = settings(known).change(|told| {
    let accounts = told.settings.accounts.iter();
    let unknown = accounts.filter(|account| told.unknown.contains(&account.id));
    let added: Vec<String> = unknown
      .filter(|account| is_this(account))
      .map(|account| account.id.clone())
      .collect();
    for id in &added {
      told.tried.insert(id.clone(), Tried::GivenUp);
    }
    told.has_added();
    added
  });
  remembered::changed(known);
  for id in added {
    remove(known, id);
  }
}

pub fn keep(known: &Known, account: &str) {
  settings(known).change(|told| told.tried.remove(account));
  remembered::changed(known);
}

pub fn give_up(known: &Known, account: &str) {
  settings(known).change(|told| {
    if let Some(how @ Tried::Now) = told.tried.get_mut(account) {
      *how = Tried::GivenUp;
    }
  });
  remove(known, account.to_owned());
}

fn remove(known: &Known, account: String) {
  let ask = Ask::Change(Change::RemoveAccount(account.clone()));
  surely(known, ask, move |known| {
    settings(known).change(|told| told.tried.insert(account, Tried::Removed));
    remembered::changed(known);
  });
}

pub fn tried(known: &Known) -> BTreeSet<String> {
  settings(known).change(|told| {
    let tried = told.tried.iter().filter(|(_, how)| **how != Tried::Removed);
    tried.map(|(id, _)| id.clone()).collect()
  })
}

pub fn were_tried(known: &Known, accounts: BTreeSet<String>) {
  if !accounts.is_empty() {
    let given_up = accounts.into_iter().map(|id| (id, Tried::GivenUp));
    settings(known).change(|told| told.tried.extend(given_up));
  }
}

/// By now the settings are there. One that is not in them was removed before the last window could remember it.
pub fn remove_the_tried(known: &Known) {
  let left: Vec<String> = settings(known).change(|told| {
    told.tried.retain(|id, _| told.settings.account(id).is_some());
    told.tried.keys().cloned().collect()
  });
  for account in left {
    remove(known, account);
  }
}

#[derive(Default)]
struct SignIns {
  all: Vec<(u64, SigningIn)>,
  last: u64,
}

impl SignIns {
  fn says(&self) -> Arc<[SigningIn]> {
    self.all.iter().map(|(_, own)| own.clone()).collect()
  }
}

fn sign_ins(known: &Known) -> &Truth<SignIns, Arc<[SigningIn]>> {
  known.0.asked.sign_ins.get_or_init(|| {
    let signing_in = known.0.signing_in.clone();
    Truth::new(SignIns::default(), SignIns::says, move |all| set(&signing_in, all))
  })
}

pub fn times_signed_in(known: &Known, to: &SignInTo) -> Signal<u64> {
  let mut all = lock(&known.0.asked.times_signed_in);
  all.entry(to.clone()).or_insert_with(|| Signal::new(0)).clone()
}

pub fn sign_in(known: &Known, to: SignInTo, method: Option<simpleharness_link::agent::LoginMethod>) {
  let ask = match &to {
    SignInTo::Account(id) => match method {
      Some(method) => Ask::SignInWith(id.clone(), method),
      None => Ask::SignIn(id.clone()),
    },
    SignInTo::Server(name) => Ask::SignInToServer(name.clone()),
  };
  coming_back::is_over(known, &to);
  // It is asked while nobody else can change this, so that the runner hears of a cancel after it.
  let (number, asked) = sign_ins(known).change(|sign_ins| {
    sign_ins.last += 1;
    sign_ins.all.retain(|(_, other)| other.to != to);
    let own = SigningIn {
      to: to.clone(),
      refused: None,
    };
    sign_ins.all.push((sign_ins.last, own));
    (sign_ins.last, asking(known, ask))
  });
  let window = Arc::downgrade(&known.0);
  // A closing window does not wait for it: it lasts as long as the person takes in the browser.
  known.0.runtime.spawn(async move {
    let answer = asked.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    let is_signed_in = answer.is_ok();
    if is_signed_in {
      times_signed_in(&known, &to).update(|times| *times += 1);
    }
    let is_the_last = sign_ins(&known).change(|sign_ins| {
      let own = sign_ins.all.iter_mut().find(|(own, _)| *own == number);
      let is_the_last = own.is_some();
      match (answer, own) {
        (Ok(_) | Err(No::Lost(_)), _) => sign_ins.all.retain(|(own, _)| *own != number),
        // What kept the browser from opening here says more than that it was cancelled for that.
        (Err(no), Some((_, own))) => _ = own.refused.get_or_insert_with(|| no.refusal()),
        (Err(_), None) => {}
      }
      is_the_last
    });
    if is_the_last {
      coming_back::is_over(&known, &to);
    }
    if let (true, SignInTo::Account(id)) = (is_signed_in, &to) {
      ask_again(&known, id);
    }
  });
}

fn forget_why_not(known: &Known, servers: &[String]) {
  let is_of = |own: &SigningIn| matches!(&own.to, SignInTo::Server(name) if servers.contains(name));
  let stays = |(_, own): &(u64, SigningIn)| own.refused.is_none() || !is_of(own);
  sign_ins(known).change(|sign_ins| sign_ins.all.retain(stays));
}

pub fn waits_for_browser(known: &Known, to: &SignInTo) -> bool {
  let waits = |sign_ins: &mut SignIns| {
    let own = sign_ins.all.iter().find(|(_, own)| own.to == *to);
    own.is_some_and(|(_, own)| own.refused.is_none())
  };
  sign_ins(known).change(waits)
}

pub fn cannot_sign_in(known: &Known, to: &SignInTo, why: Refusal) {
  let cancelled = sign_ins(known).change(|sign_ins| {
    let (_, own) = sign_ins.all.iter_mut().find(|(_, own)| own.to == *to)?;
    own.refused = Some(why);
    Some(asking(known, cancelling(to)))
  });
  if let Some(cancelled) = cancelled {
    known.spawn(async move { drop(cancelled.await) });
  }
}

fn cancelling(to: &SignInTo) -> Ask {
  match to {
    SignInTo::Account(id) => Ask::CancelSignIn(id.clone()),
    SignInTo::Server(name) => Ask::CancelSignInToServer(name.clone()),
  }
}

pub fn cancel(known: &Known, to: &SignInTo) {
  coming_back::is_over(known, to);
  let cancelled = sign_ins(known).change(|sign_ins| {
    let at = sign_ins.all.iter().position(|(_, own)| own.to == *to)?;
    let (_, own) = sign_ins.all.remove(at);
    own.refused.is_none().then(|| asking(known, cancelling(to)))
  });
  if let Some(cancelled) = cancelled {
    known.spawn(async move { drop(cancelled.await) });
  }
}

pub fn status_of_server(known: &Known, server: &str) -> Option<ServerStatus> {
  known.0.servers.with_untracked(|all| status_in(all, server))
}

fn status_in(all: &[ServerStatus], server: &str) -> Option<ServerStatus> {
  all.iter().find(|status| status.name == server).cloned()
}

pub async fn reconnect(known: &Known, server: &str) -> Result<(), Refusal> {
  let before = status_of_server(known, server);
  known.ask(Ask::Reconnect(server.to_owned())).await?;
  let own = server.to_owned();
  tokio::select! {
    () = until(known.servers(), move |now| status_in(now, &own) != before) => {}
    () = known.0.clock.after(UNTIL_TOLD) => {}
  }
  Ok(())
}
