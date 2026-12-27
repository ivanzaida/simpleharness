//! A press on a notice comes with the address of the chat: Windows starts this program with it. Anybody else can do that
//! too, with whatever they like in it.

use std::ffi::OsString;
use std::path::Path;

use simpleharness_link::address::chat_in;
use simpleharness_link::chat::ChatId;
use simpleharness_link::local::door::Door;

use crate::desk::Desk;

#[cfg(target_os = "macos")]
pub mod mac;

pub enum Started {
  HandedOver,
  AsWindow { door: Option<Door>, chat: Option<ChatId> },
}

pub async fn started(data: &Path, argument: Option<OsString>) -> Started {
  let is_from_outside = argument.is_some();
  let chat = argument.and_then(|argument| chat_in(argument.to_str()?));
  let door = match is_from_outside {
    true => Door::or_hand_over(data, chat).await,
    false => Door::beside_others(data).await.map(Some),
  };
  match door {
    Ok(None) => Started::HandedOver,
    Ok(door) => Started::AsWindow { door, chat },
    Err(error) => {
      tracing::warn!("a press on a notice will not find this window: {error}");
      Started::AsWindow { door: None, chat }
    }
  }
}

pub async fn listens(mut door: Door, desk: Desk) {
  loop {
    if let Some(chat) = door.next().await {
      desk.opens(chat);
    }
    desk.comes_to_front();
  }
}

pub fn comes_with(desk: &Desk, address: &str) {
  if let Some(chat) = chat_in(address) {
    desk.opens(chat);
  }
  desk.comes_to_front();
}
