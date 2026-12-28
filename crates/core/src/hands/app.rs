use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct App {
  /// From Windows' own list of apps, else from the version information of the file, else the file's name. Whatever
  /// decides goes by the others.
  pub name: String,
  pub program: Program,
  /// Only of a signature that Windows has found to be valid.
  pub signer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
  File(String),
  AppId(String),
}

/// A picture keeps within both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Largest {
  pub side: u32,
  pub pixels: u32,
}
