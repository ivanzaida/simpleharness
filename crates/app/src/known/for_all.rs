use std::mem::discriminant;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Change, Notify, Theme};

use crate::known::connection::{No, number, until_answered};
use crate::known::{Known, lock, remembered};

/// The settings that are the same on every computer. All others belong to one alone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForAll {
  Mode(Mode),
  Theme(Theme),
  Notify(Notify),
  Delegation(bool),
  SuggestNext(bool),
}

/// What this computer has not heard yet, of each setting the last.
#[derive(Default)]
pub struct Owed(Mutex<Owes>);

#[derive(Default)]
struct Owes {
  settings: Vec<ForAll>,
  is_asking: bool,
}

impl ForAll {
  pub fn of(change: &Change) -> Option<Self> {
    Some(match *change {
      Change::Mode(mode) => Self::Mode(mode),
      Change::Theme(theme) => Self::Theme(theme),
      Change::Notify(notify) => Self::Notify(notify),
      Change::Delegation(is_on) => Self::Delegation(is_on),
      Change::SuggestNext(is_on) => Self::SuggestNext(is_on),
      _ => return None,
    })
  }

  fn change(self) -> Change {
    match self {
      Self::Mode(mode) => Change::Mode(mode),
      Self::Theme(theme) => Change::Theme(theme),
      Self::Notify(notify) => Change::Notify(notify),
      Self::Delegation(is_on) => Change::Delegation(is_on),
      Self::SuggestNext(is_on) => Change::SuggestNext(is_on),
    }
  }
}

pub fn owed(known: &Known) -> Vec<ForAll> {
  lock(&known.0.owed.0).settings.clone()
}

/// By an earlier window. What was pressed in this one is newer.
pub fn were_owed(known: &Known, before: Vec<ForAll>) {
  let mut owes = lock(&known.0.owed.0);
  for setting in before {
    if !owes
      .settings
      .iter()
      .any(|own| discriminant(own) == discriminant(&setting))
    {
      owes.settings.push(setting);
    }
  }
}

pub fn takes_over(known: &Known, setting: ForAll) {
  {
    let mut owes = lock(&known.0.owed.0);
    owes.settings.retain(|own| discriminant(own) != discriminant(&setting));
    owes.settings.push(setting);
  }
  remembered::changed(known);
  tell(known);
}

/// One after the other, or an older press could be what counts there in the end.
pub fn tell(known: &Known) {
  if number(known).is_none() {
    return;
  }
  let setting = {
    let mut owes = lock(&known.0.owed.0);
    let Some(setting) = owes.settings.first().copied().filter(|_| !owes.is_asking) else {
      return;
    };
    owes.is_asking = true;
    setting
  };
  let when_lost = || {};
  until_answered(known, Ask::Change(setting.change()), when_lost, move |known, answer| {
    let is_answered = !matches!(answer, Err(No::Unclear(_)));
    if let Err(no) = answer {
      tracing::warn!("a setting for all computers was not taken: {}", no.refusal().told);
    }
    {
      let mut owes = lock(&known.0.owed.0);
      owes.is_asking = false;
      if is_answered {
        owes.settings.retain(|own| *own != setting);
      }
    }
    remembered::changed(known);
    // What nobody has answered is asked again when the computer is back.
    if is_answered {
      tell(known);
    }
  });
}
