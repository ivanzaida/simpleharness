use std::io;

use security_framework::base::Error;
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use simpleharness_link::told;

use super::Keys;
use crate::secret::Secret;

const NOT_FOUND: i32 = -25300;

/// In the keychain of the person that stays on this Mac.
pub struct MacKeys {
  service: String,
}

impl Default for MacKeys {
  fn default() -> Self {
    Self::under("simpleharness")
  }
}

impl MacKeys {
  pub fn under(service: &str) -> Self {
    Self {
      service: service.into(),
    }
  }
}

impl Keys for MacKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    let value = match get_generic_password(&self.service, name) {
      Ok(value) => value,
      Err(error) => return missing_is(None, error),
    };
    // The error of `from_utf8` would hold the value.
    let value = String::from_utf8(value);
    let value = value.map_err(|_| io::Error::new(io::ErrorKind::InvalidData, told!("keys.not_text_on_a_mac")))?;
    Ok(Some(Secret::new(value)))
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    set_generic_password(&self.service, name, secret.reveal().as_bytes()).map_err(io::Error::other)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    delete_generic_password(&self.service, name).or_else(|error| missing_is((), error))
  }
}

fn missing_is<T>(answer: T, error: Error) -> io::Result<T> {
  match error.code() {
    NOT_FOUND => Ok(answer),
    _ => Err(io::Error::other(error)),
  }
}

#[cfg(test)]
mod tests {
  use super::super::unique;
  use super::*;

  #[test]
  #[ignore = "writes into the keychain of whoever runs it, and takes it out again"]
  fn live_settings_keys_come_back_as_they_were_until_they_are_removed() {
    let keys = MacKeys::under(&format!("simpleharness-test/{}", unique().unwrap()));
    let read = |name: &str| keys.read(name).unwrap().map(|secret| secret.reveal().to_owned());
    keys.remove("a").unwrap();
    assert_eq!(read("a"), None);
    let long = "\u{fc}".repeat(20_000);
    for (name, value) in [("a", "one"), ("A", "two"), ("a", ""), ("a", &long)] {
      keys.write(name, &Secret::new(value)).unwrap();
      assert_eq!(read(name).as_deref(), Some(value));
    }
    assert_eq!(read("A").as_deref(), Some("two"));
    for name in ["a", "A"] {
      keys.remove(name).unwrap();
      assert_eq!(read(name), None);
    }
  }
}
