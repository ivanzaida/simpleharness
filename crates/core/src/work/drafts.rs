use std::path::Path;

use serde_json::Value;
use simpleharness_link::drafts::{Of, drafts};
use tokio::task::spawn_blocking;

use super::Work;
use crate::hidden::MARK;
use crate::scripts::find;

/// The name can be written in other letters than its own, as in the box.
fn behind_a_name(text: &str) -> Option<(&str, usize)> {
  let sign = text.len() - text.trim_start().len();
  let begun = text[sign..].strip_prefix('/')?;
  let name = begun.split(char::is_whitespace).next()?;
  let end = sign + 1 + name.len();
  (!name.is_empty() && !text[end..].trim().is_empty()).then_some((name, end))
}

impl Work {
  /// A message to an agent stays as it is, and so does its draft.
  pub(super) async fn hide_in_drafts(&self, remembered: &mut Value) {
    for (of, text) in drafts(remembered) {
      let Some((name, end)) = behind_a_name(text) else {
        continue;
      };
      let project = match of {
        Of::Chat(chat) => match self.parts.chats.listed(chat).await {
          Ok(listed) => listed.project,
          // Nobody can say any more which secrets these are.
          Err(_) => {
            text.replace_range(end.., &format!(" {MARK}"));
            continue;
          }
        },
        Of::New { project } => project.unwrap_or_default(),
      };
      let covers = self.rooms.covers(&project);
      if covers.has_none() || !self.is_script(&project, name).await {
        continue;
      }
      let covered = match covers.cover().await {
        Ok(_) => covers.whole().text_to_its_end(&text[end..]),
        Err(why) => {
          tracing::warn!(why, "a draft for a command is kept without its words");
          format!(" {MARK}")
        }
      };
      text.replace_range(end.., &covered);
    }
  }

  async fn is_script(&self, project: &str, name: &str) -> bool {
    let (project, name) = (project.to_owned(), name.to_lowercase());
    let (data, home) = (self.parts.data.clone(), self.parts.home.clone());
    let looks = spawn_blocking(move || {
      let offered = match project.is_empty() {
        true => find::offered_by_the_person(home.as_deref()),
        false => find::offered(Path::new(&project), Some(&data), home.as_deref()),
      };
      offered.iter().any(|one| one.name.to_lowercase() == name)
    });
    // What broke can have been one.
    looks.await.unwrap_or(true)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn words_behind_a_command_begin_where_its_name_ends() {
    assert_eq!(behind_a_name(" /Deploy now"), Some(("Deploy", 8)));
    for other in ["/deploy", "/deploy ", "/ now", "deploy /now", ""] {
      assert_eq!(behind_a_name(other), None, "{other}");
    }
  }
}
