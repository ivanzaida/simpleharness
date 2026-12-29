use serde::{Deserialize, Serialize};

use crate::messages::Refusal;
use crate::turn::Failure;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
  Subscription,
  Console,
  Sso,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
  pub name: Option<String>,
  pub plan: Option<String>,
}

/// Both are of one look, so that they never tell different things.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
  /// `None` if the account has no program, or none that says its version.
  pub installed: Option<Installed>,
  pub standing: Result<Standing, Refusal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
  pub version: String,
  /// `None` also while there is no list of the versions that were tried.
  pub trial: Option<Trial>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
  NotTried,
  Breaks(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
  pub account: String,
  /// `None` if the whole account is used up. Else a name as the agent says it, such as `Opus`, and not a [`Model::id`].
  pub model: Option<String>,
  /// As [`Model::id`], for `model` does not always tell: `default` can be `Opus`.
  #[serde(default)]
  pub ran_as: Vec<String>,
  /// In milliseconds since 1970.
  pub until: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
  pub id: String,
  pub name: String,
  /// From little to much.
  #[serde(default)]
  pub efforts: Vec<String>,
  #[serde(default)]
  pub context_window: Option<u64>,
  /// `None` if the agent has not said it: the model can have a limit of its own all the same.
  #[serde(default)]
  pub limited_as: Option<String>,
  /// `None` if nobody knows.
  #[serde(default)]
  pub sees_pictures: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountUsage {
  pub account: String,
  /// It stays when it cannot be said again. `None` until somebody has said something.
  pub said: Option<Said>,
  pub is_asked: bool,
  pub unsaid: Option<Unsaid>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
  /// In milliseconds since 1970.
  pub at: u64,
  pub quota: Quota,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unsaid {
  /// Asking again brings nothing either.
  Never,
  Failed(Failure),
}

/// What is missing in it is not known, and not nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quota {
  /// Those of the whole account come before those of one model, and a shorter one before a longer one.
  pub limits: Vec<UsedLimit>,
  /// `None` also if it is off.
  pub extra: Option<ExtraUsage>,
  pub money: Vec<Money>,
  /// Never by the word of a key that only knows what it may spend itself: its account can have nothing.
  pub account_can_pay: bool,
  /// `None` also if the account has none to use up.
  pub credits: Option<Credits>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsedLimit {
  #[serde(default)]
  pub length_in_minutes: Option<u64>,
  /// `None` if it holds for the whole account. Else a name as in [`Limit::model`].
  #[serde(default)]
  pub model: Option<String>,
  /// It is 100 only if nothing is left, and never more.
  pub percent: u8,
  /// In milliseconds since 1970. If it has passed, `percent` is that of the time before.
  #[serde(default)]
  pub resets: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraUsage {
  /// In its three letters, `USD`.
  pub currency: String,
  pub spent: Amount,
  #[serde(default)]
  pub of: Option<Amount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
  /// In its three letters, `USD`.
  pub currency: String,
  /// Less than nothing if the account owes something.
  pub left: Amount,
  #[serde(default)]
  pub paid_in: Option<Amount>,
  #[serde(default)]
  pub given: Option<Amount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Credits {
  Left(Amount),
  Unlimited,
}

/// In millionths, for makers count in less than a cent: 1.50 is 1,500,000.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Amount(pub i64);
