use rusqlite::Connection;
use simpleharness_link::chat::{ChatId, Entry, Question, Reply, What};
use simpleharness_link::commands::Command;
use simpleharness_link::question::PlanReply;

use super::database::sql;
use super::kind::Kind;
use super::{Chat, ChatError};
use crate::commands::PlanFirst;

impl Chat {
  pub async fn still_wants_plan(&self) -> Result<bool, ChatError> {
    self.shared.all_saved().await;
    let chat = self.id();
    let plan = self.shared.store.read(move |look| look_up(look, chat)).await?;
    Ok(plan == PlanFirst::Wanted)
  }
}

pub(super) fn look_up(look: &Connection, chat: ChatId) -> rusqlite::Result<PlanFirst> {
  let mut backwards = look.prepare_cached("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC")?;
  let mut rows = backwards.query([sql(chat)])?;
  let mut closed = Vec::new();
  while let Some(row) = rows.next()? {
    let entry = row.get_ref(0)?.as_str()?;
    if !matches!(
      Kind::of(entry),
      Kind::Said | Kind::SentBy | Kind::Asked | Kind::Answered
    ) {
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
      What::Said(_) if planned_by.is_none() && command != Some(Command::Goal) => {
        return Ok(match command {
          Some(Command::Plan) => PlanFirst::Wanted,
          _ => PlanFirst::NotWanted,
        });
      }
      // A command can have the agent show a plan first, but only the person can do without one.
      What::SentBy { .. } if command == Some(Command::Plan) => return Ok(PlanFirst::Wanted),
      What::Answered { reply, question } => match reply {
        Reply::Plan(PlanReply::Start { .. }) => return Ok(PlanFirst::Approved),
        Reply::Dropped => closed.push(question),
        _ => {}
      },
      What::Asked {
        question: Question::Plan(_),
        ..
      } if closed.contains(&number) => return Ok(PlanFirst::NotWanted),
      _ => {}
    }
  }
  Ok(PlanFirst::NotWanted)
}
