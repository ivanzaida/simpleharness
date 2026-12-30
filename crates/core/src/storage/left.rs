use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, Path};

use simpleharness_link::data_folder::{Filled, Home, is_same};

use super::list::{Kind, LIST, Listed, read_list};
use super::system;

const OF_THE_APP: &str = "simpleharness";

/// What was moved, or half copied, goes once a runner works in the folder that counts. `false` if something is still held or its
/// disk is not there: then it is for later.
pub fn settles(home: &Home, folder: &Path) -> io::Result<bool> {
  let Some(mut place) = home.read()? else { return Ok(true) };
  if !is_same(&place.folder, folder) || !place.is_begun {
    return Ok(true);
  }
  if let Some(before) = place.before.clone() {
    if !is_whole_disk_there(&before) {
      return Ok(false);
    }
    // Without a list nobody knows what of it was ours.
    if let Some(all) = read_list(folder)?
      && !removes(&before, &all)
    {
      return Ok(false);
    }
    if !is_same(&before, home.folder()) {
      let _ = fs::remove_dir(&before);
      let around = before.parent().filter(|around| around.ends_with(OF_THE_APP));
      let _ = around.map(fs::remove_dir);
    }
    // Read again, for a window can have written meanwhile.
    place = home.read()?.unwrap_or(place);
    place.before = None;
    home.write(&place)?;
  }
  if let Some(filled) = place.filled.clone() {
    let is_the_one = is_same(&filled.folder, folder);
    if !is_the_one && !clears(&filled) {
      return Ok(false);
    }
    place = home.read()?.unwrap_or(place);
    place.filled = None;
    home.write(&place)?;
    if is_the_one {
      let _ = fs::remove_file(folder.join(LIST));
    }
  }
  Ok(true)
}

/// `false` if something of it is still there.
pub fn clears(filled: &Filled) -> bool {
  let folder = &filled.folder;
  if !is_whole_disk_there(folder) {
    return false;
  }
  if folder.exists() {
    let all = match read_list(folder) {
      Ok(all) => all.unwrap_or_default(),
      Err(error) => {
        tracing::warn!(%error, "nobody knows what was copied into the new folder");
        return false;
      }
    };
    if !removes(folder, &all) {
      return false;
    }
    for own in [LIST.to_owned(), format!("{LIST}.new")] {
      let _ = fs::remove_file(folder.join(own));
    }
  }
  // Only those that are empty go.
  filled.made.iter().for_each(|made| _ = fs::remove_dir(made));
  true
}

/// A folder that has something else in it stays.
pub fn removes(folder: &Path, all: &[Listed]) -> bool {
  let leads_elsewhere = |listed: &&Listed| {
    let is_folder = |found: fs::Metadata| found.is_dir();
    listed.kind == Kind::Folder && !fs::symlink_metadata(folder.join(&listed.path)).is_ok_and(is_folder)
  };
  let elsewhere: HashSet<&Path> = all.iter().filter(leads_elsewhere).map(|listed| &*listed.path).collect();
  let mut are_gone = true;
  for listed in all.iter().rev() {
    let is_ours = listed
      .path
      .components()
      .all(|part| matches!(part, Component::Normal(_)));
    if !is_ours || listed.path.ancestors().any(|around| elsewhere.contains(around)) {
      continue;
    }
    match remove(&folder.join(&listed.path), listed.kind) {
      Ok(()) => {}
      Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty) => {}
      Err(error) => {
        tracing::debug!(%error, "something of a folder that goes is still in use");
        are_gone = false;
      }
    }
  }
  are_gone
}

fn remove(path: &Path, kind: Kind) -> io::Result<()> {
  let found = fs::symlink_metadata(path)?;
  match kind {
    Kind::Folder => fs::remove_dir(path),
    Kind::Link if found.is_symlink() => system::removes_link(path, &found),
    Kind::File if found.is_file() => {
      system::may_be_removed(path, &found)?;
      fs::remove_file(path)
    }
    // Somebody has put something else there.
    Kind::Link | Kind::File => Ok(()),
  }
}

fn is_whole_disk_there(folder: &Path) -> bool {
  folder.ancestors().last().is_some_and(Path::exists)
}
