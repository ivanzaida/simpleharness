use std::collections::HashMap;
use std::mem;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::{Listed, Now};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::worktree::{Look, Obstacle, Stage, WorktreeId, Worktrees};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::is_absolute;
use tokio::sync::Notify;

use crate::known::connection::asking;
use crate::known::{Known, OpenChat, lock};
use crate::place::Pane;

/// Each look is work for git, and an agent at work gives a reason for one with each of its steps.
const RESTS: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct OfRunner {
  looks: Mutex<HashMap<WorktreeId, Own>>,
  possible: Mutex<HashMap<String, OfProject>>,
}

#[derive(Default)]
struct OfProject {
  can_have: CanHave,
  is_asked: bool,
}

#[derive(Clone)]
struct CanHave(Signal<Option<Arc<Worktrees>>>);

impl Default for CanHave {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

#[derive(Default)]
struct Own {
  look: LookedAt,
  folder: Folder,
  is_asked: bool,
  again: Option<Again>,
  hurries: Arc<Notify>,
}

#[derive(Clone)]
struct LookedAt(Signal<Option<Arc<Look>>>);

impl Default for LookedAt {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

/// By itself, for each look has something new to say, and this hardly ever.
#[derive(Clone)]
struct Folder(Signal<Option<String>>);

impl Default for Folder {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Again {
  AfterARest,
  AtOnce,
}

impl Known {
  /// `None` until somebody has [looked](Self::looks_at_worktree) at it.
  pub fn worktree(&self, id: WorktreeId) -> Signal<Option<Arc<Look>>> {
    lock(&self.0.worktrees.looks).entry(id).or_default().look.0.clone()
  }

  /// `None` until then as well, and until it is made.
  pub fn folder_of_worktree(&self, id: WorktreeId) -> Signal<Option<String>> {
    lock(&self.0.worktrees.looks).entry(id).or_default().folder.0.clone()
  }

  /// One look at a time. What it says stays until the next one is there. Somebody who waits for it does not wait for the rest.
  pub fn looks_at_worktree(&self, id: WorktreeId, again: Again) {
    {
      let mut looks = lock(&self.0.worktrees.looks);
      let own = looks.entry(id).or_default();
      if own.is_asked {
        own.again = own.again.max(Some(again));
        if again == Again::AtOnce {
          own.hurries.notify_waiters();
        }
        return;
      }
      own.is_asked = true;
    }
    let (window, asked) = (Arc::downgrade(&self.0), asking(self, Ask::LookAtWorktree(id)));
    // A window that is closed waits for none of these.
    self.0.runtime.spawn(async move {
      let answer = asked.await;
      let Some(known) = window.upgrade().map(Self) else {
        return;
      };
      if let Ok(Reply::Worktree(look)) = answer {
        let folder = Some(look.worktree.folder.clone()).filter(|folder| !folder.is_empty());
        set(&known.folder_of_worktree(id), folder);
        set(&known.worktree(id), Some(Arc::from(look)));
      }
      let (clock, hurries) = (known.0.clock.clone(), known.hurries_with(id));
      let mut hurries = pin!(hurries.notified());
      // From here on, or what comes before it is waited for would be missed.
      hurries.as_mut().enable();
      let again = {
        let mut looks = lock(&known.0.worktrees.looks);
        let own = looks.entry(id).or_default();
        if own.again.is_none() {
          own.is_asked = false;
        }
        own.again.take()
      };
      let Some(again) = again else { return };
      drop(known);
      if again == Again::AfterARest {
        tokio::select! {
          () = clock.after(RESTS) => {}
          () = hurries => {}
        }
      }
      if let Some(known) = window.upgrade().map(Self) {
        {
          let mut looks = lock(&known.0.worktrees.looks);
          let own = looks.entry(id).or_default();
          (own.is_asked, own.again) = (false, None);
        }
        known.looks_at_worktree(id, Again::AtOnce);
      }
    });
  }

  fn hurries_with(&self, id: WorktreeId) -> Arc<Notify> {
    lock(&self.0.worktrees.looks).entry(id).or_default().hurries.clone()
  }

  /// `None` until the runner has said it for the first time.
  pub fn worktrees_of(&self, project: &str) -> Signal<Option<Arc<Worktrees>>> {
    let mut possible = lock(&self.0.worktrees.possible);
    possible.entry(project.to_owned()).or_default().can_have.0.clone()
  }

  pub(super) fn defaults_to_worktree(&self, project: &str) -> bool {
    remembered(self, project)
      && !matches!(
        self.worktrees_of(project).get().as_deref(),
        Some(Worktrees::Impossible(_))
      )
  }

  /// In a large project it takes seconds, so a second question waits for the answer to the first.
  pub fn asks_for_worktrees_of(&self, project: &str) {
    {
      let mut possible = lock(&self.0.worktrees.possible);
      let own = possible.entry(project.to_owned()).or_default();
      if mem::replace(&mut own.is_asked, true) {
        return;
      }
    }
    let (window, project) = (Arc::downgrade(&self.0), project.to_owned());
    let asked = asking(self, Ask::Worktrees(project.clone()));
    self.0.runtime.spawn(async move {
      let answer = asked.await;
      let Some(known) = window.upgrade().map(Self) else {
        return;
      };
      if let Ok(Reply::Worktrees(worktrees)) = answer {
        set(&known.worktrees_of(&project), Some(Arc::new(worktrees)));
      }
      lock(&known.0.worktrees.possible).entry(project).or_default().is_asked = false;
    });
  }
}

pub fn makes_worktree(chat: &Listed) -> bool {
  match chat.worktree.as_ref().map(|worktree| worktree.stage) {
    Some(Stage::Making) => true,
    // It begins with that in a moment.
    Some(Stage::Wanted) => chat.now != Now::Idle,
    Some(Stage::Made | Stage::Removed) | None => false,
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
  /// Without git there is nothing to choose.
  None,
  /// Until the runner has looked at the project, only that it has a repository is known.
  NotYetKnown,
  Is(Arc<Worktrees>),
}

impl OpenChat {
  pub fn worktree_of(&self, helper: Option<u32>) -> Option<WorktreeId> {
    let helper = helper?;
    self
      .who_helps
      .with(|who| who.iter().find(|own| own.number == helper)?.worktree)
  }

  /// `None` until the worktree of the helper was looked at.
  pub fn folder_of(&self, known: &Known, helper: Option<u32>) -> Option<String> {
    match self.worktree_of(helper) {
      Some(worktree) => known.folder_of_worktree(worktree).get(),
      None => self.works_in(),
    }
  }

  /// A helper with a folder of its own names its files from there, and the pane would look for them in that of the chat.
  pub fn pane_of(&self, known: &Known, helper: Option<u32>, pane: &Pane) -> Pane {
    let Pane::File { path } = pane else {
      return pane.clone();
    };
    let has_its_own = helper.is_some() && !is_absolute(path);
    let folder = has_its_own.then(|| self.folder_of(known, helper)).flatten();
    match folder.filter(|folder| Some(folder) != self.works_in().as_ref()) {
      Some(folder) => Pane::File {
        path: [&*folder, path].join(if folder.contains('\\') { "\\" } else { "/" }),
      },
      None => pane.clone(),
    }
  }

  pub fn choice_of_place(&self, known: &Known) -> Choice {
    let Some(project) = self.project.get() else {
      return Choice::None;
    };
    let was_in_worktree = remembered(known, &project);
    let worktrees = known.worktrees_of(&project).get();
    let has_branch = self.surroundings.get().is_some_and(|around| around.branch.is_some());
    let has_git = has_branch || was_in_worktree || self.in_worktree.get().is_some();
    match worktrees {
      None if has_git => Choice::NotYetKnown,
      None => Choice::None,
      Some(worktrees) => match *worktrees {
        Worktrees::Impossible(Obstacle::NoRepository | Obstacle::GitNotInstalled) if !has_git => Choice::None,
        _ => Choice::Is(worktrees),
      },
    }
  }

  /// What the person chooses for this chat stays, whatever is said of the project since: then the runner refuses it with the
  /// reason. What was only remembered gives way.
  pub fn begins_in_worktree(&self, known: &Known) -> bool {
    let project = self.project.get().unwrap_or_default();
    self
      .in_worktree
      .get()
      .unwrap_or_else(|| known.defaults_to_worktree(&project))
  }
}

fn remembered(known: &Known, project: &str) -> bool {
  known
    .settings()
    .with(|settings| settings.project(project).is_some_and(|project| project.in_worktree))
}
