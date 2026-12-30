use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

pub fn make_private(folder: &Path) -> io::Result<()> {
  DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
  fs::rename(new, old)
}

pub fn is_on_the_network(_: &Path) -> bool {
  false
}
