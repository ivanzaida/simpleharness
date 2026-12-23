//! What the window finds again after its next start.

use simpleharness_link::messages::Ask;

use crate::known::Known;
use crate::signals::set;

/// Reads it once, before the window is shown. So far nothing is saved.
pub async fn read(known: &Known) {
  let _ = known.ask(Ask::Remembered).await;
  set(&known.remembered().is_read, true);
}
