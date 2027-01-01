use serde::{Deserialize, Serialize};

use crate::changes::Lines;
use crate::chat::ChatId;

/// Never given twice.
pub type WorktreeId = u64;

/// As it is saved, for nobody looks at the disk for the list of chats. How it stands comes with
/// [`Ask::LookAtWorktree`](crate::messages::Ask::LookAtWorktree). A chat that begins from another one works in the same, and so do its
/// helpers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
  pub id: WorktreeId,
  pub stage: Stage,
  /// Where the chat works. Of a project that is only a folder of its repository it is this folder in the worktree.
  /// Empty until it is made, like the branch.
  pub folder: String,
  /// Its own. An agent can have gone to another one since: see [`Contents::branch`].
  pub branch: String,
  pub from: Beginning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
  /// The first message makes it.
  Wanted,
  /// Takes minutes in a large repository. The message waits as [`Goes::Now`](crate::chat::Goes::Now) meanwhile, and
  /// [`Ask::Stop`](crate::messages::Ask::Stop) leaves nothing of it.
  Making,
  Made,
  Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beginning {
  /// `None` if the project was at no branch, or if another commit was wanted.
  pub branch: Option<String>,
  /// Its whole number. Until the worktree is made it is what was asked for, or empty for where the project is at by then.
  pub commit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Worktrees {
  Possible {
    from: Beginning,
    /// So many files of the project are not in it. Neither is what git ignores.
    uncommitted: u64,
  },
  Impossible(Obstacle),
}

/// The texts are as on the disk: put them through [`written_out`](crate::visible::written_out) before they are shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
  GitNotInstalled,
  NoRepository,
  /// Also if there are commits, but nothing of the project's folder is in the last one.
  NoCommit {
    branch: Option<String>,
  },
  /// It has no files of its own.
  Bare,
  /// The folder belongs to another account of this computer, and git leaves such a repository alone until the person says
  /// otherwise in the settings of git.
  OfSomebodyElse {
    folder: String,
  },
  /// This file, link or folder leads git to a network share, or cannot be followed. So git was asked nothing.
  OnTheNetwork {
    file: String,
  },
  /// Git knows a file by this name, and none on Windows can be called so, or it would lie outside of the folder. What is not UTF-8
  /// in it is U+FFFD here.
  ImpossibleName {
    name: String,
  },
  /// For so long that nobody waits for it any more.
  DoesNotAnswer,
  /// In the words of git or of Windows.
  Fault {
    said: String,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
  pub worktree: Worktree,
  pub stand: Stand,
  /// All that work in it, themselves or with a helper, and those that have made it with `worktree_add`. If one of several is deleted, it stays.
  pub chats: Vec<ChatId>,
  /// It cannot be removed as long as this goes on.
  pub busy: Option<Busy>,
}

/// One that the app has made, and that is there or being made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
  pub project: String,
  pub worktree: Worktree,
  /// If several have it, the one that works in it itself, and of those the first.
  pub chat: ChatId,
  /// `None` if the chat itself works in it or has made it, and for one whose helper somebody has gone back behind.
  pub name_of_helper: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InProject {
  /// The newest first.
  pub all: Vec<Found>,
  /// Then those that were made with git are missing in `all`.
  pub why_not_all: Option<Obstacle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
  Kept {
    worktree: WorktreeId,
    /// Its folder is gone, or is no longer this worktree.
    is_lost: bool,
  },
  MadeWithGit(MadeWithGit),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeWithGit {
  pub folder: String,
  /// `None` if it is at none.
  pub branch: Option<String>,
  pub commit: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Busy {
  Making,
  Working,
  WaitsForPerson,
  Commands(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
  NotMade,
  There(Contents),
  /// Removed, moved or deleted. [`Ask::RestoreWorktree`](crate::messages::Ask::RestoreWorktree) helps with this and the next
  /// two.
  Gone,
  /// Something else lies there by now, which is left as it is.
  Replaced,
  /// Its files are there, but git has forgotten it.
  Forgotten {
    /// `None` if it can be restored, and then it is not removed before that. Otherwise all that is in it goes, and nobody can say
    /// what of that is not committed. Whoever has it removed all the same gives this back as [`Contents::seen`].
    unseen: Option<String>,
  },
  /// Its files are there, but for this reason nobody can say what of them is not committed, and restoring does not help. It is
  /// removed as above.
  Unseen {
    why: Obstacle,
    unseen: String,
  },
  Unknown(Obstacle),
}

/// The names of branches and files are as on the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
  /// `None` if it is at none, as in the middle of a rebase.
  pub branch: Option<String>,
  pub commit: String,
  /// Since it began.
  pub commits: u64,
  /// Of all that are on it, those that are on no other branch and on none of another computer.
  pub unmerged: u64,
  /// Since it began, with what is not committed. `None` if they could not be counted.
  pub lines: Option<Lines>,
  pub uncommitted: Names,
  /// Lost with the folder as well.
  pub ignored: Names,
  /// These are in it as git keeps them, for a program has to make the real files of them, and none is run without asking.
  pub unfiltered: Vec<Unfiltered>,
  /// Stands for all that is not committed, with what is ignored. Whoever has it removed gives this back, and is refused if something
  /// has been added that the person was not told of.
  pub seen: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names {
  pub count: u64,
  /// The first of them, from the top of the repository on. A folder ends with a slash.
  pub first: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unfiltered {
  /// As the settings of git call it, such as `lfs`.
  pub filter: String,
  pub files: u64,
}
