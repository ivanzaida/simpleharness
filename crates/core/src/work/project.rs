//! What a window shows of a project's folder: what the agents find there, and single files for the person to read.
//!
//! What a project says about itself is not to be trusted, and a path is often one that a model wrote. So both are followed
//! like in the tools, by [`Workspace`].

use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use simpleharness_link::messages::Refusal;
use simpleharness_link::project::{Contents, Page, Surroundings};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

use super::refusal::refused;
use super::room::Parts;
use super::room::kit::{cannot_be_opened, is_there, trusted};
use super::room::refusal::fault;
use crate::instructions::project::{beginning, folders, paths};
use crate::tools::path::{MOST_LEVELS, NoPlace, Place, Workspace, open, plain, shortened};
use crate::tools::picture;
use crate::tools::text::{BYTE_ORDER_MARK, LARGEST_FILE, utf_8, utf_16};

/// Of a text file, in bytes. A person looks at a file here and does not work with it.
const MOST_TEXT: usize = 2 * 1024 * 1024;
/// Of a file of Git's that holds one line.
const MOST_OF_A_LINE: usize = 4 * 1024;

/// What the agents find in a project now.
pub async fn surroundings(parts: &Parts, project: String) -> Result<Surroundings, Refusal> {
  let trusted = known(parts, &project).await?;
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

/// A file, by a path that means the same as in a call of a tool.
pub async fn page(parts: &Parts, project: String, path: String) -> Result<Page, Refusal> {
  let mut trusted = known(parts, &project).await?;
  let data = parts.data.clone();
  looking(move |stop| {
    is_there(&project)?;
    // The instructions of the agents come from as far up as this. It only matters on a network share. Where the root is
    // does not depend on the trusted folders, and each may be on a computer that is off, so nobody looks for them here.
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

/// The trusted folders of a project that a window can know: one of the settings, or that of a chat, which stays when the
/// project is taken from the settings. Nothing else is looked at.
async fn known(parts: &Parts, project: &str) -> Result<Vec<PathBuf>, Refusal> {
  let settings = parts.settings.now();
  if settings.project(project).is_none() && parts.chats.list(project).await?.is_empty() {
    return Err(refused(format!("There is no project `{project}`.")));
  }
  Ok(trusted(&settings, project))
}

/// Works on a thread where it may block. The token is cancelled once nobody waits for it any more.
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

/// What is checked out in the repository with this root, as Git 2.56 writes it down.
fn branch(repository: &Workspace) -> Option<String> {
  let first_line = |path: &str| {
    let place = repository.find(path).ok()?;
    let (text, _) = beginning(&place, MOST_OF_A_LINE).ok()?;
    Some(text.lines().next()?.trim().to_owned())
  };
  let head = first_line(".git/HEAD").or_else(|| {
    // In a worktree and in a submodule it is a file that names the folder.
    let git = first_line(".git")?;
    first_line(&format!("{}/HEAD", git.strip_prefix("gitdir:")?.trim()))
  })?;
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
  // One more than is shown tells whether there is more.
  file.by_ref().take(MOST_TEXT as u64 + 1).read_to_end(&mut bytes)?;
  let other = Contents::Other { bytes: size };

  if picture::is_one(&bytes) {
    if size > LARGEST_FILE {
      return Ok(other);
    }
    file.take(LARGEST_FILE).read_to_end(&mut bytes)?;
    // What is broken or takes too much memory cannot be shown either.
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

/// What the bytes say, if they are text, and how many of them that took. A character that is cut at the end is left out: we
/// have cut it, or a program that has not written the rest yet.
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

/// A file that is only read for as long as somebody waits for it. It can be large, and the way to it slow.
struct Wanted<'a> {
  file: File,
  stop: &'a CancellationToken,
}

impl Read for Wanted<'_> {
  fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
    match self.stop.is_cancelled() {
      true => Err(io::Error::other("nobody waits for it any more")),
      false => self.file.read(into),
    }
  }
}

/// For the person, unlike what [`NoPlace`] says by itself.
fn cannot_be_found(path: &str, why: NoPlace) -> String {
  match why {
    NoPlace::OnTheNetwork => format!(
      "`{path}` is on a network share outside this project. Windows would send your sign-in to that server as soon as \
       anybody looked, so nobody has. If you know the share, add the folder to the project's trusted folders."
    ),
    NoPlace::FromADrive => {
      format!("Nobody can tell which file `{path}` is: that depends on the current folder of the drive.")
    }
    NoPlace::AStream => format!("`{path}` names a stream inside a file, and only whole files can be shown."),
    NoPlace::ADevice => format!("`{path}` is the name of a device of Windows and not of a file."),
    NoPlace::ABadLink => format!("`{path}` goes through a link that cannot be followed."),
    NoPlace::TooDeep => format!(
      "`{}` leads deeper than {MOST_LEVELS} folders below the drive, and nothing from so far down is shown.",
      shortened(path)
    ),
  }
}

fn cannot_be_read(place: &Place, error: &io::Error) -> String {
  let shown = &place.shown;
  // Windows says of a folder that access to it is denied.
  if place.full.is_dir() {
    return format!("`{shown}` is a folder, and only files can be shown.");
  }
  match (error.raw_os_error().map(|code| code as u32), error.kind()) {
    (Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION), _) => {
      format!("Another program has `{shown}` open and lets nobody else read it. Close it there, or try again later.")
    }
    (_, io::ErrorKind::NotFound) => format!("`{shown}` is not there. It may have been moved, renamed or deleted."),
    (_, io::ErrorKind::PermissionDenied) => format!("Windows does not let you read `{shown}`."),
    _ => format!("`{shown}` cannot be read: {error}."),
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
      // It ends by itself as well, or a failing test would never do so.
      let stopped = Handle::current().block_on(timeout(Duration::from_secs(10), stop.cancelled()));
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
    // Something else than a cut end is no text.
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
