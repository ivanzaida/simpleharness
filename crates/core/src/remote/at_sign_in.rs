use std::io;

/// Has the system start this program when the person signs in, so that the computer is there without a window.
pub enum AtSignIn {
  /// The whole line of the command.
  Starts(String),
  /// In a build for development, whose program lies where it is deleted later.
  Never,
}

impl AtSignIn {
  pub fn set(&self, is_wanted: bool) {
    let Self::Starts(command) = self else { return };
    let command = is_wanted.then_some(command.as_str());
    if let Err(error) = system::keep(command) {
      tracing::warn!(%error, "the start at the sign-in is not as it should be");
    }
  }
}

#[cfg(windows)]
mod system {
  use std::io;

  use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
  use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
  use windows::core::{PCWSTR, w};

  const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
  const NAME: PCWSTR = w!("simpleharness-remote");

  pub fn keep(command: Option<&str>) -> io::Result<()> {
    // SAFETY: all texts end with a zero, and the length is that of the text in bytes, with its zero.
    let done = unsafe {
      match command {
        Some(command) => {
          let text: Vec<u16> = command.encode_utf16().chain([0]).collect();
          let length = size_of_val(&text[..]) as u32;
          RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            length,
          )
        }
        None => RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME),
      }
    };
    match done {
      ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
      error => Err(io::Error::from_raw_os_error(error.0 as i32)),
    }
  }
}

#[cfg(not(windows))]
mod system {
  use std::io;

  pub fn keep(command: Option<&str>) -> io::Result<()> {
    match command {
      Some(_) => Err(io::ErrorKind::Unsupported.into()),
      None => Ok(()),
    }
  }
}

/// As Windows splits it again. A path has no quotation mark in it.
pub fn command(parts: &[&std::path::Path]) -> io::Result<String> {
  let quoted = parts.iter().map(|part| {
    let part = part.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    // A backslash before the last mark would take its meaning away.
    Ok(format!("\"{}\"", part.trim_end_matches('\\')))
  });
  Ok(quoted.collect::<io::Result<Vec<_>>>()?.join(" "))
}
