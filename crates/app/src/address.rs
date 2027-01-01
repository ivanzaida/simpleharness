//! A press on a notice comes with the address of the chat: Windows starts this program with it. Anybody else can do that
//! too, with whatever they like in it.

use std::ffi::OsString;
use std::path::Path;

use simpleharness_link::address::Address;
use simpleharness_link::local::door::Door;

use crate::computers::Computers;

#[cfg(target_os = "macos")]
pub mod mac;

pub enum Started {
  HandedOver,
  AsWindow { door: Option<Door>, chat: Option<Address> },
}

pub async fn started(data: &Path, argument: Option<OsString>) -> Started {
  let is_from_outside = argument.is_some();
  let chat = argument.and_then(|argument| Address::read(argument.to_str()?));
  let door = match is_from_outside {
    true => Door::or_hand_over(data, chat.clone()).await,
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

pub async fn listens(mut door: Door, computers: Computers) {
  loop {
    if let Some(chat) = door.next().await {
      computers.opens(chat);
    }
    computers.here().comes_to_front();
  }
}

pub fn comes_with(computers: &Computers, address: &str) {
  if let Some(chat) = Address::read(address) {
    computers.opens(chat);
  }
  computers.here().comes_to_front();
}
