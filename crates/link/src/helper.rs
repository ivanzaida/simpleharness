use serde::{Deserialize, Serialize};

use crate::changes::Lines;
use crate::chat::Begun;
use crate::turn::Ended;
use crate::worktree::{Look, Names, WorktreeId};

/// Of one chat, whoever has started them.
pub const MOST_AT_WORK: usize = 6;

/// What holds for a helper beside its task. One that goes on keeps all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
  /// Who gave it the task and hears how it ends. `None` only in chats of older versions.
  #[serde(default)]
  pub works_for: Option<Begun>,
  /// Otherwise the one that gave the task waits for it, and it ends with the turn of that one.
  #[serde(default)]
  pub in_background: bool,
  #[serde(default)]
  pub read_only: bool,
  #[serde(default)]
  pub role: Option<Role>,
  /// Its own. How that stands comes with [`Ask::LookAtWorktree`](crate::messages::Ask::LookAtWorktree). `None` if it works in the
  /// folder of the chat.
  #[serde(default)]
  pub worktree: Option<WorktreeId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
  pub name: String,
  pub file: String,
  /// The only tools that it has, by our names. `None` if its file does not say it.
  #[serde(default)]
  pub only: Option<Vec<String>>,
  #[serde(default)]
  pub without: Vec<String>,
  /// What stands in the file and does not count here, such as `model: opus`.
  #[serde(default)]
  pub not_followed: Vec<String>,
}

/// None of them comes for a helper that works from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
  /// [`MOST_AT_WORK`] others work.
  WaitsForPlace,
  MakesWorktree,
  /// Only behind one of the others. Its time counts from here.
  Works,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopper {
  /// The one that it works for.
  Agent,
  /// The turn in which somebody waited for it is over, and the person has not stopped that.
  EndOfTurn,
}

/// How a helper has ended. Whoever it works for is told, unless they have waited for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfHelper {
  pub helper: u32,
  /// As in [`HelperNews::Begun`](crate::turn::HelperNews::Begun), like the next two.
  pub name: String,
  pub by: Begun,
  pub call: String,
  /// In milliseconds since 1970, like the next one. One that has gone on has begun more than once.
  pub begun: u64,
  pub at: u64,
  pub ended: Ended,
  /// `None` if the person has stopped it, or if it was not stopped.
  #[serde(default)]
  pub stopped_by: Option<Stopper>,
  #[serde(default)]
  pub left: Option<Box<Left>>,
  /// With the tools for files.
  #[serde(default)]
  pub changed: Names,
  /// It has used commands or servers too, or was cut off in the middle of a change.
  #[serde(default)]
  pub may_have_changed_more: bool,
  /// What it has said last. A long one is cut in its middle, as for the agent that is told.
  #[serde(default)]
  pub said: String,
}

/// In its own worktree, as that stood when the helper ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
  pub worktree: WorktreeId,
  pub folder: String,
  /// `None` if it is at none, as in the middle of a rebase.
  pub branch: Option<String>,
  /// Git could not say what is in it. Then `branch` is the one that it was made with, and all below this is empty.
  pub is_unknown: bool,
  /// Since the worktree was made, the newest first: a short number and the first line.
  pub commits: Names,
  /// Of all that are on it, those that are nowhere else.
  pub unmerged: u64,
  pub lines: Option<Lines>,
  pub uncommitted: Names,
}

/// A worktree that goes with its chat, if no other chat has it as well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeOfChat {
  /// `None` for that of the chat itself, and for one whose helper somebody has gone back behind.
  pub helper: Option<u32>,
  pub look: Look,
}
