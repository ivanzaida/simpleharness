//! Where a path really leads, and whether that is inside the workspace.

use std::io;
use std::path::{Component, Path, PathBuf, Prefix, PrefixComponent};

/// The folder the tools may work in.
pub struct Workspace {
  /// As the disk spells it: absolute, through no link, and beginning with `\\?\`.
  root: PathBuf,
}

/// A path inside the workspace. There need not be anything there.
pub struct Place {
  /// As the disk spelled it when it was looked up. It begins with `\\?\`, so Windows takes every name in it as it is:
  /// for no device, and without dropping a dot at the end. A link that somebody puts in its way later is followed all
  /// the same.
  pub full: PathBuf,
  /// From the workspace, with `/` between the parts.
  pub shown: String,
}

impl Workspace {
  pub fn open(folder: &Path) -> io::Result<Self> {
    let root = folder.canonicalize()?;
    if !root.is_dir() {
      return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(Self { root })
  }

  /// Follows the path to where it ends. The error is for the model.
  pub fn find(&self, path: &str) -> Result<Place, String> {
    let spelled = self.spelled(path)?;
    // What is there decides where the path leads. The rest of it is not there, so it cannot lead elsewhere.
    let mut there = spelled.as_path();
    let mut full = loop {
      match there.canonicalize() {
        Ok(real) => break real,
        // A link to something that is gone: to create a file here would create it at the other end.
        Err(error) if there.symlink_metadata().is_ok() => {
          return Err(format!(
            "`{path}` leads to something that cannot be found: {error}. Take another path."
          ));
        }
        Err(_) => there = there.parent().ok_or_else(|| outside(path))?,
      }
    };
    full.extend(spelled.strip_prefix(there).into_iter().flat_map(Path::components));

    let inside = full.strip_prefix(&self.root).map_err(|_| outside(path))?;
    let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
    let shown = if parts.is_empty() { ".".into() } else { parts.join("/") };
    Ok(Place { full, shown })
  }

  /// The absolute path that is meant, by its spelling alone. It touches no disk: to look at `\\server\share` would
  /// already send the person's sign-in to that server.
  fn spelled(&self, path: &str) -> Result<PathBuf, String> {
    // After `\\?\` Windows takes `/` for a part of the name. Here it is the same everywhere.
    let path_with_one_separator = path.replace('/', "\\");
    let parts = Path::new(&path_with_one_separator);
    let mut full = match parts.components().next() {
      Some(Component::Prefix(prefix)) => match prefix.kind() {
        Prefix::Disk(_) if !parts.has_root() => {
          return Err(format!(
            "`{path}` depends on the current folder of a drive. Give a path relative to the workspace."
          ));
        }
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => PathBuf::from(format!(r"\\?\{}:\", char::from(letter))),
        _ if is_same_share(prefix, &self.root) => top(&self.root),
        _ => return Err(outside(path)),
      },
      Some(Component::RootDir) => top(&self.root),
      _ => self.root.clone(),
    };
    for part in parts.components() {
      match part {
        Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
        // Like Windows, before any link is followed.
        Component::ParentDir => {
          full.pop();
        }
        Component::Normal(name) => {
          let name = name.to_string_lossy();
          if name.contains(':') {
            return Err(format!(
              "`{path}` names a stream inside a file. Give the path of a file, without a colon."
            ));
          }
          if is_device(&name) {
            return Err(format!("`{path}` names a device of Windows. Give the path of a file."));
          }
          full.push(&*name);
        }
      }
    }
    Ok(full)
  }
}

fn outside(path: &str) -> String {
  format!(
    "`{path}` is outside the workspace, and only files inside it can be used. Give a path relative to the workspace."
  )
}

/// The drive or the network share a path is on.
fn top(path: &Path) -> PathBuf {
  path.ancestors().last().unwrap_or(path).into()
}

fn is_same_share(prefix: PrefixComponent, root: &Path) -> bool {
  let share = |prefix: PrefixComponent| match prefix.kind() {
    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
      Some((server.to_ascii_lowercase(), share.to_ascii_lowercase()))
    }
    _ => None,
  };
  match root.components().next() {
    Some(Component::Prefix(own)) => share(prefix).is_some_and(|asked| share(own) == Some(asked)),
    _ => false,
  }
}

/// Windows 10 also takes `nul.txt` for the device, and hardly any program could open a file of that name.
fn is_device(name: &str) -> bool {
  let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
  match stem.strip_prefix("COM").or(stem.strip_prefix("LPT")) {
    Some(number) => number.chars().count() == 1 && "123456789¹²³".contains(number),
    None => matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A share that does not exist: `spelled` must not look for it. Everything else about paths is in `tests/tools.rs`.
  #[test]
  fn path_on_a_network_share_is_told_by_its_spelling() {
    let workspace = Workspace {
      root: PathBuf::from(r"\\?\UNC\server\share\app"),
    };
    let file = PathBuf::from(r"\\?\UNC\server\share\app\src\a.rs");
    for own in [
      r"src\a.rs",
      r"\\Server\Share\app\src\a.rs",
      "//server/share/app/src/a.rs",
      r"\app\src\a.rs",
    ] {
      assert_eq!(workspace.spelled(own).as_ref(), Ok(&file), "{own}");
    }
    for other in [
      r"\\server\other\app\a.rs",
      r"\\elsewhere\share\app\a.rs",
      r"\\?\UNC\elsewhere\share\a.rs",
    ] {
      assert!(workspace.spelled(other).is_err(), "{other}");
    }

    let local = Workspace {
      root: PathBuf::from(r"\\?\C:\app"),
    };
    assert!(local.spelled(r"\\server\share\app\a.rs").is_err());
  }
}
