use simpleharness_link::messages::Ask;
use simpleharness_ui::signals::set;

use crate::known::Known;

pub async fn read(known: &Known) {
  let _ = known.ask(Ask::Remembered).await;
  set(&known.remembered().is_read, true);
}

pub async fn save(_known: &Known) {}
