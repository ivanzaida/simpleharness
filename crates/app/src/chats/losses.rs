use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Busy, Contents, Look, Stand, WorktreeId};
use simpleharness_ui::dialog::refused;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::row;
use simpleharness_ui::signals::set;
use simpleharness_ui::worktree::LostFiles;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::side::worktree::{busy, name, whole, why_not};

/// Something was added since the person was told what would be lost, so the question has to be put anew.
const GROWN: [&str; 2] = ["worktree.changed_since", "worktree.goes_with_chat"];

#[derive(Clone, PartialEq)]
pub enum Told<T> {
  NotYet,
  Is(T),
  No(Refusal),
}

/// What the runner says of it just now. Nothing may be deleted before it is there, nor while it is asked again.
pub struct Asked<T: Clone + Send + Sync + 'static> {
  told: Signal<Told<T>>,
  is_asked: Signal<bool>,
  times: Arc<AtomicU64>,
}

impl<T: Clone + Send + Sync + 'static> Clone for Asked<T> {
  fn clone(&self) -> Self {
    Self {
      told: self.told.clone(),
      is_asked: self.is_asked.clone(),
      times: self.times.clone(),
    }
  }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Asked<T> {
  pub fn new() -> Self {
    Self {
      told: Signal::new(Told::NotYet),
      is_asked: Signal::new(true),
      times: Arc::default(),
    }
  }

  pub fn asks(&self, desk: &Desk, ask: Ask, read: fn(Reply) -> Option<T>) {
    let number = self.times.fetch_add(1, Ordering::Relaxed) + 1;
    set(&self.is_asked, true);
    let (known, own) = (desk.known.clone(), self.clone());
    // A window that is closed waits for no look.
    desk.runtime().spawn(async move {
      let told = match known.ask(ask).await {
        Ok(reply) => read(reply).map(Told::Is),
        Err(refusal) => Some(Told::No(refusal)),
      };
      if own.times.load(Ordering::Relaxed) == number
        && let Some(told) = told
      {
        set(&own.told, told);
        set(&own.is_asked, false);
      }
    });
  }

  pub fn told(&self) -> Told<T> {
    self.told.get()
  }

  pub fn is_there(&self) -> bool {
    !self.is_asked.get()
  }

  /// Another one with each answer. A press that was meant for what stood there before does not count for what is there now.
  pub fn number(&self) -> u64 {
    self.times.load(Ordering::Relaxed)
  }
}

/// For an effect.
pub fn has_grown(errand: &Errand) -> bool {
  let refused = errand.refused();
  refused.is_some_and(|refusal| GROWN.contains(&&*refusal.told.key))
}

#[derive(Default)]
pub struct Losses {
  pub files: Vec<String>,
  pub count: usize,
  /// Each is a whole sentence.
  pub cannot_be_named: Vec<Arc<str>>,
  /// Nothing can be deleted as long as there is one of these.
  pub in_the_way: Vec<Arc<str>>,
  pub seen: BTreeMap<WorktreeId, String>,
}

impl Losses {
  pub fn of<'l>(words: &Words, looks: impl IntoIterator<Item = &'l Look>, names_the_branch: bool) -> Self {
    let mut losses = Self::default();
    for look in looks {
      let branch = written_out(&name(&look.worktree, Some(look))).into_owned();
      let branch = ("branch", &*branch);
      let seen = match &look.stand {
        Stand::There(contents) => {
          let named = contents.uncommitted.first.iter().map(|file| match names_the_branch {
            true => words
              .t_args("worktrees.file_of", [branch, ("file", &**file)])
              .to_string(),
            false => file.clone(),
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

/// One of several that go with a chat.
pub fn row_of(words: &Words, WorktreeOfChat { look, .. }: &WorktreeOfChat) -> Element {
  let branch = name(&look.worktree, Some(look));
  let is_shared = look.chats.len() > 1;
  let state = match (&look.stand, look.busy) {
    _ if is_shared => Some(words.t("worktrees.stays")),
    (_, Some(own)) => Some(busy(words, own)),
    (Stand::Gone, None) => Some(words.t("worktrees.gone")),
    (Stand::Replaced, None) => Some(words.t("worktrees.replaced")),
    (Stand::Forgotten { .. }, None) => Some(words.t("worktrees.forgotten")),
    (Stand::Unseen { .. } | Stand::Unknown(_), None) => Some(words.t("worktrees.unseen")),
    (Stand::There(_) | Stand::NotMade, None) => None,
  };
  let row = row(&written_out(&branch))
    .symbol("git-branch")
    .key(look.worktree.id.to_string());
  let row = match state {
    Some(state) => row.detail(&*state),
    None => row,
  };
  match commits(words, look) {
    Some(commits) => row.note(&*commits).into(),
    None => row.into(),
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

/// In the middle of a rebase it is at none, and its commits get a new one.
pub fn is_at_a_branch(look: &Look) -> bool {
  !matches!(&look.stand, Stand::There(Contents { branch: None, .. }))
}
