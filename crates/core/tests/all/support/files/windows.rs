use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FILE_SHARE_READ: u32 = 0x1;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type Held = File;

/// Others can read it, but nobody can write, replace or remove it before this is dropped.
pub fn nobody_changes(file: &Path) -> Held {
  let mut open = OpenOptions::new();
  open.read(true).share_mode(FILE_SHARE_READ).open(file).unwrap()
}

pub fn nobody_opens(file: &Path) -> Held {
  OpenOptions::new().read(true).share_mode(0).open(file).unwrap()
}

pub struct Unlisted(PathBuf);

impl Unlisted {
  fn icacls(&self, change: [&str; 2]) {
    let changed = Command::new("icacls").arg(&self.0).args(change).output().unwrap();
    assert!(changed.status.success(), "{changed:?}");
  }
}

impl Drop for Unlisted {
  fn drop(&mut self) {
    self.icacls(["/remove:d", "*S-1-1-0"]);
  }
}

/// S-1-1-0 is "Everyone" in every language of Windows.
pub fn nobody_lists(folder: &Path) -> Unlisted {
  let folder = Unlisted(folder.into());
  folder.icacls(["/deny", "*S-1-1-0:(RD)"]);
  folder
}

pub fn to_be_run(_: &Path) {}

pub fn log_in_use(file: &Path) -> File {
  let mut open = OpenOptions::new();
  open.write(true).create(true).truncate(false).share_mode(0);
  open.open(file).unwrap()
}

pub fn made_and_written(file: &Path) -> (u64, u64) {
  let found = fs::metadata(file).unwrap();
  (found.creation_time(), found.last_write_time())
}

pub fn junction(link: &Path, target: &Path) {
  // `mklink` takes no `/`.
  let whole = |path: &Path| path.to_str().unwrap().replace('/', r"\");
  let made = Command::new("cmd")
    .args(["/c", "mklink", "/J"])
    .args([whole(link), whole(target)])
    .output()
    .unwrap();
  assert!(made.status.success(), "{made:?}");
}

/// To a folder.
pub fn remove_link(link: &Path) {
  fs::remove_dir(link).unwrap();
}

/// Not every person may make one.
pub fn link_to_file(link: &Path, target: &Path) -> io::Result<()> {
  symlink_file(target, link)
}

pub fn link_to_folder(link: &Path, target: &Path) -> io::Result<()> {
  symlink_dir(target, link)
}

pub fn quiet(command: &mut Command) -> &mut Command {
  command.creation_flags(CREATE_NO_WINDOW)
}
