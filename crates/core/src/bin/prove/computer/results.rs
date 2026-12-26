use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub fn make<T>(what: &str, ending: &str, make: fn(&Path) -> io::Result<T>) -> io::Result<(PathBuf, T)> {
  let program = env::current_exe()?;
  let folder = program.parent().and_then(|debug| debug.parent()).unwrap_or(&program);
  let folder = folder.join("prove");
  fs::create_dir_all(&folder)?;
  let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d-%H%M%S");
  first_free(&folder, &format!("{what}-{now}"), ending, make)
}

/// Another run can end in the same second.
fn first_free<T>(
  folder: &Path,
  name: &str,
  ending: &str,
  make: fn(&Path) -> io::Result<T>,
) -> io::Result<(PathBuf, T)> {
  let mut path = folder.join(format!("{name}{ending}"));
  let mut number = 1;
  loop {
    match make(&path) {
      Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
        number += 1;
        path = folder.join(format!("{name}-{number}{ending}"));
      }
      made => return made.map(|made| (path, made)),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::fs::File;

  use super::*;

  #[test]
  fn prove_computer_writes_over_no_table_of_the_same_second() {
    let folder = tempfile::tempdir().unwrap();
    for text in ["the first", "the second", "the third"] {
      let (path, _) = first_free(folder.path(), "computer-codex-now", ".md", |path| {
        File::create_new(path)
      })
      .unwrap();
      fs::write(path, text).unwrap();
    }
    let read = |name: &str| fs::read_to_string(folder.path().join(name)).unwrap();
    assert_eq!(read("computer-codex-now.md"), "the first");
    assert_eq!(read("computer-codex-now-2.md"), "the second");
    assert_eq!(read("computer-codex-now-3.md"), "the third");

    let missing = folder.path().join("missing");
    let why = first_free(&missing, "notepad-now", "", |path| fs::create_dir(path)).unwrap_err();
    assert_eq!(why.kind(), io::ErrorKind::NotFound);
  }
}
