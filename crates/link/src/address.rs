use crate::chat::ChatId;

/// Under this Windows finds the name and the symbol that a notice has.
pub const APP: &str = "simpleharness";
pub const SCHEME: &str = "simpleharness";

pub fn of_chat(chat: ChatId) -> String {
  format!("{SCHEME}://chat/{chat}")
}

/// Anybody can call such an address, a page on the web too. So it names a chat, and all else that stands in one is nothing.
pub fn chat_in(address: &str) -> Option<ChatId> {
  let number = address.strip_prefix(SCHEME)?.strip_prefix("://chat/")?;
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
      assert_eq!(chat_in(&of_chat(chat)), Some(chat));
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
      "simpleharness://delete/1",
      "simpleharness://chat/18446744073709551616",
      "https://chat/1",
      r"C:\a folder\1",
      "--1",
      &long,
    ] {
      assert_eq!(chat_in(other), None, "{other}");
    }
  }
}
