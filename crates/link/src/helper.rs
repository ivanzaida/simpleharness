use serde::{Deserialize, Serialize};

use crate::changes::Lines;
use crate::chat::Begun;
use crate::turn::Ended;
use crate::worktree::{Look, Names, WorktreeId};

pub const MOST_AT_WORK: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub account_name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub agent_alias: Option<String>,
  /// `None` only in chats of older versions.
  #[serde(default)]
  pub works_for: Option<Begun>,
  #[serde(default)]
  pub in_background: bool,
  #[serde(default)]
  pub read_only: bool,
  #[serde(default)]
  pub role: Option<Role>,
  /// `None` if it works in the folder of the chat.
  #[serde(default)]
  pub worktree: Option<WorktreeId>,
  /// [`Mail::entry`](crate::mail::Mail::entry) of the message that it begins with.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub message: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
  pub name: String,
  pub file: String,
  /// As it was when the helper began. The file can be another one by now, or gone.
  #[serde(default)]
  pub text: String,
  /// `None` if its file does not say it. Here and in the next one `mcp__github__*` is all that a server has.
  #[serde(default)]
  pub only: Option<Vec<String>>,
  #[serde(default)]
  pub without: Vec<String>,
  #[serde(default)]
  pub not_followed: Vec<String>,
  /// Its lines with tools that nobody had then, as while a server connects. They count all the same.
  #[serde(default)]
  pub not_here: Vec<String>,
}

/// None of them comes for a helper that works from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
  WaitsForPlace,
  MakesWorktree,
  WaitsForAgent,
  /// Only behind one of the others. Its time counts from here.
  Works,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopper {
  Agent,
  /// The turn in which somebody waited for it is over, and the person has not stopped that.
  EndOfTurn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfHelper {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub account_name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub agent_alias: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub accounts: Vec<String>,
  /// Only after a limit. Older chats have all accounts instead, in the field above.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub free: Option<Free>,
  pub helper: u32,
  pub name: String,
  pub by: Begun,
  pub call: String,
  /// In milliseconds since 1970, like the next one. One that has gone on has begun more than once.
  pub begun: u64,
  pub at: u64,
  /// Only while it worked, without waiting for a place or for its worktree. `None` in older chats.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub worked: Option<u64>,
  pub ended: Ended,
  /// `None` if the person has stopped it, or if it was not stopped.
  #[serde(default)]
  pub stopped_by: Option<Stopper>,
  #[serde(default)]
  pub left: Option<Box<Left>>,
  /// Without what commands have changed.
  #[serde(default)]
  pub changed: Names,
  /// It has used commands or servers too, or was cut off in the middle of a change.
  #[serde(default)]
  pub may_have_changed_more: bool,
  /// A long one is cut in its middle.
  #[serde(default)]
  pub said: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Free {
  pub accounts: Vec<String>,
  /// Somebody has stopped the look, so there may be more.
  pub is_cut_short: bool,
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeOfChat {
  /// `None` for that of the chat itself, for one that the chat has made, and for one whose helper somebody has gone back behind.
  pub helper: Option<u32>,
  #[serde(default)]
  pub name_of_helper: Option<String>,
  #[serde(default)]
  pub made_by_chat: bool,
  pub look: Look,
}
