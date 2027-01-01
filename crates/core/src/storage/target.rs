use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use simpleharness_link::data_folder::{
  holds_data, is_a_share, is_empty, is_on_the_network, is_same, keeps_rights, within,
};
use simpleharness_link::storage::Target;
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::{below, shown, system};
use crate::tools::path::is_volume_in_a_folder;

/// So that the app can also work there.
const TO_SPARE: u64 = 200 * 1000 * 1000;
const NAMES: u32 = 100;

/// A folder that agents use without being asked, and all below it.
#[derive(Clone, Debug)]
pub enum WorkedIn {
  Project(PathBuf),
  Trusted(PathBuf),
}

impl WorkedIn {
  fn folder(&self) -> &Path {
    match self {
      Self::Project(folder) | Self::Trusted(folder) => folder,
    }
  }
}

/// Where the data would lie if somebody chose this folder.
pub fn look(from: &Path, chosen: &Path, worked_in: &[WorkedIn], size: u64) -> Result<Target, Told> {
  if is_on_the_network(chosen) {
    return Err(told!("storage.network", folder = shown(chosen)));
  }
  // A short name, a link or a drive made of a folder can lead into the present one, or to a share.
  let real = fs::canonicalize(chosen).ok().filter(|real| real.is_dir());
  let Some(real) = real.filter(|_| chosen.is_absolute()) else {
    return Err(told!("storage.not_a_folder", folder = shown(chosen)));
  };
  if is_on_the_network(&real) {
    return Err(told!("storage.network", folder = shown(chosen)));
  }
  let chosen = PathBuf::from(shown(&real));
  let is_drive = chosen.parent().is_none();
  let to = match !is_drive && is_empty(&chosen) {
    true => chosen,
    false => free_below(from, &chosen)?,
  };
  let free = fits(from, &to, worked_in, size)?;
  Ok(Target {
    folder: shown(&to),
    free,
    size,
  })
}

fn free_below(from: &Path, chosen: &Path) -> Result<PathBuf, Told> {
  // First, for a new name would hide what is wrong with it.
  is_outside(from, chosen)?;
  let first = within(chosen);
  leads_there(&first, &is_link)?;
  if is_same(from, &first) {
    return Err(told!("storage.same", folder = shown(from)));
  }
  if holds_data(chosen) || holds_data(&first) {
    return Err(told!("storage.other_copy", folder = shown(chosen)));
  }
  let numbered = (2..NAMES).map(|number| first.with_file_name(format!("data {number}")));
  let mut names = [first.clone()].into_iter().chain(numbered);
  let free = names.find(|name| is_link(name).is_ok_and(|is_link| !is_link) && (!name.exists() || is_empty(name)));
  free.ok_or_else(|| told!("storage.not_empty", folder = shown(&first)))
}

/// Gives how much is free there. The folder itself need not be there.
pub fn fits(from: &Path, to: &Path, worked_in: &[WorkedIn], size: u64) -> Result<u64, Told> {
  if !to.is_absolute() {
    return Err(told!("storage.not_a_folder", folder = shown(to)));
  }
  if is_a_share(to) {
    return Err(told!("storage.network", folder = shown(to)));
  }
  is_itself(to)?;
  is_outside(from, to)?;
  is_where_no_agent_works(to, worked_in)?;
  if let Some(other) = to.ancestors().find(|around| holds_data(around)) {
    return Err(told!("storage.other_copy", folder = shown(other)));
  }
  if to.exists() && !is_empty(to) {
    return Err(told!("storage.not_empty", folder = shown(to)));
  }
  let there = to.ancestors().find(|around| around.is_dir());
  let there = there.ok_or_else(|| told!("storage.not_a_folder", folder = shown(to)))?;
  let not_writable = |error: io::Error| told!("storage.not_writable", folder = shown(there), why = &error);
  if !keeps_rights(there).map_err(not_writable)? {
    return Err(told!("storage.not_private", folder = shown(to)));
  }
  tempfile::Builder::new()
    .prefix(".simpleharness-")
    .tempdir_in(there)
    .and_then(|tried| fs::write(tried.path().join("tried"), "it can be written"))
    .map_err(not_writable)?;
  let free = system::free(there).map_err(not_writable)?;
  match free >= size.saturating_add(TO_SPARE) {
    true => Ok(free),
    false => Err(told!("storage.no_room", folder = shown(there))),
  }
}

fn is_outside(from: &Path, to: &Path) -> Result<(), Told> {
  let there = to.ancestors().find(|around| around.is_dir()).unwrap_or(to);
  if is_same(from, to) {
    return Err(told!("storage.same", folder = shown(from)));
  }
  let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.into());
  match below(&real(there), &real(from)) {
    Some(_) => Err(told!("storage.inside", folder = shown(to))),
    None => Ok(()),
  }
}

/// Once the app has gone back from there, what is left would be open to every agent that works there.
fn is_where_no_agent_works(to: &Path, worked_in: &[WorkedIn]) -> Result<(), Told> {
  let real_to = real(to);
  // A server that does not answer would hold this up, and nothing on one can be chosen.
  let mut near = worked_in.iter().filter(|one| !is_a_share(one.folder()));
  match near.find(|one| below(&real_to, &real(one.folder())).is_some()) {
    Some(WorkedIn::Project(project)) => Err(told!("storage.in_project", project = shown(project))),
    Some(WorkedIn::Trusted(folder)) => Err(told!("storage.in_trusted", folder = shown(folder))),
    None => Ok(()),
  }
}

/// Also of one that is not there yet: what is there of the way to it can lead elsewhere.
fn real(folder: &Path) -> PathBuf {
  let found = folder.ancestors().find_map(|around| {
    let rest = folder.strip_prefix(around).ok()?;
    Some(fs::canonicalize(around).ok()?.join(rest))
  });
  found.unwrap_or_else(|| folder.into())
}

/// `Ok(false)` if nothing is there, too. Nothing behind a link is looked at.
fn is_link(path: &Path) -> io::Result<bool> {
  match fs::symlink_metadata(path) {
    Ok(found) => Ok(found.is_symlink() && !is_volume_in_a_folder(path)),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
    Err(error) => Err(error),
  }
}

/// From the drive on: a look at what is below a link would already ask the server that it leads to, with the sign-in of the person.
fn leads_there(folder: &Path, is_link: &dyn Fn(&Path) -> io::Result<bool>) -> Result<(), Told> {
  let mut outward: Vec<_> = folder.ancestors().collect();
  outward.reverse();
  // The drive itself is no link, and has no name of its own to look at.
  for around in outward.into_iter().skip(1) {
    match is_link(around) {
      Ok(false) => {}
      Ok(true) => return Err(told!("storage.leads_elsewhere", folder = shown(around))),
      Err(error) => return Err(told!("storage.not_read", file = shown(around), why = &error)),
    }
  }
  Ok(())
}

/// [`look`] has followed all links, so one that is on the way now was put there since.
pub fn is_itself(folder: &Path) -> Result<(), Told> {
  leads_there(folder, &is_link)?;
  let there = folder.ancestors().find(|around| around.is_dir()).unwrap_or(folder);
  let real = fs::canonicalize(there).ok();
  match real.and_then(|real| below(&real, there)) {
    Some(rest) if rest.as_os_str().is_empty() => Ok(()),
    _ => Err(told!("storage.leads_elsewhere", folder = shown(folder))),
  }
}

#[cfg(test)]
mod tests {
  use std::cell::RefCell;

  use super::*;

  #[test]
  fn target_below_a_link_is_never_looked_at() {
    let folder: PathBuf = ["/", "photos", "simpleharness", "data"].iter().collect();
    let link = folder.parent().unwrap();
    let looked_at = RefCell::new(Vec::new());
    let look = |path: &Path| {
      looked_at.borrow_mut().push(path.to_owned());
      Ok(path == link)
    };
    let why = leads_there(&folder, &look).unwrap_err();
    assert_eq!(why.key, "storage.leads_elsewhere");
    assert_eq!(looked_at.into_inner(), [link.parent().unwrap(), link]);
  }
}
