use std::array;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::app::events::{EditCommand, TextInputEvent};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::ui::Field;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::settings::NewAccount;
use simpleharness_link::told::Told;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::grows;
use simpleharness_ui::signals::{set, until};
use tokio_util::task::AbortOnDropHandle;

use super::address;
use crate::desk::Desk;
use crate::known::{Known, SignInTo, SigningIn, Trying};
use crate::place::Opened;
use simpleharness_link::agent::LoginMethod;

#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
  Ready,
  Going,
  /// In the order in which the fields stand, for the focus goes to the first.
  Wrong(Vec<Wrong>),
}

impl Stand {
  pub fn wrong(&self) -> &[Wrong] {
    match self {
      Self::Wrong(wrong) => wrong,
      Self::Ready | Self::Going => &[],
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
  Name,
  Address,
  Key,
  Model,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
  NameMissing,
  AccountThere { agent: String, name: String },
  AgentThere { name: String },
  NameRefused { why: Told },
  Address(address::Fault),
  NotReached { why: Told },
  KeyMissing,
  KeyNeeded { agent: String },
  KeyRefused { agent: String },
  KeyRefusedAndOldOneGone { agent: String },
  KeySavedButNotTried { why: Told },
  KeyReplacedButNotTried { why: Told },
  ModelMissing,
  NotSignedIn { why: Told },
  Refused { why: Told },
}

impl Wrong {
  pub fn at(&self) -> Option<At> {
    match self {
      Self::NameMissing | Self::AccountThere { .. } | Self::AgentThere { .. } | Self::NameRefused { .. } => {
        Some(At::Name)
      }
      Self::Address(_) | Self::NotReached { .. } => Some(At::Address),
      Self::KeyMissing | Self::KeyNeeded { .. } | Self::KeyRefused { .. } | Self::KeyRefusedAndOldOneGone { .. } => {
        Some(At::Key)
      }
      Self::ModelMissing => Some(At::Model),
      Self::KeySavedButNotTried { .. }
      | Self::KeyReplacedButNotTried { .. }
      | Self::NotSignedIn { .. }
      | Self::Refused { .. } => None,
    }
  }

  fn is_a_refused_key(&self) -> bool {
    matches!(self, Self::KeyRefused { .. } | Self::KeyRefusedAndOldOneGone { .. })
  }

  pub fn was_asked_of_the_runner(&self) -> bool {
    match self {
      Self::NameMissing
      | Self::AccountThere { .. }
      | Self::AgentThere { .. }
      | Self::Address(_)
      | Self::KeyMissing
      | Self::ModelMissing => false,
      Self::NameRefused { .. }
      | Self::NotReached { .. }
      | Self::KeyNeeded { .. }
      | Self::KeyRefused { .. }
      | Self::KeyRefusedAndOldOneGone { .. }
      | Self::KeySavedButNotTried { .. }
      | Self::KeyReplacedButNotTried { .. }
      | Self::NotSignedIn { .. }
      | Self::Refused { .. } => true,
    }
  }

  pub fn says(&self, words: &Words) -> Arc<str> {
    let shown = |name: &str| written_out(name).into_owned();
    match self {
      Self::NameMissing => words.t("accounts.name_missing"),
      Self::AccountThere { agent, name } => words.t_args(
        "accounts.account_there",
        [("agent", shown(agent)), ("name", shown(name))],
      ),
      Self::AgentThere { name } => words.t_args("accounts.agent_there", [("name", shown(name))]),
      Self::NameRefused { why } | Self::NotReached { why } | Self::Refused { why } => words.told(why),
      Self::Address(fault) => fault.says(words),
      Self::KeyMissing => words.t("accounts.key_missing"),
      Self::KeyNeeded { agent } => words.t_args("accounts.key_needed", [("agent", shown(agent))]),
      Self::KeyRefused { agent } => words.t_args("accounts.key_refused", [("agent", shown(agent))]),
      Self::KeyRefusedAndOldOneGone { agent } => {
        words.t_args("accounts.key_refused_and_old_one_gone", [("agent", shown(agent))])
      }
      Self::KeySavedButNotTried { why } => words.t_args("accounts.key_saved_but_not_tried", [("why", words.told(why))]),
      Self::KeyReplacedButNotTried { why } => {
        words.t_args("accounts.key_replaced_but_not_tried", [("why", words.told(why))])
      }
      Self::ModelMissing => words.t("accounts.model_missing"),
      Self::NotSignedIn { why } => words.t_args("accounts.not_signed_in", [("why", words.told(why))]),
    }
  }
}

/// It ends with its dialog, whether that is closed or goes with the window, and gives up what it has begun.
pub struct Attempt {
  stand: Signal<Stand>,
  /// The same can be wrong again, of which `stand` says nothing.
  failed: Signal<usize>,
  led: AtomicUsize,
  places: [ElementRef; 4],
  going: Mutex<Option<AbortOnDropHandle<()>>>,
}

impl Default for Attempt {
  fn default() -> Self {
    Self {
      stand: Signal::new(Stand::Ready),
      failed: Signal::new(0),
      led: AtomicUsize::new(0),
      places: array::from_fn(|_| ElementRef::new()),
      going: Mutex::default(),
    }
  }
}

impl Attempt {
  pub fn stand(&self) -> Stand {
    self.stand.get()
  }

  pub fn is_going(&self) -> bool {
    self.stand.with_untracked(|stand| *stand == Stand::Going)
  }

  pub fn is_wrong(&self, wrong: Vec<Wrong>) {
    fails(&self.stand, &self.failed, wrong);
  }

  pub fn forget(&self) {
    self.forgets(|_| true);
  }

  fn forgets(&self, is_over: impl Fn(&Wrong) -> bool) {
    let mut left = self.stand.with_untracked(|stand| stand.wrong().to_vec());
    let before = left.len();
    left.retain(|wrong| !is_over(wrong));
    if left.len() < before {
      self.stand.set(match left.is_empty() {
        true => Stand::Ready,
        false => Stand::Wrong(left),
      });
    }
  }

  /// A field that is `read_only` would look other than drawn.
  pub fn hears(&self, at: At, typed: &TextInputEvent) {
    match self.is_going() {
      true => typed.prevent_default(),
      false => self.forgets(|wrong| wrong.at() == Some(at) || wrong.was_asked_of_the_runner()),
    }
  }

  pub fn placed(&self, at: At, field: Field) -> Column {
    Column::new()
      .key(format!("{at:?}"))
      .ref_element(self.places[at as usize].clone())
      .child(grows("field", field))
  }

  pub fn leads(&self, ctx: &Ctx) {
    let failed = self.failed.get();
    if self.led.swap(failed, Ordering::Relaxed) == failed {
      return;
    }
    let first = self.stand.with_untracked(|stand| {
      let wrong = stand.wrong().first()?;
      Some((wrong.at()?, wrong.is_a_refused_key()))
    });
    if let Some((at, is_a_refused_key)) = first {
      let place = &self.places[at as usize];
      ctx.scroll_into_view(place);
      ctx.focus(place);
      if is_a_refused_key {
        // It is run once the focus is there.
        ctx.edit(EditCommand::SelectAll);
      }
    }
  }

  pub fn begin<T: Send + 'static>(
    &self,
    desk: &Desk,
    opened: &Opened,
    tries: impl Future<Output = Result<T, Wrong>> + Send + 'static,
    done: impl FnOnce(T) + Send + 'static,
  ) {
    if self.is_going() {
      return;
    }
    self.stand.set(Stand::Going);
    let (stand, failed) = (self.stand.clone(), self.failed.clone());
    let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
    let going = desk.runtime().spawn(async move {
      let is_closed = {
        let opened = opened.clone();
        until(dialogs.all(), move |all| !all.contains(&opened))
      };
      let end = tokio::select! {
        biased;
        () = is_closed => return,
        end = tries => end,
      };
      match end {
        Ok(it) => {
          done(it);
          dialogs.close(&opened);
        }
        Err(wrong) => fails(&stand, &failed, vec![wrong]),
      }
    });
    let mut own = self.going.lock().unwrap_or_else(PoisonError::into_inner);
    *own = Some(AbortOnDropHandle::new(going));
  }
}

fn fails(stand: &Signal<Stand>, failed: &Signal<usize>, wrong: Vec<Wrong>) {
  set(stand, Stand::Wrong(wrong));
  failed.update(|failed| *failed += 1);
}

pub async fn add_with_sign_in(known: Known, account: NewAccount, method: Option<LoginMethod>) -> Result<Trying, Wrong> {
  let trying = try_account(&known, account).await?;
  let signed_in = sign_in(&known, trying.account(), method).await;
  signed_in.map_err(|Refusal { told, .. }| Wrong::NotSignedIn { why: told })?;
  Ok(trying)
}

pub async fn add_with_key(known: Known, account: NewAccount) -> Result<Trying, Wrong> {
  let (agent, has_key) = (account.agent.name().to_owned(), account.key.is_some());
  let trying = try_account(&known, account).await?;
  match stands(&known, trying.account()).await {
    Ok(()) => Ok(trying),
    Err(Refusal { kind, told }) => Err(match (kind, has_key) {
      (FailureKind::KeyRefused, true) => Wrong::KeyRefused { agent },
      (FailureKind::KeyRefused, false) => Wrong::KeyNeeded { agent },
      _ => Wrong::NotReached { why: told },
    }),
  }
}

async fn try_account(known: &Known, account: NewAccount) -> Result<Trying, Wrong> {
  let trying = known.try_account(account).await;
  trying.map_err(|Refusal { told, .. }| match &*told.key {
    "settings.no_name" | "account.has_that_name" | "api.is_there" | "api.is_an_agent" => {
      Wrong::NameRefused { why: told }
    }
    _ => Wrong::Refused { why: told },
  })
}

pub async fn stands(known: &Known, account: &str) -> Result<(), Refusal> {
  match known.ask(Ask::Standing(account.to_owned())).await? {
    Reply::Standing(checked) => checked.standing.map(drop),
    other => unreachable!("the runner says how an account stands, and not {other:?}"),
  }
}

async fn sign_in(known: &Known, account: &str, method: Option<LoginMethod>) -> Result<(), Refusal> {
  let to = SignInTo::Account(account.to_owned());
  let _cancels = CancelsSignIn {
    known: known.clone(),
    to: to.clone(),
  };
  known.sign_in_with(to.clone(), method);
  let is_over = {
    let to = to.clone();
    move |all: &Arc<[SigningIn]>| !all.iter().any(|own| own.to == to && own.refused.is_none())
  };
  until(known.signing_in(), is_over).await;
  let own = known.sign_in_of(&to);
  match own.and_then(|own| own.refused) {
    Some(refusal) => Err(refusal),
    // Also when the runner has gone meanwhile.
    None => stands(known, account).await,
  }
}

struct CancelsSignIn {
  known: Known,
  to: SignInTo,
}

impl Drop for CancelsSignIn {
  fn drop(&mut self) {
    self.known.cancel(&self.to);
  }
}
