use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::Path;

const ONLY_MINE: u32 = 0o700;

pub fn make_private(folder: &Path) -> io::Result<()> {
  DirBuilder::new().recursive(true).mode(ONLY_MINE).create(folder)?;
  fs::set_permissions(folder, Permissions::from_mode(ONLY_MINE))
}

pub fn rights(folder: &Path) -> io::Result<String> {
  Ok(format!("{:o}", fs::metadata(folder)?.mode() & 0o7777))
}

pub fn set_rights(folder: &Path, rights: &str) -> io::Result<()> {
  let mode = u32::from_str_radix(rights, 8).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
  fs::set_permissions(folder, Permissions::from_mode(mode))
}

pub fn keeps_rights(_: &Path) -> io::Result<bool> {
  Ok(true)
}

pub fn numbers(folder: &Path) -> io::Result<(u32, u64)> {
  let found = fs::metadata(folder)?;
  Ok((found.dev() as u32, found.ino()))
}

pub fn is_in_use(_: &io::Error) -> bool {
  false
}

pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
  fs::rename(new, old)
}

pub fn is_on_the_network(_: &Path) -> bool {
  false
}
