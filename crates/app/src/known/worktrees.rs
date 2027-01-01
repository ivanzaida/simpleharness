use std::collections::HashMap;
use std::mem;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::{ChatId, Listed, Now};
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::worktree::{InProject, Kept, Look, Obstacle, Stage, Stand, WorktreeId, Worktrees};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::is_absolute;
use tokio::sync::Notify;

use crate::known::connection::{No, asking};
use crate::known::{Known, OpenChat, lock};
use crate::place::Pane;

/// Each look is work for git, and an agent at work gives a reason for one with each of its steps.
const RESTS: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct OfRunner {
  looks: Mutex<HashMap<LooksAt, Own>>,
  possible: Mutex<HashMap<String, OfProject>>,
  changed: Changed,
}

#[derive(Clone)]
struct Changed(Signal<u64>);

impl Default for Changed {
  fn default() -> Self {
    Self(Signal::new(0))
  }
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

#[derive(Clone, PartialEq, Eq, Hash)]
enum LooksAt {
  Worktree(WorktreeId),
  AllOf(ChatId),
  AllKept,
  InProject(Arc<str>),
  MadeWithGit { project: Arc<str>, folder: Arc<str> },
}

#[derive(Default)]
struct Own {
  look: LookedAt,
  all: AllOfChat,
  kept: AllKept,
  in_project: LookedThrough,
  made_with_git: StandOfOther,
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

#[derive(Clone)]
struct AllOfChat(Signal<Option<Arc<[WorktreeOfChat]>>>);

impl Default for AllOfChat {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

#[derive(Clone)]
struct AllKept(Signal<Option<Arc<[Kept]>>>);

impl Default for AllKept {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

#[derive(Clone)]
struct LookedThrough(Signal<Option<Result<Arc<InProject>, Refusal>>>);

impl Default for LookedThrough {
  fn default() -> Self {
    Self(Signal::new(None))
  }
}

#[derive(Clone)]
struct StandOfOther(Signal<Option<Arc<Stand>>>);

impl Default for StandOfOther {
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
    self.own(LooksAt::Worktree(id), |own| own.look.0.clone())
  }

  /// `None` until somebody has [looked](Self::looks_at_all_of) at them.
  pub fn all_worktrees_of(&self, chat: ChatId) -> Signal<Option<Arc<[WorktreeOfChat]>>> {
    self.own(LooksAt::AllOf(chat), |own| own.all.0.clone())
  }

  /// `None` until then as well, and until it is made.
  pub fn folder_of_worktree(&self, id: WorktreeId) -> Signal<Option<String>> {
    self.own(LooksAt::Worktree(id), |own| own.folder.0.clone())
  }

  pub fn worktrees_changed(&self) -> &Signal<u64> {
    &self.0.worktrees.changed.0
  }

  pub(super) fn hears_that_worktrees_changed(&self) {
    self.worktrees_changed().update(|changed| *changed += 1);
  }

  /// `None` until somebody has [looked](Self::looks_for_all_worktrees) for them.
  pub fn all_worktrees(&self) -> Signal<Option<Arc<[Kept]>>> {
    self.own(LooksAt::AllKept, |own| own.kept.0.clone())
  }

  /// The runner has said so. Its list comes a moment later, when the question is closed and the focus would be back on the line.
  pub fn has_removed_worktree(&self, id: WorktreeId) {
    let all = self.all_worktrees();
    let without = all.with_untracked(|all| {
      let others = all.as_ref()?.iter().filter(|kept| kept.worktree.id != id);
      Some(others.cloned().collect())
    });
    set(&all, without);
  }

  /// `None` until somebody has [looked](Self::looks_through_project) there.
  pub fn worktrees_in(&self, project: &str) -> Signal<Option<Result<Arc<InProject>, Refusal>>> {
    self.own(LooksAt::InProject(project.into()), |own| own.in_project.0.clone())
  }

  pub fn made_with_git(&self, project: &str, folder: &str) -> Signal<Option<Arc<Stand>>> {
    let (project, folder) = (project.into(), folder.into());
    self.own(LooksAt::MadeWithGit { project, folder }, |own| {
      own.made_with_git.0.clone()
    })
  }

  pub fn looks_for_all_worktrees(&self, again: Again) {
    self.looks(LooksAt::AllKept, again);
  }

  pub fn looks_through_project(&self, project: &str, again: Again) {
    self.looks(LooksAt::InProject(project.into()), again);
  }

  pub fn looks_at_made_with_git(&self, project: &str, folder: &str, again: Again) {
    let (project, folder) = (project.into(), folder.into());
    self.looks(LooksAt::MadeWithGit { project, folder }, again);
  }

  fn own<T>(&self, of: LooksAt, work: impl FnOnce(&mut Own) -> T) -> T {
    work(lock(&self.0.worktrees.looks).entry(of).or_default())
  }

  /// One look at a time. What it says stays until the next one is there. Somebody who waits for it does not wait for the rest.
  pub fn looks_at_worktree(&self, id: WorktreeId, again: Again) {
    self.looks(LooksAt::Worktree(id), again);
  }

  pub fn looks_at_all_of(&self, chat: ChatId, again: Again) {
    self.looks(LooksAt::AllOf(chat), again);
  }

  fn hears(&self, of: &LooksAt, answer: Result<Reply, No>) {
    let is_looked_at = |look: Look| {
      let id = look.worktree.id;
      let folder = Some(look.worktree.folder.clone()).filter(|folder| !folder.is_empty());
      set(&self.folder_of_worktree(id), folder);
      set(&self.worktree(id), Some(Arc::new(look)));
    };
    match (of, answer) {
      (LooksAt::Worktree(_), Ok(Reply::Worktree(look))) => is_looked_at(*look),
      (LooksAt::AllKept, Ok(Reply::AllWorktrees(all))) => set(&self.all_worktrees(), Some(all.into())),
      (LooksAt::InProject(project), Ok(Reply::WorktreesInProject(all))) => {
        set(&self.worktrees_in(project), Some(Ok(Arc::new(all))));
      }
      (LooksAt::InProject(project), Err(No::Refused(why))) => set(&self.worktrees_in(project), Some(Err(why))),
      (LooksAt::MadeWithGit { project, folder }, Ok(Reply::MadeWithGit(stand))) => {
        set(&self.made_with_git(project, folder), Some(Arc::from(stand)));
      }
      (LooksAt::AllOf(chat), Ok(Reply::WorktreesOfChat(all))) => {
        for own in all.iter().filter(|own| own.made_by_chat) {
          is_looked_at(own.look.clone());
        }
        set(&self.all_worktrees_of(*chat), Some(all.into()));
      }
      _ => {}
    }
  }

  fn looks(&self, of: LooksAt, again: Again) {
    {
      let mut looks = lock(&self.0.worktrees.looks);
      let own = looks.entry(of.clone()).or_default();
      if own.is_asked {
        own.again = own.again.max(Some(again));
        if again == Again::AtOnce {
          own.hurries.notify_waiters();
        }
        return;
      }
      own.is_asked = true;
    }
    let ask = match &of {
      LooksAt::Worktree(id) => Ask::LookAtWorktree(*id),
      LooksAt::AllOf(chat) => Ask::WorktreesOfChat(*chat),
      LooksAt::AllKept => Ask::AllWorktrees,
      LooksAt::InProject(project) => Ask::WorktreesInProject(project.to_string()),
      LooksAt::MadeWithGit { project, folder } => Ask::LookAtMadeWithGit {
        project: project.to_string(),
        folder: folder.to_string(),
      },
    };
    let (window, asked) = (Arc::downgrade(&self.0), asking(self, ask));
    // A window that is closed waits for none of these.
    self.0.runtime.spawn(async move {
      let answer = asked.await;
      let Some(known) = window.upgrade().map(Self) else {
        return;
      };
      known.hears(&of, answer);
      let (clock, hurries) = (known.0.clock.clone(), known.own(of.clone(), |own| own.hurries.clone()));
      let mut hurries = pin!(hurries.notified());
      // From here on, or what comes before it is waited for would be missed.
      hurries.as_mut().enable();
      let again = known.own(of.clone(), |own| {
        if own.again.is_none() {
          own.is_asked = false;
        }
        own.again.take()
      });
      let Some(again) = again else { return };
      drop(known);
      if again == Again::AfterARest {
        tokio::select! {
          () = clock.after(RESTS) => {}
          () = hurries => {}
        }
      }
      if let Some(known) = window.upgrade().map(Self) {
        known.own(of.clone(), |own| (own.is_asked, own.again) = (false, None));
        known.looks(of, Again::AtOnce);
      }
    });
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
