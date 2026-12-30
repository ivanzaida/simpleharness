use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use simpleharness_link::data_folder::{holds_data, is_empty, is_on_the_network, is_same, keeps_rights, within};
use simpleharness_link::storage::Target;
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::{below, shown, system};

/// So that the app can also work there.
const TO_SPARE: u64 = 200 * 1000 * 1000;
const NAMES: u32 = 100;

/// Where the data would lie if somebody chose this folder.
pub fn look(from: &Path, chosen: &Path, size: u64) -> Result<Target, Told> {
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
  let free = fits(from, &to, size)?;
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
  // Not looked behind: a share would be asked with the sign-in of the person.
  let is_link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|found| found.is_symlink());
  let below = first.ancestors().take_while(|folder| *folder != chosen);
  if let Some(link) = below.into_iter().find(|folder| is_link(folder)) {
    return Err(told!("storage.leads_elsewhere", folder = shown(link)));
  }
  if is_same(from, &first) {
    return Err(told!("storage.same", folder = shown(from)));
  }
  if holds_data(chosen) || holds_data(&first) {
    return Err(told!("storage.other_copy", folder = shown(chosen)));
  }
  let numbered = (2..NAMES).map(|number| first.with_file_name(format!("data {number}")));
  let mut names = [first.clone()].into_iter().chain(numbered);
  let free = names.find(|name| !is_link(name) && (!name.exists() || is_empty(name)));
  free.ok_or_else(|| told!("storage.not_empty", folder = shown(&first)))
}

/// Gives how much is free there. The folder itself need not be there.
pub fn fits(from: &Path, to: &Path, size: u64) -> Result<u64, Told> {
  if !to.is_absolute() {
    return Err(told!("storage.not_a_folder", folder = shown(to)));
  }
  if is_on_the_network(to) {
    return Err(told!("storage.network", folder = shown(to)));
  }
  is_itself(to)?;
  is_outside(from, to)?;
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

/// [`look`] has followed all links, so one that is on the way now was put there since.
pub fn is_itself(folder: &Path) -> Result<(), Told> {
  let there = folder.ancestors().find(|around| around.is_dir()).unwrap_or(folder);
  let real = fs::canonicalize(there).ok();
  match real.and_then(|real| below(&real, there)) {
    Some(rest) if rest.as_os_str().is_empty() => Ok(()),
    _ => Err(told!("storage.leads_elsewhere", folder = shown(folder))),
  }
}
