//! What a window and the program that keeps the connection to the relay say to each other.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::runner::Talk;
use crate::told::Told;

/// Beside `data-folder.json`, so it stays where it is when the data move.
pub const FOLDER: &str = "remote";
/// Before the program that it starts as the runner of this computer.
pub const RUNNER: &str = "--runner";
/// The keys then lie in a file: for a window that only practises, whose program is a build for development.
pub const PRACTICE: &str = "--practice";
/// In [`FOLDER`], as long as this computer is connected to a relay.
pub const FILE: &str = "remote.json";

pub struct Devices;

impl Talk for Devices {
  const VERSION: &'static str = env!("CARGO_PKG_VERSION");
  type Ask = Ask;
  type Reply = Result<Reply, Told>;
  type News = Stands;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
  /// How it stands comes at once, and again whenever it has changed.
  Follow,
  Connect {
    /// The address of the relay and a code, such as `relay.example/7hk2m9x4pqrs3tvw8yza`.
    line: String,
    name: String,
    from: Source,
  },
  /// The codes that it makes take the place of those before.
  Offer,
  TakeBack,
  /// By [`Device::id`].
  Remove(String),
  /// A phone, for that does not know its own name.
  Rename {
    device: String,
    name: String,
  },
  Disconnect,
  /// Without waiting for the next attempt to reach the relay.
  TryAgain,
  /// Whether the other computers may work with the runner of this one.
  LetsUse(bool),
  /// Another computer, to the version of this one. It does so itself, from where its updates come from. How it goes stands in
  /// [`Device::updating`].
  Update {
    device: String,
    stops_everything: bool,
    /// Nobody has pressed anything. Without effect if it goes on already or has failed, nor is that tried again.
    by_itself: bool,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Done,
  Offered(Offered),
}

/// Where the person has the line from. Only they know it: a relay that means harm could answer as one of their computers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
  /// "Add device" there.
  Computer,
  /// The log of a relay that nobody is connected to yet.
  Log,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
  pub line: String,
  /// Shorter, and it lets in only a phone. It is gone after a few wrong tries, and then the other one still holds.
  pub for_phone: String,
  /// In milliseconds since 1970.
  pub until: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stands {
  /// `None` if this computer is connected to none.
  pub relay: Option<Relay>,
  /// Of this computer. Until it is connected it is the one that the system has for it.
  pub name: String,
  pub lets_use: bool,
  pub devices: Vec<Device>,
  /// Another device has taken this one out of the list of that relay.
  pub removed_from: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relay {
  pub address: String,
  pub line: Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Line {
  Connecting,
  Connected,
  /// It tries again by itself.
  NotReached,
  /// The relay says that this computer is not in its list. Only another device could prove that somebody wanted that, so all
  /// stays here until the person says what they want.
  NotIn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
  pub id: String,
  /// Empty until it was here for the first time.
  pub name: String,
  pub is_here: bool,
  /// `false` for one that only the relay knows. None of the computers has told of it, and it can use none.
  pub is_known: bool,
  pub is_phone: bool,
  /// Which device this computer has it from. Empty if one of the two had the code of the other.
  pub by: String,
  /// When this computer heard of it first, in milliseconds since 1970.
  pub since: u64,
  pub updating: Updating,
}

/// Computers of different versions tell each other this one, so it stays as it is for ever.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Updating {
  #[default]
  AtRest,
  /// Something works there or waits for an answer.
  Waits,
  Goes,
  Failed {
    /// As that computer says it.
    why: String,
  },
}

/// Where a window here meets the runner of that computer.
pub fn door_to(own: &Path, id: &str) -> PathBuf {
  own.join("computers").join(id)
}
