use std::cmp::Reverse;

use serde_json::Value;
use simpleharness_link::messages::BehindCommand;

use super::Work;
use crate::hidden::MARK;

impl Work {
  pub(super) async fn hide_behind_commands(&self, remembered: &mut Value, mut all: Vec<BehindCommand>) {
    // What is hidden moves all that stands behind it in the same text.
    all.sort_by_key(|one| Reverse(one.words.start));
    for BehindCommand { text, project, words } in all {
      let Some(Value::String(text)) = remembered.pointer_mut(&text) else {
        continue;
      };
      let covers = self.rooms.covers(&project);
      let Some(own) = text.get(words.clone()).filter(|_| !covers.has_none()) else {
        continue;
      };
      let covered = match covers.cover().await {
        Ok(_) => covers.whole().text_to_its_end(own),
        Err(why) => {
          tracing::warn!(why, "a draft for a command is kept without its words");
          format!(" {MARK}")
        }
      };
      text.replace_range(words, &covered);
    }
  }
}
