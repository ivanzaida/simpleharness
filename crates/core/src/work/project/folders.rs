//! Another computer's window has no dialog of this one's system, so the runner says which folders there are.

use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use simpleharness_link::folders::{Folders, Inside, Places, Subfolder};
use simpleharness_link::messages::Refusal;
use simpleharness_link::project::{Folder, name_of};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::{looking, refused};
use crate::tools::path::{
  asks_the_person, can_be_named, drives, home, is_hidden, is_link, is_nothing_there, kind_of, leads_to,
  on_this_computer, own_folders, plain, shortened,
};

const MOST: usize = 5000;
/// A disk that is asleep takes some seconds. One that is on a computer that is off can take minutes.
const LONGEST: Duration = Duration::from_secs(10);

/// Without a `path` it begins beside the last of the `projects`.
pub async fn inside(path: Option<String>, projects: Vec<String>) -> Result<Folders, Refusal> {
  let asked = path.clone();
  let look = looking(move |stop| {
    let path = path.unwrap_or_else(|| beginning(&projects));
    Ok(look(path, &projects, stop))
  });
  match timeout(LONGEST, look).await {
    Ok(looked) => looked,
    Err(_) => {
      let path = asked.unwrap_or_else(|| home().map(|home| plain(&home)).unwrap_or_default());
      let why = no_answer(&path);
      Ok(not_opened(path, why))
    }
  }
}

fn no_answer(folder: &str) -> Told {
  match cfg!(target_os = "macos") {
    true => told!("folder.no_answer_on_a_mac", folder = shortened(folder)),
    false => told!("folder.no_answer", folder = shortened(folder)),
  }
}

pub async fn make(within: String, name: String) -> Result<Folder, Refusal> {
  let why = no_answer(&within);
  let make = looking(move |_| {
    let name = name.trim();
    if !can_be_named(name) {
      return Err(refused(match cfg!(windows) {
        true => told!("folder.no_such_name_on_windows", name = shortened(name)),
        false => told!("folder.no_such_name", name = shortened(name)),
      }));
    }
    let above = found(&within).map_err(|why| refused(cannot_be_opened(&within, &why)))?;
    let folder = above.join(name);
    fs::create_dir(&folder).map_err(|error| {
      refused(match error.kind() {
        io::ErrorKind::AlreadyExists => told!("folder.is_there", name),
        _ => told!("folder.not_made", name, folder = shortened(&within), why = &error),
      })
    })?;
    Ok(Folder {
      path: plain(&folder),
      kind: kind_of(&folder),
    })
  });
  timeout(LONGEST, make).await.unwrap_or_else(|_| Err(refused(why)))
}

fn beginning(projects: &[String]) -> String {
  let last = projects.last().and_then(|folder| Path::new(folder).parent());
  let last = last.filter(|folder| folder.is_dir()).map(Path::to_owned);
  let begin = last.or_else(home).or_else(|| drives().into_iter().next());
  begin.map(|folder| plain(&folder)).unwrap_or_default()
}

fn look(path: String, projects: &[String], stop: &CancellationToken) -> Folders {
  let folder = match found(&path) {
    Ok(folder) => folder,
    Err(error) => {
      let why = cannot_be_opened(&path, &error);
      return not_opened(path, why);
    }
  };
  let name = plain(&folder);
  let inside = match all_in(&folder, projects, stop) {
    Ok((all, left_out)) => Inside::Folders { all, left_out },
    Err(error) => Inside::NotOpened(cannot_be_opened(&name, &error)),
  };
  Folders {
    above: above(&folder),
    path: name,
    places: places(),
    inside,
  }
}

fn not_opened(path: String, why: Told) -> Folders {
  Folders {
    above: above(Path::new(&path)),
    path,
    places: places(),
    inside: Inside::NotOpened(why),
  }
}

/// It asks no disk, for one that does not answer must not take the others with it.
fn places() -> Places {
  Places {
    home: home().map(|home| plain(&home)),
    own: own_folders().iter().map(|folder| plain(folder)).collect(),
    drives: drives().iter().map(|drive| plain(drive)).collect(),
  }
}

fn above(folder: &Path) -> Option<String> {
  let above = folder.parent().filter(|above| above.is_absolute())?;
  Some(plain(above))
}

/// Through its links, and only from the top on: a relative one would depend on where the runner was started.
fn found(path: &str) -> io::Result<PathBuf> {
  let path = Path::new(path);
  if !path.is_absolute() {
    return Err(io::ErrorKind::NotFound.into());
  }
  let found = path.canonicalize()?;
  match fs::metadata(&found)?.is_dir() {
    true => Ok(found),
    false => Err(io::ErrorKind::NotADirectory.into()),
  }
}

fn all_in(folder: &Path, projects: &[String], stop: &CancellationToken) -> io::Result<(Vec<Subfolder>, usize)> {
  let mut all = Vec::new();
  for entry in fs::read_dir(folder)? {
    if stop.is_cancelled() {
      break;
    }
    // One that has just gone is none.
    let Ok(entry) = entry else { continue };
    let name = entry.file_name().into_string();
    if let (Some(is_link), Ok(name)) = (folder_or_link(&entry), name) {
      all.push((name.to_lowercase(), name, is_link));
    }
  }
  all.sort_unstable();
  let left_out = all.len().saturating_sub(MOST);
  all.truncate(MOST);
  let projects: HashSet<&str> = projects.iter().map(String::as_str).collect();
  let all = all.into_iter().map_while(|(_, name, is_link)| {
    let path = folder.join(&name);
    (!stop.is_cancelled()).then(|| Subfolder {
      has_git: !is_link && !asks_the_person(&path) && path.join(".git").symlink_metadata().is_ok(),
      is_project: projects.contains(&*plain(&path)),
      name,
      is_link,
    })
  });
  Ok((all.collect(), left_out))
}

/// Whether it is a link. `None` for all that is no folder, and for a link to another computer, which would be asked for it.
fn folder_or_link(entry: &DirEntry) -> Option<bool> {
  let kind = entry.file_type().ok()?;
  if !kind.is_dir() && !kind.is_symlink() || is_hidden(entry) {
    return None;
  }
  if kind.is_symlink() {
    let leads = on_this_computer(&entry.path(), &leads_to).ok()?;
    // A disk that appears as a folder looks like one.
    return leads.is_dir().then(|| is_link(&entry.path()).unwrap_or(true));
  }
  Some(false)
}

fn cannot_be_opened(folder: &str, error: &io::Error) -> Told {
  let home = home().map(|home| plain(&home));
  let who = home.as_deref().map(name_of);
  let folder = shortened(folder);
  match (error.kind(), who) {
    _ if is_nothing_there(error) => told!("settings.no_folder", folder),
    (io::ErrorKind::PermissionDenied, Some(who)) if cfg!(target_os = "macos") => {
      told!("folder.denied_on_a_mac", who, folder, why = error)
    }
    (io::ErrorKind::PermissionDenied, Some(who)) => told!("folder.denied", who, folder, why = error),
    _ => told!("folder.not_opened", folder, why = error),
  }
}
