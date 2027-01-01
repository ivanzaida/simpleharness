use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use jiff::{Timestamp, ZonedDateTime};
use simpleharness_link::chat::ChatId;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::daily::Daily;
use super::room::{Parts, Room};
use super::rooms::Rooms;
use super::standstill::Standstill;
use crate::conversation::{Chat, ChatError, Upcoming};

const NEXT_TRY: Duration = Duration::from_secs(60);

pub struct Timekeeper(Mutex<Option<AbortOnDropHandle<()>>>);

impl Timekeeper {
  pub fn begin(parts: Arc<Parts>, rooms: Arc<Rooms>, still: Arc<Standstill>, daily: Daily) -> Self {
    let task = tokio::spawn(keep_time(parts, rooms, still, daily));
    Self(Mutex::new(Some(AbortOnDropHandle::new(task))))
  }

  pub async fn close(&self) {
    if let Some(task) = self.0.lock().await.take() {
      task.abort();
      let _ = task.await;
    }
  }
}

/// Without the chats of a project that was removed: there nobody would see what an agent does. If it is added again, they are
/// back with all that is planned in them.
fn there(parts: &Parts, all: &BTreeMap<ChatId, Upcoming>) -> Vec<(ChatId, Upcoming)> {
  let settings = parts.settings.now();
  let there = all
    .iter()
    .filter(|(_, upcoming)| settings.project(&upcoming.project).is_some());
  there.map(|(chat, upcoming)| (*chat, upcoming.clone())).collect()
}

pub fn waits_for(parts: &Parts) -> Option<String> {
  let there = there(parts, &parts.chats.timetable().borrow());
  let next = there.iter().map(|(_, upcoming)| upcoming.next).min()?;
  let next = next.to_zoned_datetime(parts.clock.now().time_zone().clone());
  let (chats, next) = (there.len(), next.strftime("%Y-%m-%d %H:%M"));
  Some(format!(
    "messages are planned in {chats} chats, the next one for {next}"
  ))
}

async fn keep_time(parts: Arc<Parts>, rooms: Arc<Rooms>, still: Arc<Standstill>, daily: Daily) {
  let mut timetable = parts.chats.timetable();
  let mut settings = parts.settings.follow();
  let mut clock = parts.clock.follow();
  let mut standstill = still.follow();
  let mut done = daily.follow();
  let mut gate = rooms.gate().follow();
  let mut begins = JoinSet::new();
  let mut holds = HashMap::new();
  loop {
    // Before anything is looked at, so that no change is missed.
    settings.mark_unchanged();
    clock.mark_unchanged();
    standstill.mark_unchanged();
    done.mark_unchanged();
    gate.mark_unchanged();
    still.save().await;
    // One right after the other: what is due by `now` is missed only if everything still stands still then.
    let (now, goes_since) = (parts.clock.now(), still.goes_since());
    let pass = rooms.gate().enters();
    let mut planned = there(&parts, &timetable.borrow_and_update());
    if pass.is_none() {
      planned.clear();
    }
    let looks = planned.iter().map(|(chat, _)| look(&parts, *chat, &now, goes_since));
    let mut is_well = true;
    for (looked, (chat, _)) in join_all(looks).await.into_iter().zip(&planned) {
      match looked {
        Ok(Some(chat)) => _ = begins.spawn(begin(rooms.clone(), chat)),
        Ok(None) => {}
        Err(error) => {
          tracing::warn!(%error, chat, "what is planned in a chat cannot be looked at now");
          is_well = false;
        }
      }
    }
    let can_begin = pass.is_some();
    drop(pass);
    let there = there(&parts, &timetable.borrow_and_update());
    let mut held = |chat| holds.remove(chat).unwrap_or_else(|| parts.servers.hold(*chat));
    let now_held = there.iter().map(|(chat, _)| (*chat, held(chat))).collect();
    holds = now_held;
    let wakes = there.iter().filter_map(|(_, upcoming)| upcoming.wakes);
    // What cannot be looked at now would wake us at once, again and again.
    let wakes = wakes.filter(|wakes| (is_well && can_begin) || *wakes > now.timestamp());
    let wakes = wakes.chain(daily.begins_what_is_due(now.timestamp()));
    if let Some(wakes) = wakes.min() {
      parts.clock.wakes_at(wakes);
    }
    tokio::select! {
      Ok(()) = clock.changed() => {}
      () = sleep(NEXT_TRY), if !is_well => {}
      Ok(()) = timetable.changed() => {}
      Ok(()) = settings.changed() => {}
      Ok(()) = standstill.changed() => {}
      Ok(()) = done.changed() => {}
      Ok(()) = gate.changed() => {}
      Some(_) = begins.join_next(), if !begins.is_empty() => {}
    }
  }
}

async fn look(
  parts: &Parts,
  chat: ChatId,
  now: &ZonedDateTime,
  goes_since: Option<Timestamp>,
) -> Result<Option<Arc<Chat>>, ChatError> {
  let chat = parts.chats.chat(chat).await?;
  let begins = chat.look_at_the_clock(now, goes_since).await?;
  Ok(begins.then_some(chat))
}

async fn begin(rooms: Arc<Rooms>, chat: Arc<Chat>) {
  let go_on = async |room: &Room, given_up: &CancellationToken| {
    // Why one of them cannot go stands there already.
    let _ = room.go_on(given_up).await;
    Ok(())
  };
  while chat.next_to_send().is_some() {
    if let Err(why) = rooms.begin_once_open(chat.id(), go_on).await {
      chat.cannot_begin(why);
    }
  }
}
