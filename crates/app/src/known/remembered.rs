use simpleharness_link::messages::Ask;

use crate::known::Known;
use crate::signals::set;

pub async fn read(known: &Known) {
  let _ = known.ask(Ask::Remembered).await;
  set(&known.remembered().is_read, true);
}

pub async fn save(_known: &Known) {}
