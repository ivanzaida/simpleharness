//! `ReplaceFileW` would keep rights, attributes and streams by itself, but it moves twice: after its errors 1176 and
//! 1177, or a crash between the moves, no file is left under the name. So a plain rename puts the new file in place.

use std::fs;
use std::io;
use std::path::Path;

use tempfile::{NamedTempFile, TempPath};

#[cfg_attr(windows, path = "replacement/windows.rs")]
#[cfg_attr(target_os = "macos", path = "replacement/mac.rs")]
mod system;

pub use system::{
  is_held, make_folder, move_to_free, open_alone, open_folder, open_to_replace, remove_file, remove_folder, replace,
  still_is, write_beside,
};

pub fn changed(shown: &str) -> String {
  format!("`{shown}` has changed since you read it. Read it again, then edit it.")
}

pub fn keep_beside(name: &Path, file: &Path, contents: &[u8]) -> io::Result<TempPath> {
  let linked = make_as(name, |name| fs::hard_link(file, name));
  linked.map(NamedTempFile::into_temp_path).or_else(|error| {
    tracing::debug!(%error, "no second name for a file, so it is copied");
    write_beside(name, Some(file), contents)
  })
}

/// Under exactly this name, for the chat knows it already.
fn make_as<T>(name: &Path, make: impl FnMut(&Path) -> io::Result<T>) -> io::Result<NamedTempFile<T>> {
  let mut named = tempfile::Builder::new();
  named
    .prefix(name.file_name().unwrap_or_default())
    .rand_bytes(0)
    .make_in(name.parent().unwrap_or(name), make)
}
