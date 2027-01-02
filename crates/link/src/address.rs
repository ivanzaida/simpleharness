use std::fmt::{self, Display, Formatter};

use crate::chat::ChatId;

pub const APP_USER_MODEL_ID: &str = "simpleharness";
pub const SCHEME: &str = "simpleharness";

const ON: &str = "/on/";
/// As many letters as a device has in its id, with room for longer ones.
const LONGEST_ID: usize = 64;

/// Anybody can call such an address, a page on the web too. So it names a chat, and all else that stands in one is nothing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address {
  chat: ChatId,
  computer: Option<String>,
}

impl From<ChatId> for Address {
  fn from(chat: ChatId) -> Self {
    Self { chat, computer: None }
  }
}

impl Address {
  /// `None` if no device can have this id.
  pub fn on(computer: &str, chat: ChatId) -> Option<Self> {
    let is_id = (1..=LONGEST_ID).contains(&computer.len()) && computer.bytes().all(|letter| letter.is_ascii_hexdigit());
    (is_id && chat > 0).then(|| Self {
      chat,
      computer: Some(computer.to_owned()),
    })
  }

  pub fn read(address: &str) -> Option<Self> {
    let names = address.strip_prefix(SCHEME)?.strip_prefix("://chat/")?;
    match names.split_once(ON) {
      Some((number, computer)) => Self::on(computer, chat(number)?),
      None => chat(names).map(Self::from),
    }
  }

  pub fn chat(&self) -> ChatId {
    self.chat
  }

  /// The id of the device. `None` for this computer.
  pub fn computer(&self) -> Option<&str> {
    self.computer.as_deref()
  }
}

impl Display for Address {
  fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
    write!(to, "{SCHEME}://chat/{}", self.chat)?;
    match &self.computer {
      Some(computer) => write!(to, "{ON}{computer}"),
      None => Ok(()),
    }
  }
}

pub fn of_chat(chat: ChatId) -> String {
  Address::from(chat).to_string()
}

fn chat(number: &str) -> Option<ChatId> {
  // `parse` would take a sign as well.
  let is_number = number.bytes().all(|letter| letter.is_ascii_digit());
  number.parse().ok().filter(|chat| is_number && *chat > 0)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn address_names_a_chat_and_nothing_else() {
    for chat in [1, 12, u64::MAX] {
      assert_eq!(Address::read(&of_chat(chat)), Some(chat.into()));
      let there = Address::on("0123abcd", chat).unwrap();
      assert_eq!(Address::read(&there.to_string()), Some(there));
    }
    let long = format!("simpleharness://chat/{}", "1".repeat(1000));
    for other in [
      "",
      "simpleharness:",
      "simpleharness://chat",
      "simpleharness://chat/",
      "simpleharness://chat/0",
      "simpleharness://chat/-1",
      "simpleharness://chat/+1",
      "simpleharness://chat/ 1",
      "simpleharness://chat/1/",
      "simpleharness://chat/1?mode=autopilot",
      "simpleharness://chat/1#2",
      r"simpleharness://chat/1\..\..\a.exe",
      "simpleharness://chat/1/../../settings",
      "simpleharness://chat/%31",
      "simpleharness://chat/\u{661}",
      "simpleharness://chat/1\0",
      "simpleharness://chat/1/on/",
      "simpleharness://chat/1/on/../../settings",
      "simpleharness://chat/1/on/a/on/b",
      "simpleharness://chat/0/on/0123abcd",
      "simpleharness://delete/1",
      "simpleharness://chat/18446744073709551616",
      "https://chat/1",
      r"C:\a folder\1",
      "--1",
      &long,
    ] {
      assert_eq!(Address::read(other), None, "{other}");
    }
  }
}
