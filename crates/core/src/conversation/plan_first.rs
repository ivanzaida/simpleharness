use rusqlite::Connection;
use simpleharness_link::chat::{ChatId, Entry, Question, Reply, What};
use simpleharness_link::commands::Command;
use simpleharness_link::question::PlanReply;

use super::database::sql;
use super::kind::Kind;
use super::{Chat, ChatError};

impl Chat {
  /// For a turn that begins without a new word of the person: whether their last one was `/plan`, and they have neither said yes
  /// to a plan since nor closed one. So a turn that is tried again can only read as well, and one that a task begins.
  pub async fn still_wants_plan(&self) -> Result<bool, ChatError> {
    self.shared.all_saved().await;
    let chat = self.id();
    Ok(self.shared.store.read(move |look| wants_plan(look, chat)).await?)
  }
}

fn wants_plan(look: &Connection, chat: ChatId) -> rusqlite::Result<bool> {
  let mut backwards = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  let mut closed = Vec::new();
  while let Some(row) = rows.next()? {
    let entry = row.get_ref(0)?.as_str()?;
    if !matches!(Kind::of(entry), Kind::Said | Kind::Asked | Kind::Answered) {
      continue;
    }
    let Ok(Entry {
      number,
      what,
      planned_by,
      command,
      ..
    }) = serde_json::from_str(entry)
    else {
      continue;
    };
    match what {
      What::Said(_) if planned_by.is_none() => return Ok(command == Some(Command::Plan)),
      What::Answered { reply, question } => match reply {
        Reply::Plan(PlanReply::Start { .. }) => return Ok(false),
        Reply::Dropped => closed.push(question),
        _ => {}
      },
      What::Asked {
        question: Question::Plan(_),
        ..
      } if closed.contains(&number) => return Ok(false),
      _ => {}
    }
  }
  Ok(false)
}
