use serde::{Deserialize, Serialize};

use crate::told::Told;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
  pub version: String,
  pub is_installed: bool,
  /// In milliseconds since 1970: when it was last heard which version is the newest.
  pub looked: Option<u64>,
  /// `None` while nobody may look.
  pub offer: Option<Offer>,
  /// In milliseconds since 1970: when the last list of tried versions came. Each new one can change what
  /// [`Ask::Standing`](crate::messages::Ask::Standing) brings.
  pub versions: Option<u64>,
  pub stands: Stands,
  pub changed: Option<Changed>,
}

impl Update {
  /// The one that a yes of the person is for.
  pub fn wanted(&self) -> Option<&str> {
    match (&self.stands, &self.offer) {
      (Stands::Downloading { version } | Stands::WhenDone { version } | Stands::Installing { version }, _) => {
        Some(version)
      }
      (_, Some(offer)) => Some(&offer.version),
      (Stands::NotInstalled { version, .. }, None) => Some(version),
      (Stands::AtRest, None) => None,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
  pub version: String,
  /// Nobody has signed these words: they are only shown.
  pub notes: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stands {
  #[default]
  AtRest,
  Downloading {
    version: String,
  },
  WhenDone {
    version: String,
  },
  /// Each window closes when it hears this.
  Installing {
    version: String,
  },
  NotInstalled {
    version: String,
    why: Told,
  },
}

impl Stands {
  pub fn is_under_way(&self) -> bool {
    matches!(
      self,
      Self::Downloading { .. } | Self::WhenDone { .. } | Self::Installing { .. }
    )
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
  pub from: String,
  pub to: String,
  /// The newest comes first.
  pub releases: Vec<Release>,
  /// There are older ones that nobody has told us of.
  pub is_cut: bool,
  pub is_seen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
  pub version: String,
  /// In milliseconds since 1970.
  pub published: Option<u64>,
  pub notes: String,
}
