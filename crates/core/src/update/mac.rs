use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use shipmap_sdk::VerifiedArtifact;
use simpleharness_link::told;

use super::Installer;
use super::record::Ended;

/// No installer puts the app there, so all the others are never asked for.
pub fn installer() -> Option<Arc<dyn Installer>> {
  None
}

pub fn shows_no_window(_: &mut Command) {}

pub struct Running;

pub fn running(_: u32) -> io::Result<Running> {
  Ok(Running)
}

pub fn installs(_: &VerifiedArtifact, _: Running, _: &Path) -> Ended {
  Ended::NotBegun(told!("update.not_installed"))
}

pub fn opens(_: &Path) -> io::Result<()> {
  Err(io::ErrorKind::Unsupported.into())
}
