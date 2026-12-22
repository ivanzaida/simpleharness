//! `prove delegate <agent> <helper>`: an agent hands on a part of its work, the window is killed meanwhile, and a new one
//! finds everything once.

use std::process::ExitCode;

use super::Proof;
use super::arguments::Actor;
use super::trial::Trial;
use super::window::{Source, Trouble};

/// The first argument, which makes this program the window that is killed.
pub const WINDOW: &str = "window";

pub fn window() -> ExitCode {
  eprintln!("There is no such window yet.");
  ExitCode::FAILURE
}

pub async fn prove(_trial: &Trial, _agent: &Actor, _helper: &Actor, _source: &Source) -> Result<Proof, Trouble> {
  Err("Nobody has built this proof yet.".into())
}
