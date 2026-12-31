use std::io;

use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::base::Error;
use security_framework::passwords::{delete_generic_password, generic_password, set_generic_password_options};
use security_framework::passwords_options::PasswordOptions;
use simpleharness_devices::Safe;
use zeroize::Zeroizing;

const SERVICE: &str = "simpleharness";
const NOT_FOUND: i32 = -25300;

/// They are in no backup and go to no other device.
pub struct Keychain;

impl Safe for Keychain {
  fn read(&self, name: &str) -> io::Result<Option<Zeroizing<String>>> {
    let secret = match generic_password(options(name)) {
      Ok(secret) => secret,
      Err(error) => return missing_is(None, error),
    };
    // The error of `from_utf8` would hold the secret.
    let secret = String::from_utf8(secret).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    Ok(Some(Zeroizing::new(secret)))
  }

  fn write(&self, name: &str, secret: &str) -> io::Result<()> {
    self.remove(name)?;
    let mut options = options(name);
    let here =
      SecAccessControl::create_with_protection(Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly), 0);
    options.set_access_control(here.map_err(io::Error::other)?);
    set_generic_password_options(secret.as_bytes(), options).map_err(io::Error::other)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    delete_generic_password(SERVICE, name).or_else(|error| missing_is((), error))
  }
}

fn options(name: &str) -> PasswordOptions {
  PasswordOptions::new_generic_password(SERVICE, name)
}

fn missing_is<T>(answer: T, error: Error) -> io::Result<T> {
  match error.code() {
    NOT_FOUND => Ok(answer),
    _ => Err(io::Error::other(error)),
  }
}
