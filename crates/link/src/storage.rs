use serde::{Deserialize, Serialize};

use crate::told::Told;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Storage {
  pub folder: String,
  /// In bytes. `None` until it is counted.
  pub size: Option<u64>,
  pub stands: Stands,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stands {
  #[default]
  AtRest,
  WhenDone {
    to: String,
  },
  /// Each window closes when it hears this, for its browser ends only with it, and the app opens again.
  Begins,
  /// A window opens no browser meanwhile, and says so with [`Ask::LeavesData`](crate::messages::Ask::LeavesData). Before that nothing
  /// is copied.
  Moving {
    done: u64,
    total: u64,
  },
  /// Each window closes when it hears this, and the app opens again.
  Over,
  /// Until [`Ask::SawNotMoved`](crate::messages::Ask::SawNotMoved).
  NotMoved {
    why: Told,
  },
}

impl Stands {
  pub fn is_under_way(&self) -> bool {
    !matches!(self, Self::AtRest | Self::NotMoved { .. })
  }

  pub fn is_moving(&self) -> bool {
    matches!(self, Self::Begins | Self::Moving { .. })
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
  /// It need not be there yet.
  pub folder: String,
  pub free: u64,
  pub size: u64,
}
