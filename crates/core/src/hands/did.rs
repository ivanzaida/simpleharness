use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
  pub app: String,
  /// It goes into the log: nothing that a window shows, nor what was typed or set. An `Action` says it so.
  pub what: String,
  /// `None` for what is no input, such as starting the app.
  pub done: Option<Done>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {
  pub way: Way,
  /// `false` if it cannot be told. In a [`Did`] it is so too for one that failed or was stopped halfway.
  pub arrived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
  Control,
  Message,
  Real,
}
