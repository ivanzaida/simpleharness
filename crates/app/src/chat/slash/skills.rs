use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_ui::signals::until;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

/// Those of a project as the runner has told them last.
#[derive(Default)]
pub struct Skills {
  project: Option<String>,
  all: Arc<[Skill]>,
  /// The runner looks for them anew each time. One that is new is missing here until it has answered.
  is_asked: bool,
}

/// With what is looked for in it, for that happens with each letter.
pub struct Skill {
  pub offered: Offered,
  pub name: String,
  pub says: String,
}

impl Skill {
  fn new(offered: Offered) -> Self {
    Self {
      name: offered.name.to_lowercase(),
      says: offered.description.to_lowercase(),
      offered,
    }
  }

  pub fn can_be_used(&self) -> bool {
    self.offered.why_not.is_none()
  }

  pub fn command(&self) -> Command {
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
}

pub fn ask(desk: &Desk, chat: &OpenChat, only_if_unknown: bool) {
  let Some(project) = chat.project.get_untracked() else {
    return;
  };
  let skills = Skills::with(chat);
  let (is_new, is_asked) = skills.with_untracked(|skills| (skills.project.as_ref() != Some(&project), skills.is_asked));
  if !is_new && (only_if_unknown || is_asked) {
    return;
  }
  skills.update(|skills| {
    if is_new {
      skills.all = Arc::default();
      skills.project = Some(project.clone());
    }
    skills.is_asked = true;
  });
  let known = desk.known.clone();
  desk.runtime().spawn(async move {
    let answer = known.ask(Ask::Commands(project.clone())).await;
    skills.update(|skills| {
      // The new chat can have gone into another project meanwhile.
      if skills.project.as_ref() == Some(&project) {
        skills.is_asked = false;
        if let Ok(Reply::Commands(all)) = answer {
          skills.all = all.into_iter().map(Skill::new).collect();
        }
      }
    });
  });
}

pub fn once_told(chat: &OpenChat) -> impl Future<Output = ()> + Send + use<> {
  let skills = Skills::with(chat);
  async move { until(&skills, |skills| !skills.is_asked).await }
}
