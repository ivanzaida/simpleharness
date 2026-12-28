#![allow(dead_code, unused_imports)]

use std::path::Path;

#[cfg_attr(windows, path = "files/windows.rs")]
#[cfg_attr(target_os = "macos", path = "files/mac.rs")]
mod system;

pub use system::{
  Held, junction, link_to_file, link_to_folder, log_in_use, made_and_written, nobody_changes, nobody_lists,
  nobody_opens, quiet, remove_link, to_be_run,
};

/// As people of this system write a path that a test gives with `/` or `\`.
pub fn native(path: &str) -> String {
  match cfg!(windows) {
    true => path.trim_start_matches(r"\\?\").replace('/', r"\"),
    false => path.replace('\\', "/"),
  }
}

/// Windows takes both slashes, so there it stays as it was written.
pub fn either_slash(path: &str) -> String {
  match cfg!(windows) {
    true => path.into(),
    false => path.replace('\\', "/"),
  }
}

/// The folder has to be there, and `path` in it need not.
pub fn whole(folder: &Path, path: &str) -> String {
  native(folder.canonicalize().unwrap().join(path).to_str().unwrap())
}
