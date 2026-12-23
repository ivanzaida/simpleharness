//! The keys that lead somewhere from every page.

use lurq::app::ctx::Ctx;

use crate::keys::Listening;

/// Listens for as long as the result is kept.
pub fn listen(_ctx: &mut Ctx) -> Vec<Listening> {
  Vec::new()
}
