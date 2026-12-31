use serde::Deserialize;
use simpleharness_link::approval::Mode;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct World {
  pub relay: String,
  pub computers: Vec<Computer>,
  pub agents: Vec<Agent>,
  pub used_last: Vec<Choice>,
  pub new: New,
  pub refuses_names: Refuses,
  pub dictated: String,
  pub projects: Vec<Project>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Computer {
  pub name: String,
  #[serde(default)]
  pub offline_since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Agent {
  pub id: String,
  pub name: String,
  pub says: String,
  pub accounts: Vec<Account>,
  pub efforts: Vec<String>,
  /// The first is its usual one.
  pub models: Vec<String>,
  #[serde(default)]
  pub takes_any_name: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Account {
  pub name: String,
  #[serde(default)]
  pub back_at: Option<String>,
  #[serde(default)]
  pub is_signed_out: bool,
}

/// Who answers the next message.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Choice {
  pub agent: String,
  pub account: String,
  pub model: String,
  #[serde(default)]
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct New {
  pub project: String,
  pub computer: String,
  pub mode: Mode,
  pub opens: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refuses {
  pub longer_than: usize,
  pub says: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Project {
  pub name: String,
  pub on: Vec<Folder>,
  pub chats: Vec<Chat>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Folder {
  pub computer: String,
  pub says: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Chat {
  pub id: String,
  pub title: String,
  pub agent: String,
  pub model: String,
  pub computer: String,
  pub when: String,
  pub state: State,
  #[serde(default)]
  pub says: String,
  /// It is in no list until it was started.
  #[serde(default)]
  pub is_new: bool,
  #[serde(default)]
  pub is_archived: bool,
  pub talk: Vec<Entry>,
  /// One after the other.
  #[serde(default)]
  pub asks: Vec<Ask>,
  /// What comes once all is answered, or after "Try Again".
  #[serde(default)]
  pub then: Vec<Entry>,
  /// Its own, and then those of its helpers.
  #[serde(default)]
  pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Worktree {
  pub branch: String,
  pub commits: usize,
  #[serde(default)]
  pub is_merged: bool,
  /// Not committed.
  #[serde(default)]
  pub lost: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
  AtWork,
  Answered,
  Quiet,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", untagged)]
pub enum Entry {
  Yours {
    yours: String,
    #[serde(default)]
    pictures: Vec<Photo>,
    #[serde(default)]
    is_unread: bool,
  },
  Reply {
    reply: String,
    /// The agent is named above it.
    #[serde(default)]
    begins: bool,
  },
  /// The agent is named, and no reply comes first.
  Begins {
    begins: bool,
  },
  Code {
    code: String,
    language: String,
  },
  Steps {
    steps: Steps,
  },
  AtWork {
    at_work: Steps,
  },
  Plan {
    plan: Vec<Step>,
  },
  Broke {
    broke: Broke,
  },
  Answers {
    answers: Vec<Answered>,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Photo {
  Printed,
  Page,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broke {
  Failed(String),
  Limit { until: String, next: String },
  Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Answered {
  pub asked: String,
  pub said: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Steps {
  pub says: String,
  pub after: String,
  #[serde(default)]
  pub inner: Vec<Did>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Did {
  pub verb: String,
  pub what: String,
  #[serde(default)]
  pub result: Option<String>,
  #[serde(default)]
  pub failed: bool,
  #[serde(default)]
  pub change: Option<Change>,
  /// Only a command has one, and it can be empty.
  #[serde(default)]
  pub output: Option<String>,
  #[serde(default)]
  pub ended: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Change {
  pub file: String,
  pub added: usize,
  pub removed: usize,
  pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Step {
  pub says: String,
  pub state: Goes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goes {
  Done,
  AtWork,
  Open,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
  Command {
    command: String,
    why: String,
  },
  Change {
    #[serde(flatten)]
    change: Change,
    why: String,
  },
  Questions(Vec<Question>),
  Plan {
    name: String,
    why: String,
    steps: Vec<String>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Question {
  pub question: String,
  /// More than one of the choices can fit.
  #[serde(default)]
  pub several: bool,
  pub choices: Vec<Offered>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Offered {
  pub says: String,
  #[serde(default)]
  pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Line {
  pub number: usize,
  pub kind: Kind,
  pub code: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
  Same,
  Added,
  Removed,
}

/// What a code leads to. `docs/ios-stubs.md` names them.
pub const USUAL: &str = "418206";
pub const TWO_COMPUTERS: &str = "418207";
pub const ONE_OFFLINE: &str = "418208";
pub const ALL_OFFLINE: &str = "418209";
pub const NO_CHATS: &str = "418201";
pub const NO_PROJECTS: &str = "418200";
pub const USED_UP: &str = "418260";
pub const NO_RELAY: &str = "418299";
const SINCE: &str = "9:25";

impl World {
  pub fn read() -> Self {
    serde_json::from_str(include_str!("../made_up/world.json")).expect("the file is built in, and a test reads it")
  }

  pub fn of(code: &str) -> Option<Self> {
    let mut world = Self::read();
    match code {
      USUAL => world.keeps_one_computer(),
      TWO_COMPUTERS => {}
      ONE_OFFLINE => world.computers[1].offline_since = Some(SINCE.to_owned()),
      ALL_OFFLINE => {
        world.keeps_one_computer();
        world.computers[0].offline_since = Some(SINCE.to_owned());
      }
      NO_CHATS => {
        world.keeps_one_computer();
        for chat in world.projects.iter_mut().flat_map(|project| &mut project.chats) {
          chat.is_new = true;
        }
      }
      NO_PROJECTS => {
        world.keeps_one_computer();
        world.projects.clear();
      }
      _ => return None,
    }
    Some(world)
  }

  fn keeps_one_computer(&mut self) {
    self.computers.truncate(1);
    let only = &self.computers[0].name;
    self.new.computer.clone_from(only);
    for project in &mut self.projects {
      project.on.retain(|folder| folder.computer == *only);
      for chat in &mut project.chats {
        chat.computer.clone_from(only);
      }
    }
  }

  pub fn chat(&self, id: &str) -> Option<(&Project, &Chat)> {
    let mut chats = self
      .projects
      .iter()
      .flat_map(|project| project.chats.iter().map(move |chat| (project, chat)));
    chats.find(|(_, chat)| chat.id == id)
  }

  #[track_caller]
  pub fn agent(&self, id: &str) -> &Agent {
    let agent = self.agents.iter().find(|agent| agent.id == id);
    agent.expect("every agent that is named is among them")
  }

  pub fn project(&self, name: &str) -> Option<&Project> {
    self.projects.iter().find(|project| project.name == name)
  }
}

impl Choice {
  pub fn first_of(agent: &Agent) -> Self {
    Self {
      agent: agent.id.clone(),
      account: agent.accounts[0].name.clone(),
      model: agent.models.first().cloned().unwrap_or_default(),
      effort: agent.efforts.first().cloned(),
    }
  }
}
