use std::collections::BTreeMap;
use std::sync::Arc;

use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Listed, Message, Now};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::settings::Change;
use simpleharness_link::told;
use simpleharness_link::worktree::{Busy, Look, Stage, WorktreeId};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::refusal::refused;
use super::room::refusal::fault;
use super::room::{begun, kit, pictures, takes_no_pictures};
use super::rooms::{AtDoor, Rooms};
use super::{Parts, Work};

pub fn is_to_be_made(chat: &Listed) -> bool {
  let worktree = chat.worktree.as_deref();
  worktree.is_some_and(|worktree| matches!(worktree.stage, Stage::Wanted | Stage::Making))
}

/// What git has against a worktree is not said here, but when it is made.
pub async fn will_have(
  parts: &Parts,
  chat: &Listed,
  command: &Command,
  given_up: &CancellationToken,
) -> Result<(), Refusal> {
  let (Command::Skill { .. } | Command::Script { .. }, Some(worktree)) = (command, &chat.worktree) else {
    return Ok(());
  };
  let committed = match parts.worktrees.committed(worktree.id, given_up).await {
    Ok(committed) => Arc::new(committed),
    Err(error) => {
      tracing::debug!(%error, "what a new worktree will have in it cannot be told");
      return Ok(());
    }
  };
  let trusted = kit::trusted(&parts.settings.now(), &chat.project);
  let (commands, command) = (kit::commands(parts, &chat.project, trusted), command.clone());
  let looked = spawn_blocking(move || commands.comes_along(&command, &committed));
  looked.await.map_err(|_| fault())?.map_err(refused)
}

impl Work {
  pub(super) async fn begin_in_worktree(
    &self,
    project: &str,
    mode: Option<Mode>,
    from: Option<&str>,
  ) -> Result<ChatId, Refusal> {
    let mode = self.mode_of_new(project, mode)?;
    kit::is_there(project)?;
    let worktree = self.parts.worktrees.wanted(project, from).await?;
    let chat = self.parts.chats.begin_in(project, mode, Some(worktree)).await?;
    self.remember_choice(project, true).await;
    Ok(chat.id())
  }

  pub(super) fn mode_of_new(&self, project: &str, mode: Option<Mode>) -> Result<Mode, Refusal> {
    let settings = self.parts.settings.now();
    if settings.project(project).is_none() {
      return Err(refused(told!("project.not_in_settings", folder = project)));
    }
    Ok(mode.unwrap_or_else(|| settings.beginning(project).mode))
  }

  /// The chat has begun, whatever becomes of this.
  pub(super) async fn remember_choice(&self, project: &str, on: bool) {
    let settings = &self.parts.settings;
    let is_known = settings
      .now()
      .project(project)
      .is_none_or(|project| project.in_worktree == on);
    let project = project.to_owned();
    if !is_known && let Err(error) = settings.change(Change::ProjectInWorktree { project, on }).await {
      tracing::warn!(%error, "what was chosen for the next chat of a project is not saved");
    }
  }

  /// If the worktree cannot be made, the message is still there with the reason and can be sent again.
  pub(super) async fn say_first(
    &self,
    door: AtDoor,
    listed: &Listed,
    mut message: Message,
    with: &With,
    place: Option<u64>,
  ) -> Result<(), Refusal> {
    self.has_project(listed.id).await?;
    message.images = pictures::fit(message.images, &CancellationToken::new()).await?;
    self.can_be_used(listed.id, &message).await?;
    let by = begun(&self.parts.settings.now(), with)?;
    if let Some(command) = &message.command {
      will_have(&self.parts, listed, command, &door.given_up).await?;
    }
    let chat = self.parts.chats.chat(listed.id).await?;
    chat.wait_first(message, by, place).await?;
    Rooms::begin_beside(door, chat);
    Ok(())
  }

  pub(super) async fn can_run_first(
    &self,
    listed: &Listed,
    message: &Message,
    with: &With,
    given_up: &CancellationToken,
  ) -> Result<(), Refusal> {
    self.has_project(listed.id).await?;
    takes_no_pictures(message)?;
    begun(&self.parts.settings.now(), with)?;
    match &message.command {
      Some(command) => will_have(&self.parts, listed, command, given_up).await,
      None => Ok(()),
    }
  }

  pub(super) async fn look_at_worktree(&self, id: WorktreeId) -> Result<Look, Refusal> {
    let worktrees = &self.parts.worktrees;
    let row = worktrees.row(id).await?;
    let stand = worktrees.stand(&row).await?;
    let chats = worktrees.chats(id).await?;
    Ok(Look {
      busy: self.busy(row.shown().stage, &chats).await?,
      worktree: row.shown(),
      stand,
      chats,
    })
  }

  async fn busy(&self, stage: Stage, chats: &[ChatId]) -> Result<Option<Busy>, Refusal> {
    let (mut works, mut waits, mut commands) = (false, false, 0);
    for chat in chats {
      match self.parts.chats.listed(*chat).await?.now {
        Now::Working => works = true,
        Now::Waiting => waits = true,
        Now::Idle => {}
      }
      commands += self.rooms.running(*chat);
    }
    Ok(match (stage, works, waits, commands) {
      (Stage::Making, ..) => Some(Busy::Making),
      (_, true, ..) => Some(Busy::Working),
      (_, _, true, _) => Some(Busy::WaitsForPerson),
      (.., 0) => None,
      (.., commands) => Some(Busy::Commands(commands)),
    })
  }

  pub(super) async fn remove_worktree(&self, id: WorktreeId, seen: &str) -> Result<Vec<String>, Refusal> {
    let worktrees = &self.parts.worktrees;
    let chats = worktrees.chats(id).await?;
    let remove = async |_: &CancellationToken| Ok(worktrees.remove(id, seen).await?);
    self.rooms.without(&chats, remove).await
  }

  pub(super) async fn restore_worktree(&self, id: WorktreeId) -> Result<(), Refusal> {
    let worktrees = &self.parts.worktrees;
    kit::is_there(&worktrees.row(id).await?.project)?;
    let chats = worktrees.chats(id).await?;
    let restore = async |given_up: &CancellationToken| Ok(worktrees.restore(id, given_up).await.map(drop)?);
    self.rooms.without(&chats, restore).await
  }

  /// One in which another chat works as well stays.
  pub(super) async fn goes_with<'a>(
    &self,
    chat: ChatId,
    seen: &'a BTreeMap<WorktreeId, String>,
  ) -> Result<Option<(WorktreeId, &'a str)>, Refusal> {
    let Parts { chats, worktrees, .. } = &*self.parts;
    let Some(worktree) = chats.listed(chat).await?.worktree else {
      return Ok(None);
    };
    let is_there = matches!(worktree.stage, Stage::Making | Stage::Made);
    if !is_there || worktrees.chats(worktree.id).await?.len() > 1 {
      return Ok(None);
    }
    match seen.get(&worktree.id) {
      Some(seen) => Ok(Some((worktree.id, seen))),
      None => Err(refused(told!("worktree.goes_with_chat"))),
    }
  }
}
