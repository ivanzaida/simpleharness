#[macro_use]
mod prompts;

pub mod accounts;
pub mod agent;
pub mod browser;
pub mod clock;
pub mod commands;
pub mod conversation;
pub mod event;
mod halves;
#[cfg(windows)]
pub mod hands;
/// On a Mac there are no hands yet, but what a log says of them can be read.
#[cfg(not(windows))]
pub mod hands {
  mod app;
  mod did;

  pub use app::{App, Largest, Program};
  pub use did::{Did, Done, Way};
}
pub mod helpers;
mod here;
pub mod hidden;
pub mod imports;
pub mod instructions;
pub mod keys;
pub mod mcp;
pub mod process;
pub mod question;
mod reach;
pub mod scripts;
pub mod secret;
pub mod secrets;
pub mod server;
pub mod settings;
pub mod skills;
pub mod storage;
pub mod store;
pub mod tasks;
pub mod times;
pub mod tools;
pub mod update;
pub mod work;
pub mod worktrees;

#[cfg(test)]
#[path = "../tests/all/support/files.rs"]
mod test_files;

#[cfg(test)]
#[path = "../tests/all/support/port.rs"]
mod test_port;

#[cfg(test)]
#[path = "../tests/all/support/work.rs"]
mod test_work;
