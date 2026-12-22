//! Goes through a folder the way both `list_files` and `search` see it.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::{DirEntry, WalkBuilder, WalkState};
use tokio_util::sync::CancellationToken;

use super::answer::Few;
use crate::tools::path::{Place, plain};
use crate::tools::tool::Call;

/// Where to look: a folder, or a single file.
pub struct Start {
  pub place: Place,
  /// The folder of the workspace that the place is in: the project's or a trusted one. Without git, a `.gitignore` above it
  /// does not count.
  top: PathBuf,
  include_ignored: bool,
  /// The folder with the runner's own data, if it is somewhere below. It is left out.
  data: Option<PathBuf>,
}

/// What a walk did not get to see.
pub struct Missed {
  unread: Few,
  /// The folder with the runner's own data, if the walk came by.
  data: Option<PathBuf>,
}

impl Missed {
  /// For the model, so that it does not take what is missing for something that is not there.
  pub fn notes(&self) -> String {
    let mut notes = self.unread.note("Could not be read");
    if let Some(data) = &self.data {
      notes += &format!(
        "[Left out: `{}`, where simpleharness keeps its own data, such as chats and sign-ins. To look into it, give its \
         path; the user is asked then.]\n",
        plain(data)
      );
    }
    notes
  }
}

impl Start {
  /// Without a path it is the project's folder. The error is for the model.
  pub fn find(call: &Call, path: Option<&str>, include_ignored: bool) -> Result<Self, String> {
    let place = call.workspace.find(path.unwrap_or("."))?;
    let top = call.workspace.around(&place.full).unwrap_or_else(|| place.full.clone());
    Ok(Self {
      data: call.workspace.data_below(&place.full).map(Path::to_owned),
      place,
      top,
      include_ignored,
    })
  }

  /// What is there. The error is for the model.
  pub fn metadata(&self) -> Result<Metadata, String> {
    let shown = &self.place.shown;
    if Path::new(shown).iter().any(is_git) {
      return Err(format!(
        "`{shown}` belongs to git, and this tool always leaves that out. Run a `git` command instead."
      ));
    }
    fs::metadata(&self.place.full).map_err(|error| match error.kind() {
      io::ErrorKind::NotFound => format!("There is no `{shown}`. Check the path; it begins at the workspace."),
      _ => format!("`{shown}` cannot be read: {error}."),
    })
  }

  /// A file that was found here.
  pub fn below(&self, full: PathBuf) -> Place {
    let own = &self.place.shown;
    let shown = if Path::new(own).is_absolute() {
      plain(&full)
    } else {
      let below = full.strip_prefix(&self.place.full).unwrap_or(&full);
      let own = (own != ".").then_some(Cow::Borrowed(own.as_str()));
      let parts: Vec<_> = own
        .into_iter()
        .chain(below.iter().map(OsStr::to_string_lossy))
        .collect();
      parts.join("/")
    };
    Place {
      full,
      shown,
      ..self.place.clone()
    }
  }

  /// Gives each entry to a visitor, on several threads and in no order; every thread makes a visitor of its own. The
  /// folder it starts in is not among them, but a file it starts with is. Files that are gone by the time they are looked
  /// at are left out silently, and what cannot be read or is not to be seen is given back. The error is for the model.
  pub fn walk<V: FnMut(DirEntry) + Send>(
    &self,
    depth: Option<usize>,
    stop: &CancellationToken,
    visitor: impl Fn() -> V,
  ) -> Result<Missed, String> {
    let unread = Mutex::new(Few::default());
    let mut walker = self.walker(depth);
    let (data, came_by) = (self.data.clone(), Arc::new(AtomicBool::new(false)));
    walker.filter_entry({
      let (data, came_by) = (data.clone(), came_by.clone());
      move |entry| {
        let is_data = data.as_deref() == Some(entry.path());
        if is_data {
          came_by.store(true, Ordering::Relaxed);
        }
        !is_data && !is_git(entry.file_name())
      }
    });
    walker.build_parallel().run(|| {
      let mut visit = visitor();
      let unread = &unread;
      Box::new(move |entry| {
        if stop.is_cancelled() {
          return WalkState::Quit;
        }
        match entry {
          Ok(entry) if entry.depth() == 0 && entry.file_type().is_some_and(|kind| kind.is_dir()) => {}
          Ok(entry) => visit(entry),
          // The others are about a line in a `.gitignore`, which then does not count, as in git.
          Err(error) => {
            if let (Some(path), Some(error)) = (path_of(&error), error.io_error())
              && error.kind() != io::ErrorKind::NotFound
            {
              let failed = failed(&self.below(path.into()), error);
              unread.lock().unwrap_or_else(PoisonError::into_inner).add(failed);
            }
          }
        }
        WalkState::Continue
      })
    });
    if stop.is_cancelled() {
      return Err("This was stopped before it was over.".into());
    }
    Ok(Missed {
      unread: unread.into_inner().unwrap_or_else(PoisonError::into_inner),
      data: data.filter(|_| came_by.load(Ordering::Relaxed)),
    })
  }

  fn walker(&self, depth: Option<usize>) -> WalkBuilder {
    let mut walk = WalkBuilder::new(&self.place.full);
    walk.standard_filters(false).follow_links(false).max_depth(depth);
    if self.include_ignored {
      return walk;
    }
    // Git for Windows does not look at the letter case either.
    walk.git_ignore(true).git_exclude(true).ignore_case_insensitive(true);
    let folders = || self.place.full.ancestors();
    let in_git = folders().any(|folder| folder.join(".git").exists());
    // In a repository every `.gitignore` counts up to its top. Without one there is no top, and `parents` would go on to
    // the drive: one in the person's own folder, where some keep their settings in git, would hide the whole project.
    walk.require_git(in_git).parents(in_git);
    if !in_git {
      let above: Vec<_> = folders().skip(1).take_while(|it| it.starts_with(&self.top)).collect();
      for folder in above.into_iter().rev() {
        // The lines in a file added like this count from the "current" folder. Mostly there is none, which is an error.
        walk.current_dir(folder);
        let _ = walk.add_ignore(folder.join(".gitignore"));
      }
    }
    walk
  }

  /// For an answer that found nothing.
  pub fn left_out(&self) -> &'static str {
    if self.include_ignored {
      ""
    } else {
      " What `.gitignore` names was left out; set `include_ignored` to see that too."
    }
  }
}

/// A file or folder that cannot be read, for a note.
pub fn failed(place: &Place, error: &io::Error) -> String {
  format!("`{}` ({error})", place.shown)
}

fn is_git(name: &OsStr) -> bool {
  name.eq_ignore_ascii_case(".git")
}

fn path_of(error: &ignore::Error) -> Option<&Path> {
  match error {
    ignore::Error::WithPath { path, .. } => Some(path),
    ignore::Error::WithDepth { err, .. } => path_of(err),
    _ => None,
  }
}

/// Which files a pattern such as `*.rs` means.
pub struct Files {
  named: GlobSet,
  /// The pattern began with `!`, so it means all others.
  others: bool,
}

impl Files {
  /// The error is for the model.
  pub fn matching(pattern: &str) -> Result<Self, String> {
    let pattern = pattern.replace('\\', "/");
    let (pattern, others) = match pattern.strip_prefix('!') {
      Some(rest) => (rest, true),
      None => (pattern.as_str(), false),
    };
    let pattern = pattern.strip_prefix("./").unwrap_or(pattern);
    if pattern.contains(':') || pattern.starts_with("//") || pattern.split('/').any(|part| part == "..") {
      return Err(
        "The pattern leaves the folder that is searched. Give the folder as `path`, and a pattern that counts from it, \
         such as `**/*.rs`."
          .into(),
      );
    }
    let name = pattern.trim_end_matches('/');
    if name.is_empty() {
      return Err("The pattern is empty. Leave it out, or give one such as `**/*.rs`.".into());
    }
    let glob = match name.strip_prefix('/') {
      Some(from_here) => from_here.into(),
      None if name.contains('/') => name.to_owned(),
      None => format!("**/{name}"),
    };
    let mut globs = vec![glob.clone()];
    // What is no pattern may be a folder, and then all in it is meant: `src/`, `!node_modules`.
    let last = name.rsplit('/').next().unwrap_or(name);
    if name.len() < pattern.len() || !last.contains(['*', '?', '[', '{']) {
      globs.push(format!("{glob}/**"));
    }
    let named = globs
      .iter()
      .try_fold(GlobSetBuilder::new(), |mut all, glob| {
        // `*` stays within a name, and names on Windows are the same in every letter case.
        let glob = GlobBuilder::new(glob)
          .literal_separator(true)
          .case_insensitive(true)
          .build()?;
        all.add(glob);
        Ok(all)
      })
      .and_then(|all| all.build())
      .map_err(|error: globset::Error| format!("The pattern is wrong: {}. Correct it and call again.", error.kind()))?;
    Ok(Self { named, others })
  }

  pub fn contain(&self, start: &Start, full: &Path) -> bool {
    let path = full.strip_prefix(&start.place.full).unwrap_or(full);
    self.named.is_match(path) != self.others
  }
}

#[cfg(test)]
mod tests {
  use std::sync::atomic::{AtomicUsize, Ordering};

  use super::*;
  use crate::tools::path::Workspace;

  fn start(folder: &Path) -> Start {
    let place = Workspace::open(folder, &[], None).unwrap().find(".").unwrap();
    Start {
      top: place.full.clone(),
      place,
      include_ignored: false,
      data: None,
    }
  }

  #[test]
  fn list_files_stops_on_the_way() {
    let folder = tempfile::tempdir().unwrap();
    for number in 0..50 {
      let folder = folder.path().join(number.to_string());
      fs::create_dir(&folder).unwrap();
      for number in 0..20 {
        fs::write(folder.join(number.to_string()), "").unwrap();
      }
    }
    let start = start(folder.path());
    let (stop, seen) = (CancellationToken::new(), AtomicUsize::new(0));
    let walk = |after: usize| {
      seen.store(0, Ordering::SeqCst);
      let walked = start.walk(None, &stop, || {
        |_| {
          if seen.fetch_add(1, Ordering::SeqCst) + 1 == after {
            stop.cancel();
          }
        }
      });
      (walked.is_ok(), seen.load(Ordering::SeqCst))
    };
    assert_eq!(walk(usize::MAX), (true, 50 * 21));
    // Each of the other threads, at most eleven, may be busy with one more.
    let (whole, seen) = walk(10);
    assert!(!whole && seen <= 21, "{seen}");
  }

  #[test]
  fn list_files_understands_patterns() {
    let folder = tempfile::tempdir().unwrap();
    let start = start(folder.path());
    let means = |pattern: &str, path: &str| {
      let files = Files::matching(pattern).unwrap();
      files.contain(&start, &start.place.full.join(path))
    };
    for (pattern, path) in [
      ("*.rs", "a.rs"),
      ("*.rs", r"src\deep\A.RS"),
      ("**/*.rs", "a.rs"),
      ("**", r"src\a.rs"),
      ("*", r"src\a.rs"),
      ("/*.rs", "a.rs"),
      ("./src/*.rs", r"src\a.rs"),
      (r"src\**\*.rs", r"src\deep\a.rs"),
      ("src/**/*.{ts,tsx}", r"src\a.tsx"),
      ("{src,tests}/*.rs", r"tests\a.rs"),
      ("Cargo.toml", r"crates\core\Cargo.toml"),
      (".env*", ".env.local"),
      ("src/", r"src\deep\a.rs"),
      ("deep", r"src\deep\a.rs"),
      ("!*.js", "a.rs"),
      ("!src/*.rs", "a.rs"),
    ] {
      assert!(means(pattern, path), "{pattern} {path}");
    }
    for (pattern, path) in [
      ("*.rs", "a.rs.bak"),
      ("/*.rs", r"src\a.rs"),
      ("src/*.rs", r"src\deep\a.rs"),
      ("src/*", r"src\deep\a.rs"),
      ("src/*.rs", r"crates\src\a.rs"),
      ("!*.js", r"src\a.js"),
      ("!node_modules", r"web\node_modules\a\b.js"),
      ("!node_modules/", r"node_modules\b.js"),
    ] {
      assert!(!means(pattern, path), "{pattern} {path}");
    }
    for wrong in [
      "",
      "/",
      "!",
      "../*.rs",
      "src/../../*",
      "C:/app/*.rs",
      r"C:\app\*.rs",
      "//server/share/*",
      "[a",
      "{a,b",
    ] {
      assert!(Files::matching(wrong).is_err(), "{wrong}");
    }
  }

  #[test]
  fn list_files_shows_a_path_outside_whole() {
    let folder = tempfile::tempdir().unwrap();
    let mut start = start(folder.path());
    let file = start.place.full.join(r"src\a.rs");
    assert_eq!(start.below(file.clone()).shown, "src/a.rs");
    start.place.shown = plain(&start.place.full);
    assert_eq!(start.below(file.clone()).shown, plain(&file));
  }
}
