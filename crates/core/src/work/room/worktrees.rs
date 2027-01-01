use std::path::Path;
use std::sync::{Arc, Weak};

use simpleharness_link::worktree::{Contents, Look, Names, Stand, WorktreeId};
use tokio_util::sync::CancellationToken;

use super::kit::Kit;
use crate::conversation::cover_or_why;
use crate::tools::approval::Need;
use crate::tools::door::Asks;
use crate::tools::in_worktrees::keep_empty;
use crate::tools::path::shortened;
use crate::tools::tool::{Answer, Work};
use crate::tools::worktree::OwnWorktrees;
use crate::work::rooms::Rooms;
use crate::worktrees::of_chats::{CheckedOut, MadeByChat, instead_of};
use crate::worktrees::table::{Row, Stage};
use crate::worktrees::{WorktreeError, Worktrees};

const MOST_FILES: usize = 20;
const BROKE: &str = "The tool broke because of a fault in simpleharness. Tell the user.";

pub struct MadeHere(pub Arc<Kit>);

impl OwnWorktrees for MadeHere {
  fn add(&self, branch: String) -> Work {
    Box::pin(add(self.0.clone(), branch))
  }

  fn delete(&self, branch: String, asks: Asks) -> Work {
    Box::pin(delete(self.0.clone(), branch, asks))
  }
}

#[derive(PartialEq, Eq)]
struct Lost {
  seen: String,
  branch: Option<String>,
  commit: String,
  unmerged: u64,
  is_something: bool,
}

impl Lost {
  /// `None` if nobody can tell, and it is not to be deleted before that.
  fn with(stand: &Stand) -> Option<Self> {
    let unseen = |seen: &String, is_something| Self {
      seen: seen.clone(),
      branch: None,
      commit: String::new(),
      unmerged: 0,
      is_something,
    };
    Some(match stand {
      Stand::There(contents) => {
        let Contents {
          seen,
          branch,
          commit,
          unmerged,
          uncommitted,
          ignored,
          ..
        } = contents;
        Self {
          seen: seen.clone(),
          branch: branch.clone(),
          commit: commit.clone(),
          unmerged: *unmerged,
          is_something: *unmerged > 0 || uncommitted.count > 0 || ignored.count > 0,
        }
      }
      Stand::Unseen { unseen: seen, .. } | Stand::Forgotten { unseen: Some(seen) } => unseen(seen, true),
      Stand::NotMade | Stand::Gone | Stand::Replaced => unseen(&String::new(), false),
      Stand::Forgotten { unseen: None } | Stand::Unknown(_) => return None,
    })
  }
}

fn in_words(error: &WorktreeError) -> String {
  error.told().whole().sentence
}

/// Goes on to its end when the call is given up, so that nothing is left half done before the next start.
async fn to_its_end<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T, String> {
  tokio::spawn(work).await.map_err(|error| {
    tracing::error!(%error, "a worktree could not be made or deleted");
    BROKE.to_owned()
  })
}

async fn add(kit: Arc<Kit>, name: String) -> Result<Answer, String> {
  if let Some(instead) = instead_of(&name) {
    return Err(format!(
      "`{}` cannot be the name of a worktree. A name has small letters of ASCII and digits with single hyphens between them, 2 to 40 \
       characters, and is nothing that git or Windows takes for something else, such as `head`, `con` or the number of a commit. \
       Nothing was made. `{instead}` would do.",
      shortened(&name)
    ));
  }
  let is_there = kit.has_its_folder().await;
  is_there.map_err(|gone| format!("Nothing was made. {}", gone.told.whole().sentence))?;
  let given_up = CancellationToken::new();
  let _until_the_end = given_up.clone().drop_guard();
  let make = {
    let (kit, name) = (kit.clone(), name.clone());
    async move {
      let worktrees = &kit.parts().worktrees;
      let made = worktrees
        .make_for_chat(kit.chat, &kit.project, &kit.folder, &name, &given_up)
        .await?;
      if let Err(error) = kit.knows_what_it_made().await {
        tracing::warn!(why = error.told.sentence, "a new worktree asks like any other folder");
      }
      Ok(made)
    }
  };
  match to_its_end(make).await? {
    Ok(made) => Ok(told(&kit.parts().worktrees, made).await.into()),
    Err(WorktreeError::NameTaken { .. }) => Err(is_taken(&kit, &name).await),
    Err(error) => Err(format!("No worktree was made: {}", in_words(&error))),
  }
}

async fn is_taken(kit: &Kit, name: &str) -> String {
  let own = kit.parts().worktrees.of_chat(kit.chat).await.unwrap_or_default();
  let own = own.iter().rfind(|row| row.stage == Stage::Made && row.branch == name);
  match own {
    Some(own) => format!(
      "This chat has made the worktree `{name}` already, in `{}`. Nothing was done: go on in that one, or take another name.",
      own.shown().folder
    ),
    None => {
      format!(
        "The name `{name}` is taken: a branch, a tag or a folder has it already. Nothing was made. Take another name."
      )
    }
  }
}

async fn told(worktrees: &Worktrees, MadeByChat { row, uncommitted }: MadeByChat) -> String {
  let folder = row.shown().folder;
  let mut told = format!(
    "The worktree is in `{folder}`, on the new branch `{}`, which begins at the commit {}. You still work in your own folder: name this \
     one in the paths of the file tools and as `workdir` of `run_command`.",
    row.branch, row.began
  );
  match uncommitted.count {
    0 => told += "\n\nEverything in your folder is committed, so only what git ignores is not in it.",
    1 => {
      told += &format!(
        "\n\nNot in it is what git ignores, and 1 file of your folder that is not committed: {}.",
        listed(&uncommitted)
      );
    }
    count => {
      told += &format!(
        "\n\nNot in it is what git ignores, and {count} files of your folder that are not committed: {}.",
        listed(&uncommitted)
      );
    }
  }
  match worktrees.stand(&row).await {
    Ok(Stand::There(Contents { unfiltered, .. })) => {
      for of in unfiltered {
        let how = match &*of.filter {
          "lfs" => " Run `git lfs pull` in there to get the real ones.",
          _ => "",
        };
        told += &format!(
          "\n\nStill as git keeps them are {} files in it, which the filter `{}` has to make.{how}",
          of.files, of.filter
        );
      }
    }
    _ => told += "\n\nGit did not say whether files in it have still to be made by a filter, such as LFS.",
  }
  told
}

fn listed(names: &Names) -> String {
  let mut shown: Vec<_> = names
    .first
    .iter()
    .take(MOST_FILES)
    .map(|name| format!("`{}`", shortened(name)))
    .collect();
  let more = names.count.saturating_sub(shown.len() as u64);
  if more > 0 {
    shown.push(format!("and {more} more"));
  }
  shown.join(", ")
}

async fn delete(kit: Arc<Kit>, branch: String, asks: Asks) -> Result<Answer, String> {
  let id = find(&kit, &branch).await?;
  let worktrees = &kit.parts().worktrees;
  let failed = |error: WorktreeError| format!("It was not deleted: {}", in_words(&error));
  let mut agreed = None;
  loop {
    let row = worktrees.row(id).await.map_err(failed)?;
    let Some(nobody) = keep_empty(row.top.as_ref()) else {
      nobody_works_in(&kit, &row)?;
      return Err("It was not deleted: a tool is just at work in it. Try it again once that is over.".into());
    };
    nobody_works_in(&kit, &row)?;
    let stand = worktrees.stand(&row).await.map_err(failed)?;
    let Some(lost) = Lost::with(&stand) else {
      let why = worktrees.can_go(id, "").await.err();
      let why = why.map_or_else(|| "Git did not say what is in it.".into(), |why| in_words(&why));
      return Err(format!("It was not deleted: {why}"));
    };
    if lost.is_something && agreed.as_ref() != Some(&lost) {
      let look = Look {
        worktree: worktrees.row(id).await.map_err(failed)?.shown(),
        stand,
        chats: worktrees.chats(id).await.map_err(failed)?,
        busy: None,
      };
      // They can take hours to answer.
      drop(nobody);
      asks.allow(Need::DeleteWorktree(Box::new(look))).await?;
      agreed = Some(lost);
      continue;
    }
    let remove = {
      let (worktrees, seen) = (worktrees.clone(), lost.seen);
      async move {
        let _nobody = nobody;
        worktrees.remove(id, &seen).await
      }
    };
    match to_its_end(remove).await? {
      Ok(stay) => {
        let chats = worktrees.chats(id).await.unwrap_or_default();
        kit.chats().refresh_open_changes(&chats);
        return Ok(is_deleted(&branch, &stand, &stay).into());
      }
      Err(WorktreeError::ChangedSince) => {}
      Err(error) => return Err(failed(error)),
    }
  }
}

fn is_deleted(branch: &str, stand: &Stand, stay: &[String]) -> String {
  let mut told = match stand {
    Stand::Gone => {
      format!("The folder of the worktree `{branch}` was gone already, and the chat no longer counts it as there.")
    }
    Stand::Replaced => format!(
      "Something else lies in the folder of the worktree `{branch}` by now, which was left as it is. The chat no longer counts the \
       worktree as there."
    ),
    _ => format!("The worktree `{branch}` is deleted."),
  };
  told += &match stay {
    [] => " No commit is lost with it.".to_owned(),
    [branch] => format!(" The branch `{branch}` stays, for it has commits that are merged nowhere."),
    branches => {
      let branches: Vec<_> = branches.iter().map(|branch| format!("`{branch}`")).collect();
      format!(
        " The branches {} stay, for they have commits that are merged nowhere.",
        branches.join(" and ")
      )
    }
  };
  told
}

fn nobody_works_in(kit: &Kit, row: &Row) -> Result<(), String> {
  let rooms = kit.parts().rooms.get().and_then(Weak::upgrade);
  let rooms: Arc<Rooms> = rooms.ok_or("This conversation is closed.")?;
  let top = Path::new(&row.top);
  if row.top.is_empty() {
    return Ok(());
  }
  match rooms.all_running_below(top, &[]) {
    0 => {}
    1 => {
      return Err(
        "It was not deleted: a command still runs in it. Stop it with `stop_task`, or wait until it has ended.".into(),
      );
    }
    many => {
      return Err(format!(
        "It was not deleted: {many} commands still run in it. Stop them with `stop_task`, or wait until they have ended."
      ));
    }
  }
  match rooms.helper_in(top, &[]) {
    Some((chat, helper)) if chat == kit.chat => Err(format!(
      "It was not deleted: helper {helper} works in it. Wait until it is done, or stop it with `helpers`."
    )),
    // Its number is not told, for it can be one of another project.
    Some(_) => Err("It was not deleted: a helper of another chat works in it.".into()),
    None => Ok(()),
  }
}

/// An agent can have given the branch another name since, and somebody else one of the old name.
async fn find(kit: &Kit, branch: &str) -> Result<WorktreeId, String> {
  let worktrees = &kit.parts().worktrees;
  let failed = |error: WorktreeError| format!("Nothing was deleted: {}", in_words(&error));
  let checked_out = worktrees
    .checked_out(&kit.project, branch)
    .await
    .unwrap_or_else(|error| {
      tracing::debug!(%error, "git does not say where a branch is");
      None
    });
  let is_there = |row: &Row| matches!(row.stage, Stage::Making | Stage::Made);
  let is_at = |row: &Row| match &checked_out {
    Some(CheckedOut::InAWorktree(top)) => is_same(top, row.top.as_ref()),
    Some(CheckedOut::InTheRepository(_)) => false,
    None => row.branch == branch,
  };
  let mut own = worktrees.of_chat(kit.chat).await.map_err(failed)?;
  own.retain(is_there);
  // Git can have put another one in the folder of one that was removed without us.
  let is_other = async |row: &Row| checked_out.is_some() && worktrees.is_replaced(row).await.unwrap_or(false);
  for row in own.iter().rev().filter(|row| is_at(row)) {
    if !is_other(row).await {
      return Ok(row.id);
    }
  }
  let whose = match &checked_out {
    Some(CheckedOut::InTheRepository(top)) => format!(
      "`{}` is the branch of the repository's own folder, `{}`, and that is no worktree",
      shortened(branch),
      top.display()
    ),
    _ => {
      let there = worktrees.there().await.map_err(failed)?;
      let of_project = |row: &&Row| checked_out.is_some() || row.project == kit.project;
      let mut found = None;
      for row in there.iter().filter(of_project).filter(|row| is_at(row)) {
        if found.is_none() && !is_other(row).await {
          found = Some(row);
        }
      }
      match (found, &checked_out) {
        (Some(row), _) => of_somebody_else(kit, row, branch).await.map_err(failed)?,
        (None, Some(CheckedOut::InAWorktree(top))) => format!(
          "The worktree `{}`, in `{}`, was made with git and not by simpleharness",
          shortened(branch),
          top.display()
        ),
        (None, _) => format!("There is no worktree with the branch `{}`", shortened(branch)),
      }
    }
  };
  let own: Vec<_> = own.iter().map(|row| format!("`{}`", row.branch)).collect();
  let own = match own.is_empty() {
    true => "This chat has none.".into(),
    false => format!("This chat has made {}.", own.join(", ")),
  };
  Err(format!(
    "{whose}. Nothing was deleted: `worktree_delete` takes only what `worktree_add` has made in this chat. {own}"
  ))
}

async fn of_somebody_else(kit: &Kit, row: &Row, branch: &str) -> Result<String, WorktreeError> {
  let worktrees = &kit.parts().worktrees;
  let branch = shortened(branch);
  if row.project != kit.project {
    return Ok(format!("The worktree `{branch}` belongs to another project"));
  }
  if kit.worktree.as_ref().is_some_and(|own| own.id == row.id) {
    return Ok(format!("`{branch}` is the worktree that this chat itself works in"));
  }
  let helpers = worktrees.helpers_with(row.id).await?;
  if let Some(own) = helpers.iter().find(|of| of.chat == kit.chat) {
    return Ok(match own.helper {
      Some(helper) => format!("The worktree `{branch}` belongs to helper {helper} of this chat"),
      None => format!("The worktree `{branch}` belongs to an earlier helper of this chat"),
    });
  }
  let Some(chat) = worktrees.chats(row.id).await?.first().copied() else {
    return Ok(format!("The worktree `{branch}` belongs to no chat any more"));
  };
  let title = kit
    .chats()
    .listed(chat)
    .await
    .map(|chat| chat.title)
    .unwrap_or_default();
  let title = cover_or_why(kit.chat_history.cover().await)(title);
  Ok(match helpers.is_empty() {
    true => format!("The worktree `{branch}` belongs to chat {chat}, {title:?}"),
    false => format!("The worktree `{branch}` belongs to a helper of chat {chat}, {title:?}"),
  })
}

fn is_same(one: &Path, other: &Path) -> bool {
  one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
}
