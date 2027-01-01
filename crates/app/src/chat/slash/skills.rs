use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_ui::signals::until;
use tokio::runtime::Handle;

use super::picked;
use crate::desk::Desk;
use crate::known::{Known, OpenChat};
use crate::story::Key;

#[derive(Default)]
pub struct Skills {
  project: Option<String>,
  all: Arc<[Skill]>,
  /// The runner looks for them anew each time. One that is new is missing here until it has answered.
  is_asked: bool,
  /// A list that could not be had is no empty one, and is asked for again.
  is_told: bool,
  has_changed_the_project: bool,
  refused: Option<Refusal>,
}

/// In small letters beforehand, for all are looked through with each letter that is typed.
pub struct Skill {
  pub offered: Offered,
  pub name_in_small: String,
  pub says_in_small: String,
}

impl Skill {
  fn new(offered: Offered) -> Self {
    Self {
      name_in_small: offered.name.to_lowercase(),
      says_in_small: offered.description.to_lowercase(),
      offered,
    }
  }

  pub fn can_be_used(&self) -> bool {
    self.offered.why_not.is_none()
  }

  pub fn command(&self) -> Command {
    if self.offered.is_script {
      return Command::Script {
        name: self.offered.name.clone(),
        file: self.offered.file.clone(),
      };
    }
    Command::Skill {
      name: self.offered.name.clone(),
      file: self.offered.file.clone(),
    }
  }
}

impl Skills {
  pub fn with(chat: &OpenChat) -> Signal<Self> {
    chat.own(Key::Entry(0))
  }

  pub fn all(&self) -> &Arc<[Skill]> {
    &self.all
  }

  pub fn is_asked(&self) -> bool {
    self.is_asked
  }

  /// `None` if nobody can say yet what is offered there.
  pub fn in_folder(&self, folder: Option<&String>) -> Option<&Arc<[Skill]>> {
    (self.project.as_ref() == folder && self.is_told).then_some(&self.all)
  }
}

pub fn ask(desk: &Desk, chat: &OpenChat, only_if_unknown: bool) {
  ask_on(&desk.known, desk.runtime(), chat, only_if_unknown);
}

pub fn ask_on(known: &Known, runtime: &Handle, chat: &OpenChat, only_if_unknown: bool) {
  let Some(project) = chat.works_in_untracked() else {
    return;
  };
  let skills = Skills::with(chat);
  let is_new = skills.with_untracked(|skills| skills.project.as_ref() != Some(&project));
  if !is_new && skills.with_untracked(|skills| skills.is_asked || only_if_unknown && skills.is_told) {
    return;
  }
  skills.update(|skills| {
    if is_new {
      (skills.all, skills.is_told) = (Arc::default(), false);
      skills.has_changed_the_project |= skills.project.replace(project.clone()).is_some();
    }
    skills.is_asked = true;
  });
  let (known, chat) = (known.clone(), chat.clone());
  runtime.spawn(async move {
    let all: Result<Arc<[Skill]>, Refusal> = match known.ask(Ask::Commands(project.clone())).await {
      Ok(Reply::Commands(all)) => Ok(all.into_iter().map(Skill::new).collect()),
      Ok(other) => unreachable!("the runner answers what it is asked and not {other:?}"),
      Err(refusal) => Err(refusal),
    };
    let is_told = all.is_ok();
    // The new chat can have gone into another project meanwhile.
    let is_still_in_it = |skills: &Skills| skills.project.as_ref() == Some(&project);
    if let Ok(all) = &all
      && skills.with_untracked(|skills| is_still_in_it(skills) && skills.has_changed_the_project)
    {
      // Before the list is there, for a message can wait for that.
      picked::forgets_all_but(&chat, all);
    }
    skills.update(|skills| {
      if !is_still_in_it(skills) {
        return;
      }
      skills.is_asked = false;
      match all {
        Ok(all) => {
          (skills.all, skills.is_told) = (all, true);
          (skills.has_changed_the_project, skills.refused) = (false, None);
        }
        Err(refusal) => skills.refused = Some(refusal),
      }
    });
    if is_told {
      known.has_unsent();
    }
  });
}

/// Until the list of the new project is there, nobody knows whether what was picked is in it as well.
pub fn may_be_of_another_project(chat: &OpenChat) -> bool {
  let project = chat.works_in_untracked();
  Skills::with(chat).with_untracked(|skills| {
    let is_of_another = skills.project.is_some() && skills.project != project;
    is_of_another || skills.has_changed_the_project
  })
}

pub fn refused(chat: &OpenChat) -> Option<Refusal> {
  Skills::with(chat).with_untracked(|skills| skills.refused.clone())
}

pub fn once_told(chat: &OpenChat) -> impl Future<Output = ()> + Send + use<> {
  let skills = Skills::with(chat);
  async move { until(&skills, |skills| !skills.is_asked).await }
}
