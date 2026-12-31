use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct World {
  pub computer: String,
  pub new: New,
  pub projects: Vec<Project>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct New {
  pub project: String,
  pub agent: String,
  pub mode: String,
  pub opens: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Project {
  pub name: String,
  pub chats: Vec<Chat>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Chat {
  pub id: String,
  pub title: String,
  pub agent: Agent,
  pub when: String,
  pub state: State,
  #[serde(default)]
  pub says: String,
  /// It is in no list until it was started.
  #[serde(default)]
  pub is_new: bool,
  pub talk: Vec<Entry>,
  /// One after the other.
  #[serde(default)]
  pub asks: Vec<Ask>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Agent {
  pub id: String,
  pub name: String,
  pub says: String,
  pub model: String,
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
  },
  Reply {
    reply: String,
    /// The agent is named above it.
    #[serde(default)]
    begins: bool,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Steps {
  pub says: String,
  pub after: String,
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
    file: String,
    added: usize,
    removed: usize,
    why: String,
    lines: Vec<Line>,
  },
  Question {
    question: String,
    choices: Vec<Choice>,
  },
  Plan {
    name: String,
    why: String,
    steps: Vec<String>,
  },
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Choice {
  pub says: String,
  pub note: String,
}

impl World {
  pub fn read() -> Self {
    serde_json::from_str(include_str!("../made_up/world.json")).expect("the file is built in, and a test reads it")
  }

  pub fn chat(&self, id: &str) -> Option<(&Project, &Chat)> {
    let mut chats = self
      .projects
      .iter()
      .flat_map(|project| project.chats.iter().map(move |chat| (project, chat)));
    chats.find(|(_, chat)| chat.id == id)
  }
}
