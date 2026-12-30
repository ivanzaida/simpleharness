use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, Path};

use simpleharness_link::data_folder::{Before, Filled, Found, Home, is_on_disk, is_same, set_rights};

use super::list::{Kind, LIST, Listed, NEW_LIST, read_list};
use super::{Copied, system};

const OF_THE_APP: &str = "simpleharness";

/// What was moved, or half copied, goes once a runner works in the folder that counts. `false` if something is still held or its
/// disk is not there: then it is for later.
pub fn settles(home: &Home, folder: &Path) -> io::Result<bool> {
  let Some(mut place) = home.read()? else { return Ok(true) };
  if !is_same(&place.folder, folder) || !place.is_begun {
    return Ok(true);
  }
  if let Some(Before { folder: before, mark }) = place.before.clone() {
    match mark.find(&before) {
      Found::DiskAway => return Ok(false),
      Found::Gone => {}
      Found::There => {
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
      }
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

/// `false` if something of it is still there, or if its disk is not.
pub fn clears(filled: &Filled) -> bool {
  if !is_ours(filled) {
    return leaves(filled);
  }
  match read_list(&filled.folder) {
    Ok(all) => empties(filled, &all.unwrap_or_default()) && leaves(filled),
    Err(error) => {
      tracing::warn!(%error, "nobody knows what was copied into the new folder");
      false
    }
  }
}

/// As [`clears`], by those who have just made it: the list also names what they had not come to.
pub fn undoes(filled: &Filled, copied: &Copied) -> bool {
  let is_done = copied.list.is_none() || is_ours(filled) && empties(filled, &copied.all);
  is_done && leaves(filled)
}

fn is_ours(filled: &Filled) -> bool {
  filled
    .mark
    .is_some_and(|mark| mark.find(&filled.folder) == Found::There)
}

fn empties(filled: &Filled, all: &[Listed]) -> bool {
  let is_done = removes(&filled.folder, all);
  if is_done {
    for own in [LIST, NEW_LIST] {
      let _ = fs::remove_file(filled.folder.join(own));
    }
  }
  is_done
}

fn leaves(filled: &Filled) -> bool {
  let folder = &filled.folder;
  if !is_on_disk(folder, filled.disk) {
    return false;
  }
  if filled.mark.is_some() && folder.exists() && !is_ours(filled) {
    return true;
  }
  if let Some(rights) = filled.rights.as_ref().filter(|_| is_ours(filled))
    && let Err(error) = set_rights(folder, rights)
  {
    tracing::warn!(%error, "the folder that was chosen is still open only to the person");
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
