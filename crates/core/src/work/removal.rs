//! What a chat leaves behind outside its own tables, and that has to go with it.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::params;
use simpleharness_link::chat::{ChatId, Entry, What};
use simpleharness_link::turn::{Helped, HelperNews, Step};
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use crate::store::{Store, StoreError};

/// Whoever still works with the log lets go of it in a moment, or somebody looks into it.
const TRIES: u32 = 40;
const PAUSE: Duration = Duration::from_millis(50);

/// The log of the tool calls of a chat.
pub fn log(logs: &Path, chat: ChatId) -> PathBuf {
  logs.join(format!("{chat}.jsonl"))
}

/// Removes the conversations that our own loop has kept for this chat and its helpers. Those of Claude Code and Codex
/// belong to them. If the chat is not deleted after that, its agent is told anew what was said.
pub async fn forget_sessions(store: &Arc<Store>, chat: ChatId) -> Result<(), StoreError> {
  let forget = store.write(move |change| {
    let mut find =
      change.prepare("SELECT entry FROM chat_entries WHERE chat = ? AND instr(entry, '\"session\":') > 0")?;
    let mut rows = find.query([chat as i64])?;
    while let Some(row) = rows.next()? {
      let entry = serde_json::from_str::<Entry>(row.get_ref(0)?.as_str()?);
      let named = entry.ok().and_then(|entry| session(entry.what));
      // Ours are numbers, and those of the others are not.
      if let Some(session) = named.and_then(|name| name.parse::<i64>().ok()) {
        change.execute("DELETE FROM api_session WHERE id = ?", params![session])?;
      }
    }
    Ok(())
  });
  forget.await
}

fn session(what: What) -> Option<String> {
  match what {
    What::Step(Step::Session(name))
    | What::Helped(Helped {
      what: HelperNews::Step(Step::Session(name)),
      ..
    }) => Some(name),
    _ => None,
  }
}

/// Removes the log of a chat that is deleted. If that cannot be done now, [`sweep`] does it with the next start.
pub async fn remove_log(logs: &Path, chat: ChatId) {
  let file = log(logs, chat);
  let mut tries = 0;
  loop {
    let error = match tokio::fs::remove_file(&file).await {
      Err(error) if error.kind() != io::ErrorKind::NotFound => error,
      _ => return,
    };
    tries += 1;
    if tries == TRIES {
      tracing::warn!(%error, chat, "the log of a deleted chat cannot be removed now");
      return;
    }
    sleep(PAUSE).await;
  }
}

/// Removes the logs of chats that are no longer there: the runner ended before it could.
pub async fn sweep(logs: PathBuf, chats: HashSet<ChatId>) {
  let sweep = spawn_blocking(move || {
    for file in fs::read_dir(&logs)? {
      let file = file?.path();
      let chat = file.file_stem().and_then(|name| name.to_str()?.parse().ok());
      // Only what is named exactly like one of ours.
      let is_left = |chat: &ChatId| log(&logs, *chat) == file && !chats.contains(chat);
      if let Some(chat) = chat.filter(is_left)
        && let Err(error) = fs::remove_file(&file)
      {
        tracing::warn!(%error, chat, "the log of a deleted chat is still there");
      }
    }
    Ok::<_, io::Error>(())
  });
  if let Err(error) = sweep.await.map_err(io::Error::other).flatten() {
    tracing::warn!(%error, "the logs of the chats cannot be looked through now");
  }
}
