use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ignore::DirEntry;
use simpleharness_link::scripts::{Count, Want};
use tokio_util::sync::CancellationToken;

use super::uses::Pattern;
use crate::tools::list_files::walk::Start;
use crate::tools::path::Workspace;

/// Of files in the project, whether a pattern takes them in or not. Somebody waits for the question.
const MOST_LOOKED_AT: u64 = 100_000;
const LONGEST: Duration = Duration::from_secs(2);

struct Counted {
  patterns: Vec<(Pattern, AtomicU64)>,
  any: AtomicU64,
}

impl Counted {
  /// `None` for what is not about files.
  fn of(want: &Want) -> Option<Self> {
    let (Want::Read(files) | Want::Change(files)) = want else {
      return None;
    };
    let patterns = files
      .patterns
      .iter()
      .filter_map(|named| Pattern::new(&named.pattern).ok());
    Some(Self {
      patterns: patterns.map(|pattern| (pattern, AtomicU64::new(0))).collect(),
      any: AtomicU64::new(0),
    })
  }

  fn hear(&self, path: &str) {
    let mut fits_any = false;
    for (pattern, count) in &self.patterns {
      let fits = pattern.is_every() || pattern.takes_in(path);
      count.fetch_add(fits.into(), Ordering::Relaxed);
      fits_any |= fits;
    }
    self.any.fetch_add(fits_any.into(), Ordering::Relaxed);
  }

  fn put_into(self, want: &mut Want, or_more: bool) {
    let count = |files: AtomicU64| {
      let files = files.into_inner();
      Some(Count { files, or_more })
    };
    if let Want::Read(files) | Want::Change(files) = want {
      files.now = count(self.any);
      for (named, (_, counted)) in files.patterns.iter_mut().zip(self.patterns) {
        named.now = count(counted);
      }
    }
  }
}

/// How many files each pattern takes in now, also of those that `.gitignore` names. It blocks.
pub fn count(workspace: &Workspace, wants: &mut [Want]) {
  let counted: Vec<_> = wants.iter().map(Counted::of).collect();
  if counted.iter().all(Option::is_none) {
    return;
  }
  let or_more = !look_through(workspace, |path| {
    counted.iter().flatten().for_each(|counted| counted.hear(path))
  });
  for (want, counted) in wants.iter_mut().zip(counted) {
    if let Some(counted) = counted {
      counted.put_into(want, or_more);
    }
  }
}

/// `false` if there are more than were looked at.
fn look_through(workspace: &Workspace, hear: impl Fn(&str) + Sync) -> bool {
  let Ok(start) = Start::of(workspace, ".", Vec::new(), true) else {
    return false;
  };
  let (stop, looked_at, begun) = (CancellationToken::new(), AtomicU64::new(0), Instant::now());
  let walked = start.walk(None, &stop, || {
    |entry: DirEntry| {
      if looked_at.fetch_add(1, Ordering::Relaxed) >= MOST_LOOKED_AT || begun.elapsed() > LONGEST {
        stop.cancel();
      } else if entry.file_type().is_some_and(|kind| kind.is_file()) {
        hear(&start.below(entry.into_path()).shown);
      }
    }
  });
  walked.is_ok()
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::super::uses::{OfProject, Uses};
  use super::*;

  #[test]
  fn script_question_says_how_many_files_each_pattern_takes_in() {
    let folder = tempfile::tempdir().unwrap();
    for file in [
      "docs/a.md",
      "docs/deep/b.md",
      "a.toml",
      "b.toml",
      "target/c.toml",
      ".git/HEAD",
    ] {
      let path = folder.path().join(file);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, "").unwrap();
    }
    fs::write(folder.path().join(".gitignore"), "target\n").unwrap();
    let workspace = Workspace::open(folder.path(), &[], None).unwrap();
    let patterns = |all: &[&str]| all.iter().map(|text| Pattern::new(text).unwrap()).collect();
    let uses = Uses {
      project: Some(OfProject {
        read: patterns(&["docs/**", "*.toml", "docs/*"]),
        write: patterns(&["**"]),
        run: Vec::new(),
      }),
      ..Uses::default()
    };
    let mut wants = uses.wants();
    count(&workspace, &mut wants);
    let exactly = |files| Some(Count { files, or_more: false });
    let [Want::Change(every), Want::Read(some)] = &wants[..] else {
      panic!("{wants:?}")
    };
    assert_eq!((every.now, every.every), (exactly(6), true));
    let each: Vec<_> = some.patterns.iter().map(|pattern| pattern.now).collect();
    assert_eq!(each, [exactly(2), exactly(2), exactly(1)]);
    assert_eq!(some.now, exactly(4), "none is counted twice");
  }
}
