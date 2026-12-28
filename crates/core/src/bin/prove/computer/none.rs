use std::io;

use serde::{Deserialize, Serialize};
use simpleharness_core::tools::computer::Means;

use super::arguments::Trials;
use super::window::{Source, Trouble};

/// There are none: only on Windows can an agent use other programs yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terms {}

pub fn means(terms: Terms) -> io::Result<Means> {
  match terms {}
}

pub async fn prove(_: &Trials, _: &Source) -> Result<bool, Trouble> {
  Err(io::Error::from(io::ErrorKind::Unsupported).into())
}
