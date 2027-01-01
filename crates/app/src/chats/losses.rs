use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Busy, Contents, Look, Stand, WorktreeId};
use simpleharness_ui::dialog::refused;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::worktree::{Deleted, LostFile, LostFiles, Why};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::side::worktree::{busy, name, whole, why_not};

#[derive(Clone, PartialEq)]
pub enum Told<T> {
  NotYet,
  Is(T),
  No(Refusal),
}

struct Said<T> {
  told: Told<T>,
  asked: u64,
  answered: u64,
}

/// In one signal, or a frame could have the new answer with the name that the button had before it.
pub struct Asked<T: Clone + Send + Sync + 'static>(Signal<Said<T>>);

impl<T: Clone + Send + Sync + 'static> Clone for Asked<T> {
  fn clone(&self) -> Self {
    Self(self.0.clone())
  }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Asked<T> {
  pub fn new() -> Self {
    Self(Signal::new(Said {
      told: Told::NotYet,
      asked: 0,
      answered: 0,
    }))
  }

  pub fn asks(&self, desk: &Desk, ask: Ask, read: fn(Reply) -> Option<T>) {
    let mut number = 0;
    self.0.update(|said| {
      said.asked += 1;
      number = said.asked;
    });
    let (known, own) = (desk.known.clone(), self.0.clone());
    // A window that is closed waits for no look.
    desk.runtime().spawn(async move {
      let told = match known.ask(ask).await {
        Ok(reply) => read(reply).map(Told::Is),
        Err(refusal) => Some(Told::No(refusal)),
      };
      if let Some(told) = told {
        own.update(|said| {
          if said.asked == number {
            (said.told, said.answered) = (told, number);
          }
        });
      }
    });
  }

  pub fn told(&self) -> Told<T> {
    self.0.with(|said| said.told.clone())
  }

  /// `false` as well while the runner is asked once more, when `told` still has the answer before.
  pub fn is_there(&self) -> bool {
    self
      .0
      .with(|said| matches!(said.told, Told::Is(_)) && said.answered == said.asked)
  }

  /// It belongs into the name of the button that takes what was told: a press that was meant for the answer before does not
  /// count for this one.
  pub fn number_of_answer(&self) -> u64 {
    self.0.with(|said| said.answered)
  }
}

pub fn has_grown(errand: &Errand) -> bool {
  let refused = errand.refused();
  let why = refused
    .as_ref()
    .and_then(|refusal| refusal.told.key.strip_prefix("worktree."));
  matches!(why, Some("changed_since" | "goes_with_chat"))
}

#[derive(Default)]
pub struct Losses {
  pub files: Vec<LostFile>,
  pub count: usize,
  pub cannot_be_named: Vec<Arc<str>>,
  pub in_the_way: Vec<Arc<str>>,
  pub seen: BTreeMap<WorktreeId, String>,
}

impl Losses {
  pub fn of<'l>(words: &Words, looks: impl IntoIterator<Item = &'l Look>, names_the_branch: bool) -> Self {
    let mut losses = Self::default();
    for look in looks {
      let own = name(&look.worktree, Some(look));
      let branch = written_out(&own);
      let branch = ("branch", &*branch);
      let seen = match &look.stand {
        Stand::There(contents) => {
          let named = contents.uncommitted.first.iter().map(|file| LostFile {
            branch: names_the_branch.then(|| own.clone()),
            path: file.as_str().into(),
          });
          losses.files.extend(named);
          losses.count += whole(contents.uncommitted.count);
          contents.seen.clone()
        }
        Stand::Unseen { why, unseen } => {
          let why = why_not(words, why);
          let says = words.t_args("worktrees.lost_unseen_because", [branch, ("why", &*why)]);
          losses.cannot_be_named.push(says);
          unseen.clone()
        }
        Stand::Forgotten { unseen: Some(unseen) } => {
          losses
            .cannot_be_named
            .push(words.t_args("worktrees.lost_unseen", [branch]));
          unseen.clone()
        }
        Stand::Forgotten { unseen: None } => {
          losses
            .in_the_way
            .push(words.t_args("worktrees.restore_it_first", [branch]));
          continue;
        }
        Stand::Unknown(why) => {
          losses.in_the_way.push(why_not(words, why));
          continue;
        }
        Stand::NotMade | Stand::Gone | Stand::Replaced => String::new(),
      };
      losses.seen.insert(look.worktree.id, seen);
    }
    losses
  }

  pub fn drawn(&self, id: &str) -> Vec<Element> {
    let files = (self.count > 0).then(|| {
      Element::from(LostFiles {
        id: id.into(),
        why: Why::NotCommitted,
        files: self.files.as_slice().into(),
        count: self.count,
      })
    });
    let says = self.cannot_be_named.iter().chain(&self.in_the_way);
    says.map(|says| Element::from(refused(says))).chain(files).collect()
  }
}

/// `None` if nothing is on its branch that the project did not have.
pub fn commits(words: &Words, look: &Look) -> Option<Arc<str>> {
  let Stand::There(Contents { unmerged, commits, .. }) = &look.stand else {
    return None;
  };
  match (unmerged, commits) {
    (0, 0) => None,
    (0, _) => Some(words.t("worktree.merged")),
    (unmerged, _) => Some(words.t_count("worktree.commits", whole(*unmerged))),
  }
}

pub fn deleted(words: &Words, own: &WorktreeOfChat) -> Deleted {
  let look = &own.look;
  let branch = name(&look.worktree, Some(look));
  let named = own.name_of_helper.as_ref().filter(|named| ***named != *branch);
  let helper = |named: &String| words.t_args("worktrees.delete.of_helper", [("name", written_out(named))]);
  let detail = match &look.stand {
    Stand::Gone => Some(words.t("worktrees.gone")),
    Stand::Replaced => Some(words.t("worktrees.replaced")),
    Stand::Forgotten { .. } => Some(words.t("worktrees.forgotten")),
    Stand::Unseen { .. } | Stand::Unknown(_) => Some(words.t("worktrees.unseen")),
    // What runs in the others stands beside the chat.
    Stand::There(_) | Stand::NotMade => named.map(helper).or_else(|| match own.helper.and(look.busy) {
      Some(is_busy) => Some(busy(words, is_busy)),
      None => own.name_of_helper.as_ref().map(helper),
    }),
  };
  Deleted {
    branch,
    detail,
    note: commits(words, look),
  }
}

pub fn works(look: &Look) -> bool {
  matches!(look.busy, Some(Busy::Working | Busy::WaitsForPerson | Busy::Making))
}

pub fn unmerged(look: &Look) -> u64 {
  match &look.stand {
    Stand::There(contents) => contents.unmerged,
    _ => 0,
  }
}

pub fn commits_stay(words: &Words, unmerged: u64, on_a_branch: bool) -> Option<Arc<str>> {
  let key = match on_a_branch {
    true => "worktrees.delete.commits_stay",
    false => "worktrees.delete.commits_get_a_branch",
  };
  (unmerged > 0).then(|| words.t_count(key, whole(unmerged)))
}

/// In the middle of a rebase it is at none, and its commits get a new one.
pub fn is_at_a_branch(look: &Look) -> bool {
  !matches!(&look.stand, Stand::There(Contents { branch: None, .. }))
}
