use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::events::TextInputEvent;
use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::NewAccount;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::{set, until};
use tokio_util::task::AbortOnDropHandle;

use super::address;
use crate::desk::Desk;
use crate::known::{Known, SignInTo, SigningIn, Trying};
use crate::place::Opened;

#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
  Ready,
  Going,
  Wrong(Wrong),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
  Name,
  Address,
  Key,
  Model,
  Buttons,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
  NameMissing,
  AccountThere { agent: String, name: String },
  AgentThere { name: String },
  NameRefused { why: String },
  Address(address::Fault),
  NotReached { why: String },
  KeyMissing,
  KeyNeeded { agent: String },
  KeyRefused { agent: String },
  KeyRefusedAndOldOneGone { agent: String },
  KeySavedButNotTried { why: String },
  KeyReplacedButNotTried { why: String },
  ModelMissing,
  NotSignedIn { why: String },
  Refused { why: String },
}

impl Wrong {
  pub fn at(&self) -> At {
    match self {
      Self::NameMissing | Self::AccountThere { .. } | Self::AgentThere { .. } | Self::NameRefused { .. } => At::Name,
      Self::Address(_) | Self::NotReached { .. } => At::Address,
      Self::KeyMissing | Self::KeyNeeded { .. } | Self::KeyRefused { .. } | Self::KeyRefusedAndOldOneGone { .. } => {
        At::Key
      }
      Self::ModelMissing => At::Model,
      Self::KeySavedButNotTried { .. }
      | Self::KeyReplacedButNotTried { .. }
      | Self::NotSignedIn { .. }
      | Self::Refused { .. } => At::Buttons,
    }
  }

  /// Else the window has found it before it asked.
  pub fn was_tried(&self) -> bool {
    match self {
      Self::NameMissing
      | Self::AccountThere { .. }
      | Self::AgentThere { .. }
      | Self::NameRefused { .. }
      | Self::Address(_)
      | Self::KeyMissing
      | Self::ModelMissing => false,
      Self::NotReached { .. }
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
      Self::NameRefused { why } | Self::NotReached { why } | Self::Refused { why } => why.as_str().into(),
      Self::Address(fault) => fault.says(words),
      Self::KeyMissing => words.t("accounts.key_missing"),
      Self::KeyNeeded { agent } => words.t_args("accounts.key_needed", [("agent", shown(agent))]),
      Self::KeyRefused { agent } => words.t_args("accounts.key_refused", [("agent", shown(agent))]),
      Self::KeyRefusedAndOldOneGone { agent } => {
        words.t_args("accounts.key_refused_and_old_one_gone", [("agent", shown(agent))])
      }
      Self::KeySavedButNotTried { why } => words.t_args("accounts.key_saved_but_not_tried", [("why", why)]),
      Self::KeyReplacedButNotTried { why } => words.t_args("accounts.key_replaced_but_not_tried", [("why", why)]),
      Self::ModelMissing => words.t("accounts.model_missing"),
      Self::NotSignedIn { why } => words.t_args("accounts.not_signed_in", [("why", why)]),
    }
  }
}

/// It ends with its dialog, whether that is closed or goes with the window, and gives up what it has begun.
pub struct Attempt {
  stand: Signal<Stand>,
  going: Mutex<Option<AbortOnDropHandle<()>>>,
}

impl Default for Attempt {
  fn default() -> Self {
    Self {
      stand: Signal::new(Stand::Ready),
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

  pub fn is_wrong(&self, wrong: Wrong) {
    set(&self.stand, Stand::Wrong(wrong));
  }

  pub fn forget(&self) {
    if self.stand.with_untracked(|stand| matches!(stand, Stand::Wrong(_))) {
      self.stand.set(Stand::Ready);
    }
  }

  /// A field that is `read_only` would look other than drawn.
  pub fn hears(&self, typed: &TextInputEvent) {
    match self.is_going() {
      true => typed.prevent_default(),
      false => self.forget(),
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
    let (stand, dialogs, opened) = (self.stand.clone(), desk.dialogs.clone(), opened.clone());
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
        Err(wrong) => set(&stand, Stand::Wrong(wrong)),
      }
    });
    let before = {
      let mut own = self.going.lock().unwrap_or_else(PoisonError::into_inner);
      own.replace(AbortOnDropHandle::new(going))
    };
    drop(before);
  }
}

/// What Enter does is held by the dialogs, and those by the attempt: one that held itself would not end with the window.
pub fn on_enter<T: Send + Sync + 'static>(
  opened: &Opened,
  own: &Arc<T>,
  does: impl Fn(&Arc<T>) + Send + Sync + 'static,
) {
  let own = Arc::downgrade(own);
  opened.on_enter(move || {
    if let Some(own) = own.upgrade() {
      does(&own);
    }
  });
}

pub async fn add_with_sign_in(known: Known, account: NewAccount) -> Result<Trying, Wrong> {
  let name = account.name.clone();
  let trying = try_account(&known, account, &name).await?;
  let signed_in = sign_in(&known, trying.account()).await;
  signed_in.map_err(|Refusal { sentence, .. }| Wrong::NotSignedIn { why: sentence })?;
  Ok(trying)
}

/// `name` is what the person has typed: that of the account, or of the API that comes with it.
pub async fn add_with_key(known: Known, account: NewAccount, name: String) -> Result<Trying, Wrong> {
  let (agent, has_key) = (account.agent.name().to_owned(), account.key.is_some());
  let trying = try_account(&known, account, &name).await?;
  match stands(&known, trying.account()).await {
    Ok(()) => Ok(trying),
    Err(Refusal { kind, sentence }) => Err(match (kind, has_key) {
      (FailureKind::KeyRefused, true) => Wrong::KeyRefused { agent },
      (FailureKind::KeyRefused, false) => Wrong::KeyNeeded { agent },
      _ => Wrong::NotReached { why: sentence },
    }),
  }
}

async fn try_account(known: &Known, account: NewAccount, name: &str) -> Result<Trying, Wrong> {
  let trying = known.try_account(account).await;
  // The runner does not say what a refusal is about, but whatever it has against a name has that name in it.
  trying.map_err(
    |Refusal { sentence, .. }| match sentence.contains(&*written_out(name)) {
      true => Wrong::NameRefused { why: sentence },
      false => Wrong::Refused { why: sentence },
    },
  )
}

pub async fn stands(known: &Known, account: &str) -> Result<(), Refusal> {
  known.ask(Ask::Standing(account.to_owned())).await.map(drop)
}

async fn sign_in(known: &Known, account: &str) -> Result<(), Refusal> {
  let to = SignInTo::Account(account.to_owned());
  let _cancels = CancelsSignIn {
    known: known.clone(),
    to: to.clone(),
  };
  known.sign_in(to.clone());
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
