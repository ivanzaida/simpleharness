//! What a project says about itself and a path that a model wrote are not to be trusted: both are followed only by
//! [`Workspace`].

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use simpleharness_link::commands::Offered;
use simpleharness_link::messages::Refusal;
use simpleharness_link::project::{Contents, Found, Page, Surroundings};
use simpleharness_link::scripts::{InFolder, ScriptFolder};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::refusal::refused;
use super::room::Parts;
use super::room::kit::{self, cannot_be_opened, is_there, trusted};
use super::room::refusal::fault;
use crate::instructions::project::{folders, git_folder, git_line, paths};
use crate::scripts::find::Folder;
use crate::scripts::new;
use crate::scripts::trust::{Allowed, Owner};
use crate::tools::path::{MOST_LEVELS, NoPlace, Place, Workspace, is_nothing_there, open, plain, shortened};
use crate::tools::picture;
use crate::tools::replacement::is_held;
use crate::tools::text::{BYTE_ORDER_MARK, LARGEST_FILE, utf_8, utf_16};
pub use lists::Lists;

mod find;
pub mod folders;
mod lists;

const MOST_TEXT: usize = 2 * 1024 * 1024;

pub async fn surroundings(parts: &Parts, project: String) -> Result<Surroundings, Refusal> {
  let Known { trusted, .. } = known(parts, &project).await?;
  let data = parts.data.clone();
  looking(move |_| {
    is_there(&project)?;
    let folders = folders(project.as_ref(), &trusted, Some(&data));
    Ok(Surroundings {
      branch: folders.last().and_then(branch),
      instructions: paths(&folders),
    })
  })
  .await
}

pub async fn page(parts: &Parts, project: String, path: String) -> Result<Page, Refusal> {
  let Known { mut trusted, .. } = known(parts, &project).await?;
  let data = parts.data.clone();
  looking(move |stop| {
    is_there(&project)?;
    // The instructions of the agents come from as far up as this, which only matters on a network share. The trusted
    // folders are left out, for each may be on a computer that is off.
    let repository = folders(project.as_ref(), &[], Some(&data)).pop();
    let repository = repository.and_then(|folder| folder.find(".").ok());
    trusted.extend(repository.map(|place| PathBuf::from(plain(&place.full))));
    let workspace = Workspace::open(project.as_ref(), &trusted, Some(&data));
    let workspace = workspace.map_err(|error| cannot_be_opened(&project, &error))?;
    let place = workspace
      .look_up(&path)
      .map_err(|why| refused(cannot_be_found(&path, why)))?;
    let contents = contents(&place, stop).map_err(|error| refused(cannot_be_read(&place, &error)))?;
    Ok(Page {
      path: place.shown,
      contents,
    })
  })
  .await
}

pub async fn commands(parts: &Parts, project: String) -> Result<Vec<Offered>, Refusal> {
  let Known { trusted, .. } = known(parts, &project).await?;
  let commands = kit::commands(parts, &project, trusted);
  looking(move |_| {
    is_there(&project)?;
    Ok(commands.offered())
  })
  .await
}

/// Of a folder of the person nobody counts any files: they are different in each project.
pub async fn scripts(parts: &Parts, project: Option<String>) -> Result<ScriptFolder, Refusal> {
  let owner = owner(parts, project.as_deref()).await?;
  let allowed = parts.trust.of_folder(owner.as_deref()).await?;
  let (data, home) = (parts.data.clone(), parts.home.clone());
  looking(move |_| {
    let folder = match &project {
      Some(project) => {
        is_there(project)?;
        Folder::of_project(project.as_ref(), Some(&data))
      }
      None => home.as_deref().and_then(Folder::of_person),
    };
    let above = project.as_deref().map(Path::new).or(home.as_deref());
    let path = above.map(Folder::path).unwrap_or_default();
    let found = folder.map(|folder| folder.all()).unwrap_or_default();
    let is_found = |name: &str| found.iter().any(|found| found.name == name);
    let mut names = HashSet::new();
    // One of them can have several versions.
    let gone = allowed
      .iter()
      .filter(|allowed| !is_found(&allowed.name) && names.insert(&*allowed.name));
    let gone: Vec<_> = gone
      .map(|allowed| InFolder {
        name: allowed.name.clone(),
        description: String::new(),
        file: path.join(format!("{}.js", allowed.name)).display().to_string(),
        why_not: Some(told!("script.file_gone")),
        wants: Vec::new(),
        allowed: Some(allowed.uses.wants()),
        asks_again: true,
      })
      .collect();
    let there = found.iter().map(|found| {
      let holds = |allowed: &Allowed| matches!(&found.loaded, Ok(loaded) if allowed.holds_for(loaded));
      let its: Vec<_> = allowed.iter().filter(|allowed| allowed.name == found.name).collect();
      let holding = its.iter().find(|allowed| holds(allowed));
      let (wants, why_not) = match &found.loaded {
        Ok(loaded) => (loaded.uses().wants(), None),
        Err(unusable) => (Vec::new(), Some(unusable.why.clone())),
      };
      InFolder {
        name: found.name.clone(),
        description: found.description_and_input().0,
        file: found.file.clone(),
        why_not,
        wants,
        asks_again: !its.is_empty() && holding.is_none(),
        allowed: holding.or(its.first()).map(|allowed| allowed.uses.wants()),
      }
    });
    Ok(ScriptFolder {
      scripts: there.chain(gone).collect(),
      folder: path.display().to_string(),
    })
  })
  .await
}

pub async fn take_back(parts: &Parts, project: Option<String>, name: &str) -> Result<(), Refusal> {
  let owner = owner(parts, project.as_deref()).await?;
  Ok(parts.trust.take_back(&Owner::new(owner.as_deref(), name)).await?)
}

async fn owner(parts: &Parts, folder: Option<&str>) -> Result<Option<String>, Refusal> {
  Ok(match folder {
    Some(folder) => Some(known(parts, folder).await?.project),
    None => None,
  })
}

pub async fn prepare_scripts(parts: &Parts, project: Option<String>) -> Result<String, Refusal> {
  if let Some(folder) = &project {
    known(parts, folder).await?;
  }
  let home = parts.home.clone();
  looking(move |_| {
    if let Some(folder) = &project {
      is_there(folder)?;
    }
    new::prepare(project.as_deref(), home.as_deref())
      .map(|path| path.display().to_string())
      .map_err(refused)
  })
  .await
}

pub async fn new_script(parts: &Parts, project: Option<String>, name: String) -> Result<String, Refusal> {
  if let Some(project) = &project {
    known(parts, project).await?;
  }
  let home = parts.home.clone();
  looking(move |_| {
    if let Some(project) = &project {
      is_there(project)?;
    }
    new::write(project.as_deref(), home.as_deref(), &name).map_err(refused)
  })
  .await
}

pub async fn find(
  parts: &Parts,
  project: String,
  letters: String,
  changed: Vec<String>,
  reads_again: bool,
) -> Result<Found, Refusal> {
  let Known { trusted, .. } = known(parts, &project).await?;
  let lists = parts.lists.of(&project, trusted, &parts.data, reads_again);
  looking(move |_| Ok(lists.find(&letters, &changed))).await
}

struct Known {
  /// Not the folder itself if that is one of its worktrees.
  project: String,
  trusted: Vec<PathBuf>,
}

/// A project that is no longer in the settings is known as long as it has chats, and so is the worktree of one.
async fn known(parts: &Parts, folder: &str) -> Result<Known, Refusal> {
  let settings = parts.settings.now();
  let of_worktree = match settings.project(folder) {
    Some(_) => None,
    None => parts.worktrees.project_of(folder).await?,
  };
  let project = of_worktree.as_deref().unwrap_or(folder);
  if settings.project(project).is_none() && parts.chats.list(project).await?.is_empty() {
    return Err(refused(told!("project.unknown", folder = shortened(project))));
  }
  Ok(Known {
    trusted: trusted(&settings, project),
    project: project.into(),
  })
}

async fn looking<T: Send + 'static>(
  look: impl FnOnce(&CancellationToken) -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
  let stop = CancellationToken::new();
  let _nobody_waits = stop.clone().drop_guard();
  let looked = spawn_blocking(move || look(&stop)).await;
  looked.unwrap_or_else(|error| {
    tracing::error!(%error, "a project could not be looked at");
    Err(fault())
  })
}

fn branch(repository: &Workspace) -> Option<String> {
  let find = |path: &Path| repository.find(&path.to_string_lossy()).ok();
  let git = git_folder(&repository.find(".").ok()?.full, find)?;
  let head = git_line(&find(&git.join("HEAD"))?)?;
  match head.strip_prefix("ref:") {
    Some(name) => {
      let name = name.trim();
      let name = name.strip_prefix("refs/heads/").unwrap_or(name);
      // No branch can be called so: where Git keeps its names in tables, `.invalid` stands here for older programs.
      (!name.is_empty() && !name.starts_with('.')).then(|| name.to_owned())
    }
    None => {
      let is_commit = head.len() >= 40 && head.bytes().all(|letter| letter.is_ascii_hexdigit());
      is_commit.then(|| head[..7].to_owned())
    }
  }
}

fn contents(place: &Place, stop: &CancellationToken) -> io::Result<Contents> {
  let file = open(place)?;
  // Another program may be writing it, so this is only how large it was.
  let size = file.metadata()?.len();
  let mut file = Wanted { file, stop };
  let mut bytes = Vec::new();
  file.by_ref().take(MOST_TEXT as u64 + 1).read_to_end(&mut bytes)?;
  let other = Contents::Other { bytes: size };

  if picture::is_one(&bytes) {
    if size > LARGEST_FILE {
      return Ok(other);
    }
    file.take(LARGEST_FILE).read_to_end(&mut bytes)?;
    let seen = picture::see(&bytes, stop);
    return Ok(seen.map_or(other, |seen| Contents::Picture(seen.image)));
  }

  let all = match bytes.len() > MOST_TEXT {
    true => size.max(bytes.len() as u64),
    false => bytes.len() as u64,
  };
  bytes.truncate(MOST_TEXT);
  Ok(text(&bytes).map_or(other, |(text, taken)| Contents::Text {
    text,
    missing: all - taken as u64,
  }))
}

/// A character that is cut at the end is left out: we have cut it, or a program has not written the rest yet.
fn text(bytes: &[u8]) -> Option<(String, usize)> {
  let even = bytes.len() & !1;
  // UTF-16 can also end between the two halves of a character. The first one is known by its higher byte.
  let is_cut = bytes[..even].last_chunk().is_some_and(|[one, two]| {
    let higher = if bytes[0] == 0xff { two } else { one };
    (0xd8..=0xdb).contains(higher)
  });
  let end = if is_cut { even - 2 } else { even };
  let wide = utf_16(&bytes[..end]).map(|text| (text, end));
  wide.or_else(|| {
    let text = utf_8(bytes)?;
    Some((
      text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text).to_owned(),
      text.len(),
    ))
  })
}

struct Wanted<'a> {
  file: File,
  stop: &'a CancellationToken,
}

impl Read for Wanted<'_> {
  fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
    match self.stop.is_cancelled() {
      true => Err(io::Error::other(told!("file.given_up"))),
      false => self.file.read(into),
    }
  }
}

fn cannot_be_found(path: &str, why: NoPlace) -> Told {
  let file = shortened(path);
  match why {
    NoPlace::OnTheNetwork => told!("file.on_the_network", file),
    NoPlace::FromADrive => told!("file.from_a_drive", file),
    NoPlace::AStream => told!("file.a_stream", file),
    NoPlace::ADevice if cfg!(target_os = "macos") => told!("file.a_device_on_a_mac", file),
    NoPlace::ADevice => told!("file.a_device", file),
    NoPlace::ABadLink => told!("file.a_bad_link", file),
    NoPlace::TooDeep => told!("file.too_deep", file, count = MOST_LEVELS),
  }
}

fn cannot_be_read(place: &Place, error: &io::Error) -> Told {
  let file = shortened(&place.shown);
  // Windows says of a folder that access to it is denied.
  if place.full.is_dir() {
    return told!("file.a_folder", file);
  }
  match error.kind() {
    _ if is_held(error) => told!("file.in_use", file),
    _ if is_nothing_there(error) => told!("file.gone", file),
    io::ErrorKind::PermissionDenied if cfg!(target_os = "macos") => told!("file.denied_on_a_mac", file),
    io::ErrorKind::PermissionDenied => told!("file.denied", file),
    _ => told!("file.not_read", file, why = error),
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use tokio::runtime::Handle;
  use tokio::sync::oneshot;
  use tokio::time::timeout;

  use super::*;

  #[tokio::test]
  async fn project_is_not_looked_at_for_a_window_that_is_gone() {
    let (begin, begun) = oneshot::channel();
    let (say, said) = oneshot::channel();
    let mut looks = Box::pin(looking(move |stop| {
      begin.send(()).unwrap();
      let stopped = Handle::current().block_on(timeout(Duration::from_secs(60), stop.cancelled()));
      say.send(stopped.is_ok()).unwrap();
      Ok(())
    }));
    tokio::select! {
      looked = &mut looks => panic!("nobody has gone: {looked:?}"),
      begun = begun => begun.unwrap(),
    }
    drop(looks);
    assert!(said.await.unwrap(), "it went on for nobody");
  }

  #[test]
  fn project_file_is_not_read_for_nobody() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.txt"), "one").unwrap();
    let place = Workspace::open(folder.path(), &[], None)
      .unwrap()
      .find("a.txt")
      .unwrap();
    let stop = CancellationToken::new();
    let one = Contents::Text {
      text: "one".into(),
      missing: 0,
    };
    assert_eq!(contents(&place, &stop).unwrap(), one);
    stop.cancel();
    assert!(contents(&place, &stop).is_err());
  }

  #[test]
  fn project_file_that_ends_in_the_middle_of_a_character_is_text() {
    let wide = |text: &str, unit: fn(u16) -> [u8; 2]| -> Vec<u8> {
      let units = text.encode_utf16();
      [0xfeff].into_iter().chain(units).flat_map(unit).collect()
    };
    let (little, big) = (wide("да 🚢", u16::to_le_bytes), wide("да 🚢", u16::to_be_bytes));
    let marked = "\u{feff}да 🚢".as_bytes();
    for (bytes, said, taken) in [
      (&*little, "да 🚢", 12),
      (&*big, "да 🚢", 12),
      (&little[..11], "да ", 8),
      (&big[..10], "да ", 8),
      (&little[..9], "да ", 8),
      (&little[..2], "", 2),
      (marked, "да 🚢", 12),
      (&marked[..11], "да ", 8),
      (b"", "", 0),
    ] {
      assert_eq!(text(bytes), Some((said.to_owned(), taken)), "{bytes:?}");
    }
    for bytes in [
      &b"d\xe9j\xe0 vu"[..],
      b"a\0b",
      b"\xff\xfea\0\0\0",
      b"\xff\xfe\0\xdca\0b\0",
      b"\xff",
    ] {
      assert_eq!(text(bytes), None, "{bytes:?}");
    }
  }
}
