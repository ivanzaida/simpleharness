use std::collections::BTreeMap;

use simpleharness_link::chat::{ChatId, Now, What};
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Refusal, Reply, With};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind, Helped, HelperNews};
use simpleharness_link::worktree::{
  Beginning, Busy, Contents, Found, InProject, Kept, Look, MadeWithGit, Names, Obstacle, Stage, Stand, Worktree,
  WorktreeId, Worktrees,
};

use super::conversation::{Conversation, name_of_helper};
use super::world::{Answer, World};

pub const COMMIT: &str = "326f4f79c0de0000000000000000000000000000";
const LATER: &str = "8597913ec0de0000000000000000000000000000";

#[derive(Clone)]
pub struct Tree {
  pub worktree: Worktree,
  pub stand: Stand,
  pub helper: Option<(ChatId, u32)>,
  pub made_by: Option<ChatId>,
}

#[derive(Clone, Default)]
pub struct BesideGit {
  pub made: Vec<(MadeWithGit, Stand)>,
  pub why_not: Option<Obstacle>,
}

fn keyed(told: Told) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: told.whole(),
  }
}

pub fn names(first: &[&str]) -> Names {
  Names {
    count: first.len() as u64,
    first: first.iter().map(|name| (*name).to_owned()).collect(),
  }
}

/// `seen` stands for the files that are not committed, as with the real runner.
pub fn contents(branch: &str, commits: u64, unmerged: u64, uncommitted: &[&str]) -> Contents {
  Contents {
    branch: Some(branch.to_owned()),
    commit: LATER.to_owned(),
    commits,
    unmerged,
    lines: None,
    uncommitted: names(uncommitted),
    ignored: Names::default(),
    unfiltered: Vec::new(),
    seen: format!("seen {uncommitted:?}"),
  }
}

impl World {
  pub fn tree(&mut self, id: WorktreeId) -> &mut Tree {
    let tree = self.trees.iter_mut().find(|tree| tree.worktree.id == id);
    tree.unwrap_or_else(|| panic!("there is no worktree {id}"))
  }

  pub fn holds(&mut self, id: WorktreeId, contents: Contents) {
    self.tree(id).stand = Stand::There(contents);
  }

  pub fn has_worktree(&mut self, id: WorktreeId, chat: ChatId, helper: Option<u32>, contents: Contents) {
    let own = self.chat_mut(chat).expect("the chat is there");
    let branch = contents.branch.clone().unwrap_or_default();
    let worktree = Worktree {
      id,
      stage: Stage::Made,
      folder: format!(r"{}\.simpleharness\worktrees\{branch}", own.listed.project),
      branch,
      from: Beginning {
        branch: Some("main".to_owned()),
        commit: COMMIT.to_owned(),
      },
    };
    if helper.is_none() {
      own.listed.worktree = Some(Box::new(worktree.clone()));
    }
    self.trees.push(Tree {
      worktree,
      stand: Stand::There(contents),
      helper: helper.map(|helper| (chat, helper)),
      made_by: None,
    });
  }

  pub fn has_made(&mut self, id: WorktreeId, chat: ChatId, contents: Contents) {
    let own = self.chat(chat).expect("the chat is there").listed.worktree.clone();
    self.has_worktree(id, chat, None, contents);
    self.chat_mut(chat).expect("the chat is there").listed.worktree = own;
    self.tree(id).made_by = Some(chat);
  }

  pub fn has_made_with_git(&mut self, project: &str, branch: &str, commits: u64) {
    let made = MadeWithGit {
      folder: format!(r"D:\beside\{branch}"),
      branch: Some(branch.to_owned()),
      commit: LATER.to_owned(),
    };
    let stand = Stand::There(contents(branch, commits, commits, &[]));
    let own = self.beside_git.entry(project.to_owned()).or_default();
    own.made.push((made, stand));
  }

  fn owner(&self, tree: &Tree) -> Option<(ChatId, Option<u32>)> {
    let works_in_it = |chat: &&Conversation| {
      let own = chat.listed.worktree.as_ref();
      own.is_some_and(|own| own.id == tree.worktree.id)
    };
    let own = self.chats.iter().find(works_in_it);
    let own = own.map(|chat| (chat.listed.id, None));
    let of_helper = tree.helper.map(|(chat, helper)| (chat, Some(helper)));
    own.or(of_helper).or(tree.made_by.map(|chat| (chat, None)))
  }

  pub(super) fn all_worktrees(&self) -> Vec<Kept> {
    let there = self
      .trees
      .iter()
      .filter(|tree| matches!(tree.worktree.stage, Stage::Making | Stage::Made));
    let kept = there.filter_map(|tree| {
      let (chat, helper) = self.owner(tree)?;
      let own = self.chat(chat)?;
      Some(Kept {
        project: own.listed.project.clone(),
        worktree: tree.worktree.clone(),
        chat,
        name_of_helper: helper.and_then(|helper| name_of_helper(own, helper)),
      })
    });
    let mut kept: Vec<_> = kept.collect();
    kept.sort_by_key(|kept| std::cmp::Reverse(kept.worktree.id));
    kept
  }

  pub(super) fn worktrees_in(&self, project: &str) -> InProject {
    let own = self.all_worktrees().into_iter().filter(|kept| kept.project == project);
    let is_lost = |id| {
      let tree = self.trees.iter().find(|tree| tree.worktree.id == id);
      tree.is_some_and(|tree| matches!(tree.stand, Stand::Gone | Stand::Replaced | Stand::Forgotten { .. }))
    };
    let own = own.map(|kept| Found::Kept {
      worktree: kept.worktree.id,
      is_lost: is_lost(kept.worktree.id),
    });
    let beside = self.beside_git.get(project).cloned().unwrap_or_default();
    let made = beside.made.into_iter().map(|(made, _)| Found::MadeWithGit(made));
    InProject {
      all: own.chain(made).collect(),
      why_not_all: beside.why_not,
    }
  }

  pub(super) fn look_at_made_with_git(&self, project: &str, folder: &str) -> Answer {
    let beside = self.beside_git.get(project);
    let made = beside.and_then(|beside| beside.made.iter().find(|(made, _)| made.folder == folder));
    let stand = made.map_or(Stand::Gone, |(_, stand)| stand.clone());
    Ok(Reply::MadeWithGit(Box::new(stand)))
  }

  pub(super) fn can_have_worktrees(&self, project: &str) -> Worktrees {
    let known = self.can_have.get(project).cloned();
    known.unwrap_or_else(|| {
      let around = self.surroundings.get(project);
      match around.and_then(|around| around.branch.clone()) {
        Some(branch) => Worktrees::Possible {
          from: Beginning {
            branch: Some(branch),
            commit: COMMIT.to_owned(),
          },
          uncommitted: 0,
        },
        None => Worktrees::Impossible(Obstacle::NoRepository),
      }
    })
  }

  pub(super) fn wants_worktree(&mut self, chat: ChatId) -> Result<(), Refusal> {
    let next = self.trees.iter().map(|tree| tree.worktree.id).max().unwrap_or(0) + 1;
    let own = self.chat_mut(chat)?;
    let worktree = Worktree {
      id: next,
      stage: Stage::Wanted,
      folder: String::new(),
      branch: String::new(),
      from: Beginning::default(),
    };
    own.listed.worktree = Some(Box::new(worktree.clone()));
    self.trees.push(Tree {
      worktree,
      stand: Stand::NotMade,
      helper: None,
      made_by: None,
    });
    Ok(())
  }

  fn of_chat(&mut self, chat: ChatId, change: impl FnOnce(&mut Worktree)) {
    let own = self.chat_mut(chat).expect("the chat is there");
    let worktree = own.listed.worktree.as_mut().expect("it has a worktree");
    change(worktree);
    let (id, worktree) = (worktree.id, (**worktree).clone());
    self.tree(id).worktree = worktree;
  }

  pub(super) fn is_making_worktree(&mut self, chat: ChatId) {
    self.of_chat(chat, |worktree| worktree.stage = Stage::Making);
  }

  pub fn makes_worktree(&mut self, chat: ChatId, branch: &str) {
    let project = self.chat(chat).expect("the chat is there").listed.project.clone();
    self.of_chat(chat, |worktree| {
      worktree.stage = Stage::Made;
      worktree.folder = format!(r"{project}\.simpleharness\worktrees\{branch}");
      branch.clone_into(&mut worktree.branch);
      worktree.from = Beginning {
        branch: Some("main".to_owned()),
        commit: COMMIT.to_owned(),
      };
    });
    let own = self.chat_mut(chat).expect("the chat is there");
    let id = own.listed.worktree.as_ref().expect("it has a worktree").id;
    own.worktree_is_there();
    self.holds(id, contents(branch, 0, 0, &[]));
  }

  pub fn cannot_make_worktree(&mut self, chat: ChatId, why: Option<Refusal>) {
    self.of_chat(chat, |worktree| worktree.stage = Stage::Wanted);
    self
      .chat_mut(chat)
      .expect("the chat is there")
      .worktree_comes_to_nothing(why);
  }

  fn chats_in(&self, id: WorktreeId) -> Vec<ChatId> {
    let of_helper = self.trees.iter().find(|tree| tree.worktree.id == id);
    let of_helper = of_helper.and_then(|tree| Some(tree.helper?.0));
    let own = self.chats.iter().filter(|chat| {
      let worktree = chat.listed.worktree.as_ref();
      worktree.is_some_and(|worktree| worktree.id == id)
    });
    let made_by = self.trees.iter().find(|tree| tree.worktree.id == id);
    let made_by = made_by.and_then(|tree| tree.made_by);
    own.map(|chat| chat.listed.id).chain(of_helper).chain(made_by).collect()
  }

  pub(super) fn look(&self, id: WorktreeId) -> Result<Look, Refusal> {
    let tree = self.trees.iter().find(|tree| tree.worktree.id == id);
    let tree = tree.ok_or_else(|| keyed(told!("worktree.gone")))?;
    let chats = self.chats_in(id);
    let busy = chats.iter().find_map(|id| {
      let chat = self.chat(*id)?;
      match tree.helper {
        Some((_, helper)) => chat.busy_helper(helper),
        None if tree.worktree.stage == Stage::Making => Some(Busy::Making),
        None if tree.made_by.is_some() && chat.listed.now == Now::Idle => None,
        None => match (chat.listed.now, chat.shown().commands) {
          (Now::Working, _) => Some(Busy::Working),
          (Now::Waiting, _) => Some(Busy::WaitsForPerson),
          (Now::Idle, 0) => None,
          (Now::Idle, commands) => Some(Busy::Commands(commands)),
        },
      }
    });
    Ok(Look {
      worktree: tree.worktree.clone(),
      stand: tree.stand.clone(),
      chats,
      busy,
    })
  }

  pub(super) fn worktrees_of_chat(&self, chat: ChatId) -> Result<Vec<WorktreeOfChat>, Refusal> {
    let own = self.trees.iter().filter(|tree| match tree.helper {
      Some((of, _)) => of == chat,
      None => self.chats_in(tree.worktree.id).contains(&chat),
    });
    let own = own.filter(|tree| matches!(tree.worktree.stage, Stage::Making | Stage::Made));
    own
      .map(|tree| {
        Ok(WorktreeOfChat {
          helper: tree.helper.map(|(_, helper)| helper),
          name_of_helper: tree
            .helper
            .and_then(|(chat, helper)| name_of_helper(self.chat(chat)?, helper)),
          made_by_chat: tree.made_by == Some(chat),
          look: self.look(tree.worktree.id)?,
        })
      })
      .collect()
  }

  fn can_go(&self, id: WorktreeId, seen: &str) -> Result<(), Refusal> {
    let own = match self.look(id)?.stand {
      Stand::There(contents) => contents.seen,
      Stand::Forgotten { unseen: Some(unseen) } | Stand::Unseen { unseen, .. } => unseen,
      Stand::Forgotten { unseen: None } => {
        return Err(keyed(told!("worktree.forgotten", folder = String::new())));
      }
      Stand::Unknown(_) => return Err(keyed(told!("worktree.git_ended"))),
      Stand::NotMade | Stand::Gone | Stand::Replaced => return Ok(()),
    };
    match own == seen {
      true => Ok(()),
      false => Err(keyed(told!("worktree.changed_since"))),
    }
  }

  pub(super) fn removes(&mut self, id: WorktreeId, seen: &str) -> Answer {
    if self.look(id)?.busy.is_some() {
      return Err(keyed(told!("worktree.busy")));
    }
    self.can_go(id, seen)?;
    self.is_removed(id);
    Ok(Reply::WorktreeRemoved(Vec::new()))
  }

  pub(super) fn forgets(&mut self, id: WorktreeId) -> Answer {
    match self.look(id)?.stand {
      Stand::Gone | Stand::Replaced => self.is_removed(id),
      _ => return Err(keyed(told!("worktree.changed_since"))),
    }
    Ok(Reply::Done)
  }

  fn is_removed(&mut self, id: WorktreeId) {
    let tree = self.tree(id);
    tree.worktree.stage = Stage::Removed;
    tree.stand = Stand::Gone;
    self.tells_the_chats(id);
  }

  fn tells_the_chats(&mut self, id: WorktreeId) {
    let worktree = self.tree(id).worktree.clone();
    let own = self.chats.iter_mut().filter_map(|chat| chat.listed.worktree.as_mut());
    for own in own.filter(|own| own.id == id) {
      **own = worktree.clone();
    }
  }

  pub(super) fn restores(&mut self, id: WorktreeId) -> Answer {
    self.look(id)?;
    let tree = self.tree(id);
    let branch = tree.worktree.branch.clone();
    tree.worktree.stage = Stage::Made;
    tree.stand = Stand::There(contents(&branch, 0, 0, &[]));
    self.tells_the_chats(id);
    Ok(Reply::Done)
  }

  pub(super) fn deletes(&mut self, chat: ChatId, seen: &BTreeMap<WorktreeId, String>) -> Answer {
    let own = self.worktrees_of_chat(chat)?;
    let going = own.iter().filter(|own| own.look.chats.len() <= 1);
    let going: Vec<_> = going.map(|own| own.look.worktree.id).collect();
    for id in &going {
      let seen = seen.get(id).ok_or_else(|| keyed(told!("worktree.goes_with_chat")))?;
      self.can_go(*id, seen)?;
    }
    self.trees.retain(|tree| !going.contains(&tree.worktree.id));
    self.chats.retain(|other| other.listed.id != chat);
    Ok(Reply::Done)
  }

  pub(super) fn lets_helper_go_on(&mut self, chat: ChatId, helper: u32, with: Option<&With>) -> Answer {
    let by = with.map(|with| self.begun(with)).transpose()?;
    let chat = self.chat_mut(chat)?;
    let name = name_of_helper(chat, helper).unwrap_or_default();
    let ended = chat.entries.iter().rev().find_map(|entry| match &entry.what {
      What::Helped(Helped { helper: own, what }) if *own == helper => match what {
        HelperNews::Ended(how) => Some(Some(how.clone())),
        HelperNews::Begun { .. } => Some(None),
        _ => None,
      },
      _ => None,
    });
    match ended {
      None => return Err(keyed(told!("helper.gone"))),
      Some(None) => return Err(keyed(told!("helper.works", name))),
      Some(Some(Ended::Done)) => return Err(keyed(told!("helper.done", name))),
      Some(Some(_)) => {}
    }
    chat.goes_on_helping(helper, by);
    Ok(Reply::Done)
  }
}

impl Conversation {
  fn busy_helper(&self, helper: u32) -> Option<Busy> {
    if self.asks_for_helper(helper) {
      return Some(Busy::WaitsForPerson);
    }
    self.is_helping(helper).then_some(Busy::Working)
  }
}
