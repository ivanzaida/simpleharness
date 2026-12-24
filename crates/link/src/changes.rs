//! Only what the tools for files have done is known, not what a command or a server does to files.

use serde::{Deserialize, Serialize};

use crate::question::Who;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edited {
  /// From the project's folder on, or whole if it is not in there. As on the disk, for `Ask::FileChange` wants it so:
  /// put it through [`written_out`](crate::visible::written_out) before it is shown.
  pub path: String,
  /// As on the disk as well.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from: Option<String>,
  pub how: How,
  /// `None` if that is not known. If counting took too long, comparing the two texts takes a window just as long.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub lines: Option<Lines>,
  /// In the whole chat it is who did it last.
  pub who: Who,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
  New,
  Changed,
  Deleted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
  pub added: u64,
  pub removed: u64,
}

/// What becomes of a file when the chat goes back to before some message and takes the files along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Returning {
  /// Where it is now, or was before it was deleted. As on the disk, like that of [`Edited`].
  pub path: String,
  pub what: Returns,
}

impl Returning {
  pub fn stays(&self) -> bool {
    matches!(self.what, Returns::Stays(_))
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Returns {
  /// The lines are those of the changes that go.
  AsItWas(Option<Lines>),
  To {
    path: String,
    lines: Option<Lines>,
  },
  /// It was new.
  Goes,
  /// It was deleted.
  Comes,
  Stays(Stays),
}

/// Why a file stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stays {
  /// Somebody else has changed it, or a command, after an agent had or in between.
  Changed,
  MayHoldKeys,
  TooLarge,
  /// Neither in the project nor in one of its trusted folders.
  OutOfReach,
  /// How it was is not known, or no longer.
  NotKept,
  /// It is open in another program, or protected.
  NotWritten,
  /// A file that has changed places with it stays.
  WithAnother,
}
