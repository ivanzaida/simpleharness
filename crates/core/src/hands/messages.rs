use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use simpleharness_link::on_screen::Act;

use super::{App, Done, Largest};
use crate::question::Who;
use crate::tools::Image;

/// A line of JSON each, like [`News`]. To stop, close the input, read the last [`News::Did`], then call `Running::finish`.
/// To drop `Running` before that ends the program at once, and a key that it holds stays down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
  Run(Box<Run>),
  /// To the last [`News::Asks`]. The refusal is for the model.
  Answer(Result<(), Refused>),
  /// It can come at any time, also between two runs. Until the first one the hands wait for no cursor. After a `false` they do
  /// nothing until the next `true`, for nobody would see it.
  Watched(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refused {
  pub why: String,
  // Only for a permission decision. Waiting for the mouse or losing the overlay can fail too.
  pub decision: Option<u32>,
}

impl From<String> for Refused {
  fn from(why: String) -> Self {
    Self { why, decision: None }
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
  /// The agents of a chat share this program. [`Scripts`](super::script::Scripts) keeps the last marks of each window by
  /// this, so that none of them clicks by what another has seen.
  pub who: Who,
  pub work: Work,
  /// While a question waits for its answer, neither side counts. The engine cannot stop everything that a script does, so
  /// the runner ends the program if there is no [`News::End`] soon after this.
  pub limit: Duration,
  /// `None` if the model sees no pictures. Then it gets none, and there are no points.
  pub sees: Option<Largest>,
  /// The runner keeps it, so that it outlives this program.
  pub memory: Value,
  /// No control gets a number up to this one, for an agent can still have those of a program before this.
  pub last_number: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
  Script(String),
  /// As the model wrote them.
  List(Vec<Value>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
  /// Before this it may take long: Windows looks through a program that is new to it.
  Ready,
  Asks(Wish),
  /// For the screen, where others may look on: no typed text, no title of a window and no name of a control is in it. The
  /// hands stand still while nobody reads it, so whoever passes it on must not wait for the program that shows it.
  Does(Act),
  Did(Did),
  PartsUs(BTreeMap<String, u64>),
  End(End),
}

impl News {
  /// `None` for a line that is not ours. Windows loads parts of other programs into this one, and they may print too.
  pub fn read(line: &str) -> Option<Self> {
    serde_json::from_str(line).ok()
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
  App(App),
  MouseAndKeyboard(App),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
  pub app: String,
  /// It goes into the log: nothing that a window shows, nor what was typed or set. An [`Action`](super::Action) says it so.
  pub what: String,
  /// `None` for what is no input, such as starting the app.
  pub done: Option<Done>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
  pub text: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Image>,
  pub failed: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub refusal: Option<u32>,
  /// Esc has to do what Stop does, and this ends only the call.
  pub by_esc: bool,
  /// `None` if it is to stay as it was.
  pub memory: Option<Value>,
}

impl End {
  pub fn failed(why: impl ToString) -> Self {
    Self {
      text: why.to_string(),
      pictures: Vec::new(),
      failed: true,
      refusal: None,
      by_esc: false,
      memory: None,
    }
  }
}
