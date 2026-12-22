//! `prove switch <agent> <agent>`: the second one goes on in the chat of the first, and knows what that one was told.

use super::Proof;
use super::arguments::Actor;
use super::trial::Trial;
use super::window::{Source, Trouble};

pub async fn prove(_trial: &Trial, _first: &Actor, _second: &Actor, _source: &Source) -> Result<Proof, Trouble> {
  Err("Nobody has built this proof yet.".into())
}
