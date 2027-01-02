use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Listed, Message, Now};
use simpleharness_link::commands::Command;
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::server::Switches;
use simpleharness_link::settings::Change;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::{Busy, InProject, Kept, Look, Obstacle, Stage, Stand, WorktreeId};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::refusal::refused;
use super::room::refusal::fault;
use super::room::{begun, can_be_given, kit, prepare_message};
use super::rooms::{AtDoor, Rooms, busy};
use super::{Parts, Work};
use crate::tools::in_worktrees::keep_empty;
use crate::worktrees::of_helpers::OfHelper;
use crate::worktrees::of_projects::Owner;
use crate::worktrees::table::Row;

/// The window that has begun a chat opens it a moment later. Without this its servers would be connected twice.
const UNTIL_IT_IS_OPEN: Duration = Duration::from_secs(5);

const PATIENCE: Duration = Duration::from_secs(30);

struct OfChat {
  helper: Option<u32>,
  made_by_chat: bool,
  id: WorktreeId,
}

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
  pub(super) async fn begin_chat(
    &self,
    project: &str,
    mode: Option<Mode>,
    in_worktree: bool,
    from: Option<&str>,
    servers: Switches,
  ) -> Result<ChatId, Refusal> {
    let mode = self.mode_of_new(project, mode)?;
    let worktree = if in_worktree {
      kit::is_there(project)?;
      Some(self.parts.worktrees.wanted(project, from).await?)
    } else {
      None
    };
    let switches_one = !servers.is_empty();
    let chat = self.parts.chats.begin_in(project, mode, worktree, servers).await?.id();
    if switches_one {
      self.told_servers().await;
      let hold = self.parts.servers.hold(chat);
      tokio::spawn(async move {
        sleep(UNTIL_IT_IS_OPEN).await;
        drop(hold);
      });
    }
    Ok(chat)
  }

  fn mode_of_new(&self, project: &str, mode: Option<Mode>) -> Result<Mode, Refusal> {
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
    prepare_message(&mut message, &CancellationToken::new()).await?;
    self.can_be_used(listed.id, &message).await?;
    let by = begun(&self.parts.settings.now(), with)?;
    if let Some(command) = &message.command {
      will_have(&self.parts, listed, command, &door.given_up).await?;
    }
    let chat = self.parts.chats.chat(listed.id).await?;
    chat.wait_first(message, by.clone(), place).await?;
    self.parts.settings.sent(&listed.project, by);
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
    can_be_given(message)?;
    let can_be_hidden = self.rooms.covers(&listed.project).cover().await;
    can_be_hidden.map_err(|why| refused(Told::said(why)))?;
    begun(&self.parts.settings.now(), with)?;
    match &message.command {
      Some(command) => will_have(&self.parts, listed, command, given_up).await,
      None => Ok(()),
    }
  }

  pub(super) async fn look_at_worktree(&self, id: WorktreeId) -> Result<Look, Refusal> {
    let row = self.parts.worktrees.row(id).await?;
    let stand = self.parts.worktrees.stand(&row).await?;
    self.look_with(&row, stand).await
  }

  pub(super) async fn look_at_worktree_for_a_while(&self, id: WorktreeId) -> Result<Look, Refusal> {
    let row = self.parts.worktrees.row(id).await?;
    let stand = self.parts.worktrees.stand_within(&row, PATIENCE).await?;
    self.look_with(&row, stand).await
  }

  async fn look_with(&self, row: &Row, stand: Stand) -> Result<Look, Refusal> {
    Ok(Look {
      busy: self.busy(row).await?,
      worktree: row.shown(),
      stand,
      chats: self.parts.worktrees.chats(row.id).await?,
    })
  }

  async fn busy(&self, row: &Row) -> Result<Option<Busy>, Refusal> {
    let Parts { chats, worktrees, .. } = &*self.parts;
    let (mut works, mut waits, mut commands) = (false, false, 0);
    let of_helpers = worktrees.helpers_with(row.id).await?;
    let made_by = worktrees.made_by_chats(row.id).await?;
    let all = worktrees.chats(row.id).await?;
    // Those that work in it themselves are looked at one by one.
    let looked_at = if made_by.is_empty() { &*all } else { &[] };
    works |= self.rooms.helper_in(row.top.as_ref(), looked_at).is_some();
    commands += self.rooms.all_running_below(row.top.as_ref(), looked_at);
    for chat in all {
      let listed = chats.listed(chat).await?;
      if made_by.contains(&chat) {
        // Its agent can turn to it at any moment.
        works |= listed.now == Now::Working;
        waits |= listed.now == Now::Waiting;
        continue;
      }
      if listed.worktree.is_some_and(|own| own.id == row.id) {
        works |= listed.now == Now::Working;
        waits |= listed.now == Now::Waiting;
        commands += self.rooms.running(chat);
        continue;
      }
      commands += self.rooms.running_below(chat, row.top.as_ref());
      let Some(room) = self.rooms.there(chat) else { continue };
      let own = of_helpers.iter().filter(|own| own.chat == chat);
      for helper in own
        .filter_map(|own| own.helper)
        .filter(|helper| room.helpers().is_at_work(*helper))
      {
        match room.chat().is_asking(helper) {
          true => waits = true,
          false => works = true,
        }
      }
    }
    Ok(match (row.shown().stage, works, waits, commands) {
      (Stage::Making, ..) => Some(Busy::Making),
      (_, true, ..) => Some(Busy::Working),
      (_, _, true, _) => Some(Busy::WaitsForPerson),
      (.., 0) => None,
      (.., commands) => Some(Busy::Commands(commands)),
    })
  }

  /// Refused if somebody works in it. Nobody begins there until `work` is done.
  async fn with_nobody_in<T>(
    &self,
    id: WorktreeId,
    work: impl AsyncFnOnce(&CancellationToken) -> Result<T, Refusal>,
  ) -> Result<T, Refusal> {
    let worktrees = &self.parts.worktrees;
    let top = worktrees.row(id).await?.top;
    let work = async |given_up: &CancellationToken| {
      self.rooms.terminals().empties(top.as_ref()).await?;
      work(given_up).await
    };
    let of_helpers = worktrees.helpers_with(id).await?;
    let chats = worktrees.chats(id).await?;
    if !worktrees.made_by_chats(id).await?.is_empty() {
      let if_free = async |given_up: &CancellationToken| {
        let row = worktrees.row(id).await?;
        let _nobody = keep_empty(row.top.as_ref()).ok_or_else(busy)?;
        match self.busy(&row).await? {
          Some(Busy::Making) | None => work(given_up).await,
          Some(_) => Err(busy()),
        }
      };
      let done = self.rooms.while_nobody_begins(&chats, if_free).await?;
      self.parts.chats.refresh_open_changes(&chats);
      return Ok(done);
    }
    let _nobody = keep_empty(top.as_ref()).ok_or_else(busy)?;
    if of_helpers.is_empty() {
      if self.rooms.others_work_in(top.as_ref(), &chats) {
        return Err(busy());
      }
      let done = self.rooms.without(&chats, work).await?;
      self.parts.chats.refresh_open_changes(&chats);
      return Ok(done);
    }
    let mut held = Vec::new();
    for OfHelper { chat, helper, .. } in of_helpers {
      if let (Some(room), Some(helper)) = (self.rooms.there(chat), helper) {
        held.push(room.helpers().takes_worktree_in_hand(helper).ok_or_else(busy)?);
      }
    }
    match self.busy(&worktrees.row(id).await?).await? {
      Some(Busy::Making) | None => {
        let done = work(&CancellationToken::new()).await?;
        self.parts.chats.refresh_open_changes(&chats);
        Ok(done)
      }
      Some(_) => Err(busy()),
    }
  }

  pub(super) async fn remove_worktree(&self, id: WorktreeId, seen: &str) -> Result<Vec<String>, Refusal> {
    let remove = async |_: &CancellationToken| Ok(self.parts.worktrees.remove(id, seen).await?);
    self.with_nobody_in(id, remove).await
  }

  pub(super) async fn forget_worktree(&self, id: WorktreeId) -> Result<(), Refusal> {
    let forget = async |_: &CancellationToken| Ok(self.parts.worktrees.forget_gone(id).await?);
    self.with_nobody_in(id, forget).await
  }

  pub(super) async fn restore_worktree(&self, id: WorktreeId) -> Result<(), Refusal> {
    let worktrees = &self.parts.worktrees;
    kit::is_there(&worktrees.row(id).await?.project)?;
    let restore = async |given_up: &CancellationToken| Ok(worktrees.restore(id, given_up).await.map(drop)?);
    self.with_nobody_in(id, restore).await
  }

  pub(super) async fn worktrees_of_chat(&self, chat: ChatId) -> Result<Vec<WorktreeOfChat>, Refusal> {
    let all = self.all_there_of_chat(chat).await?.into_iter();
    let looks = all.map(
      async |OfChat {
               helper,
               made_by_chat,
               id,
             }| {
        let name_of_helper = match helper {
          Some(helper) => self.parts.chats.chat(chat).await?.name_of_helper(helper).await?,
          None => None,
        };
        Ok(WorktreeOfChat {
          helper,
          name_of_helper,
          made_by_chat,
          look: self.look_at_worktree(id).await?,
        })
      },
    );
    join_all(looks).await.into_iter().collect()
  }

  /// One that nobody has any more is left out: nobody could say what it belongs to.
  pub(super) async fn all_worktrees(&self) -> Result<Vec<Kept>, Refusal> {
    let Parts { chats, worktrees, .. } = &*self.parts;
    let owners = worktrees.owners().await?;
    let all = worktrees.there().await?.into_iter();
    let owned = all.filter_map(|row| Some((owners.get(&row.id).copied()?, row)));
    let kept = owned.map(async |(Owner { chat, helper }, row)| {
      let name = async |helper| chats.chat(chat).await.ok()?.name_of_helper(helper).await.ok()?;
      let name_of_helper = match helper {
        Some(helper) => name(helper).await,
        None => None,
      };
      Kept {
        worktree: row.shown(),
        name_of_helper,
        project: row.project,
        chat,
      }
    });
    Ok(join_all(kept).await)
  }

  pub(super) async fn worktrees_in_project(&self, project: &str) -> Result<InProject, Refusal> {
    let projects = self.folders_with(project)?;
    let folder = project.to_owned();
    let is_there = spawn_blocking(move || kit::is_there(&folder));
    match timeout(PATIENCE, is_there).await {
      Ok(is_there) => is_there.map_err(|_| fault())??,
      Err(_) => {
        return Ok(InProject {
          all: Vec::new(),
          why_not_all: Some(Obstacle::DoesNotAnswer),
        });
      }
    }
    Ok(self.parts.worktrees.in_project(project, projects, PATIENCE).await?)
  }

  pub(super) async fn look_at_made_with_git(&self, project: &str, folder: &str) -> Result<Stand, Refusal> {
    self.folders_with(project)?;
    Ok(
      self
        .parts
        .worktrees
        .stand_of_made_with_git(project, folder, PATIENCE)
        .await?,
    )
  }

  fn folders_with(&self, project: &str) -> Result<Vec<String>, Refusal> {
    let settings = self.parts.settings.now();
    if settings.project(project).is_none() {
      return Err(refused(told!("project.not_in_settings", folder = project)));
    }
    Ok(settings.projects.iter().map(|project| project.folder.clone()).collect())
  }

  async fn all_there_of_chat(&self, chat: ChatId) -> Result<Vec<OfChat>, Refusal> {
    let Parts { chats, worktrees, .. } = &*self.parts;
    let of = |id, helper| OfChat {
      helper,
      made_by_chat: false,
      id,
    };
    let own = chats.listed(chat).await?.worktree.map(|own| of(own.id, None));
    let of_helpers = worktrees.of_helpers(chat).await?.into_iter();
    let made = worktrees.of_chat(chat).await?.into_iter().map(|row| OfChat {
      made_by_chat: true,
      ..of(row.id, None)
    });
    let all = own
      .into_iter()
      .chain(of_helpers.map(|own| of(own.worktree, own.helper)));
    let mut there = Vec::new();
    for of in all.chain(made) {
      if matches!(worktrees.row(of.id).await?.shown().stage, Stage::Making | Stage::Made) {
        there.push(of);
      }
    }
    Ok(there)
  }

  /// One in which another chat works as well stays.
  pub(super) async fn goes_with<'a>(
    &self,
    chat: ChatId,
    seen: &'a BTreeMap<WorktreeId, String>,
  ) -> Result<Vec<(WorktreeId, &'a str)>, Refusal> {
    let mut go = Vec::new();
    for OfChat { id, .. } in self.all_there_of_chat(chat).await? {
      if self.parts.worktrees.chats(id).await?.len() == 1 {
        let seen = seen.get(&id).ok_or_else(|| refused(told!("worktree.goes_with_chat")))?;
        go.push((id, seen.as_str()));
      }
    }
    Ok(go)
  }
}
