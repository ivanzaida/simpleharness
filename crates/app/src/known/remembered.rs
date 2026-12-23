//! What the window finds again after its next start. So far nothing is saved.

use simpleharness_link::messages::Ask;
use simpleharness_ui::signals::set;

use crate::known::Known;

/// Reads it once, before the window is shown.
pub async fn read(known: &Known) {
  let _ = known.ask(Ask::Remembered).await;
  set(&known.remembered().is_read, true);
}

/// Saves what has changed since the last time. It is called once the window is closed, which waits for it, but not for long.
pub async fn save(_known: &Known) {}
