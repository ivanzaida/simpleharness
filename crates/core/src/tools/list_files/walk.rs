//! Goes through a folder the way both `list_files` and `search` see it.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use globset::{ErrorKind, Glob, GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::{DirEntry, WalkBuilder, WalkState};
use tokio_util::sync::CancellationToken;

use super::answer::Few;
use super::ignored::Ignored;
use crate::tools::path::{MOST_LEVELS, Place, levels, plain, shortened};
use crate::tools::tool::Call;

/// Where to look: a folder, or a single file.
pub struct Start {
  pub place: Place,
  /// The folder of the workspace that the place is in: the project's or a trusted one. Without git, a `.gitignore` above it
  /// does not count.
  top: PathBuf,
  /// The trusted folders, as people write them.
  trusted: Vec<PathBuf>,
  include_ignored: bool,
  /// The folder with the runner's own data, if it is somewhere below. It is left out.
  data: Option<PathBuf>,
}

/// What a walk did not get to see.
pub struct Missed {
  unread: Few,
  /// The folder with the runner's own data, if the walk came by.
  data: Option<PathBuf>,
  /// Whether it came to a folder that is as deep as any path can lead.
  deeper: bool,
  /// Which files have more rules of git's than count. Empty if there are none.
  too_many_rules: String,
}

impl Missed {
  /// For the model, so that it does not take what is missing for something that is not there.
  pub fn notes(&self) -> String {
    let mut notes = self.unread.note("Could not be read");
    notes += &self.too_many_rules;
    if let Some(data) = &self.data {
      notes += &format!(
        "[Left out: `{}`, where simpleharness keeps its own data, such as chats and sign-ins. To look into it, give its \
         path; the user is asked then.]\n",
        plain(data)
      );
    }
    if self.deeper {
      notes += &format!(
        "[Not looked into: folders {MOST_LEVELS} levels below the drive. No tool goes further down, so what is in them is \
         missing here.]\n"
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
      trusted: call.workspace.trusted(),
      include_ignored,
    })
  }

  /// What is there. The error is for the model.
  pub fn metadata(&self) -> Result<Metadata, String> {
    let shown = shortened(&self.place.shown);
    if Path::new(&self.place.shown).iter().any(is_git) {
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
  /// at are left out silently, and what cannot be read or is not to be seen is given back. It goes as far down as asked, but
  /// never to a place that no path can lead to. The error is for the model.
  pub fn walk<V: FnMut(DirEntry) + Send>(
    &self,
    depth: Option<usize>,
    stop: &CancellationToken,
    visitor: impl Fn() -> V,
  ) -> Result<Missed, String> {
    let unread = Mutex::new(Few::default());
    let deepest = MOST_LEVELS.saturating_sub(levels(&self.place.full));
    let (depth, deeper) = (depth.unwrap_or(usize::MAX), AtomicBool::new(false));
    let mut walker = WalkBuilder::new(&self.place.full);
    // Without its own filters it reads no file, and must not: see `Ignored`.
    walker.standard_filters(false).follow_links(false);
    walker.max_depth(Some(depth.min(deepest)));
    let ignored = self.ignored()?.map(Arc::new);
    let (data, came_by) = (self.data.clone(), Arc::new(AtomicBool::new(false)));
    walker.filter_entry({
      let (data, came_by, ignored, stop) = (data.clone(), came_by.clone(), ignored.clone(), stop.clone());
      move |entry| {
        // All that is in a folder comes by here before the visitor gets the first of it.
        if stop.is_cancelled() {
          return false;
        }
        let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
        let is_ignored = |all: &Arc<Ignored>| all.has(entry.path(), is_folder, &stop);
        if is_git(entry.file_name()) || ignored.as_ref().is_some_and(is_ignored) {
          return false;
        }
        let is_data = data.as_deref() == Some(entry.path());
        if is_data {
          came_by.store(true, Ordering::Relaxed);
        }
        !is_data
      }
    });
    walker.build_parallel().run(|| {
      let mut visit = visitor();
      let (unread, deeper) = (&unread, &deeper);
      Box::new(move |entry| {
        if stop.is_cancelled() {
          return WalkState::Quit;
        }
        match entry {
          Ok(entry) => {
            let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
            if is_folder && entry.depth() == deepest && depth > deepest {
              deeper.store(true, Ordering::Relaxed);
            }
            if !is_folder || entry.depth() > 0 {
              visit(entry);
            }
          }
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
      deeper: deeper.into_inner(),
      too_many_rules: ignored.map(|ignored| ignored.note()).unwrap_or_default(),
    })
  }

  /// `None` if nothing is left out. The error is for the model.
  fn ignored(&self) -> Result<Option<Ignored>, String> {
    // A file that is named itself is looked into in any case.
    if self.include_ignored || !self.place.full.is_dir() {
      return Ok(None);
    }
    let ignored = Ignored::from(&self.place, &self.top, &self.trusted);
    ignored
      .map(Some)
      .map_err(|error| format!("`{}` cannot be read: {error}.", shortened(&self.place.shown)))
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
    check_length(pattern)?;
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
    let named = Self::globs(&glob, name.len() < pattern.len());
    let named = named.map_err(|error| format!("The pattern is wrong: {error}. Correct it and call again."))?;
    Ok(Self { named, others })
  }

  /// `is_folder` if what it names can only be a folder.
  fn globs(glob: &str, is_folder: bool) -> Result<GlobSet, ErrorKind> {
    let mut globs = vec![or_itself(glob, glob.len())?];
    // What is no pattern may be a folder, and then all in it is meant: `src/`, `!node_modules`, `[slug]` as it stands there.
    let last = glob.rfind('/').map_or(0, |at| at + 1);
    if is_folder {
      globs.push(format!("{}/**", globs[0]));
    } else if !glob[last..].contains(['*', '?']) {
      globs.push(format!("{}/**", or_itself(glob, last)?));
    }
    let mut named = GlobSetBuilder::new();
    for glob in globs {
      // `*` stays within a name, and names on Windows are the same in every letter case.
      let mut glob = GlobBuilder::new(&glob);
      glob
        .literal_separator(true)
        .case_insensitive(true)
        .backslash_escape(true);
      named.add(glob.build().map_err(|error| error.kind().clone())?);
    }
    named.build().map_err(|error| error.kind().clone())
  }

  pub fn contain(&self, start: &Start, full: &Path) -> bool {
    let path = full.strip_prefix(&start.place.full).unwrap_or(full);
    self.named.is_match(path) != self.others
  }
}

/// Of a pattern, in bytes. What is made of it takes thousands of times as much, before a stop can reach it and before the
/// limit for what is finished counts: 8,000 bytes take up to 35 MB here, and up to 130 MB as a regular expression. Without an
/// end it is all the memory there is.
const MOST_OF_A_PATTERN: usize = 8000;

/// Refuses a pattern that is longer than any that somebody needs. The error is for the model.
pub fn check_length(pattern: &str) -> Result<(), String> {
  if pattern.len() <= MOST_OF_A_PATTERN {
    return Ok(());
  }
  Err(format!(
    "The pattern has {} bytes, and at most {MOST_OF_A_PATTERN} are possible. Give a shorter one, or call several times \
     with a part of it.",
    pattern.len()
  ))
}

/// How deep braces can be in one another. Each repeats what is in it once more, see [`or_itself`].
const MOST_BRACES: usize = 5;

/// A pattern in which what is in brackets or braces also stands for itself, letter for letter, each for its own: with
/// Next.js and SvelteKit there are folders called `[slug]`. What begins at the byte `only` or behind it stands for nothing
/// else. No `\` is in the pattern that is given, and in the one that comes back it takes the meaning from what follows.
fn or_itself(pattern: &str, only: usize) -> Result<String, ErrorKind> {
  let itself = |text: &str| {
    let letters = text.chars().flat_map(|letter| {
      let has_meaning = "[]{},*?".contains(letter);
      has_meaning.then_some('\\').into_iter().chain([letter])
    });
    letters.collect::<String>()
  };
  let mut both = String::new();
  // Where each brace that is not closed yet begins, in the pattern and in what is made of it.
  let mut open = Vec::new();
  let mut at = 0;
  while let Some(letter) = pattern[at..].chars().next() {
    let mut end = at + letter.len_utf8();
    match letter {
      '[' => {
        end = at + brackets(&pattern[at..]).ok_or(ErrorKind::UnclosedClass)?;
        let text = &pattern[at..end];
        // `[user-id]` is wrong as a range of letters, and all the more a name.
        if at >= only || Glob::new(text).is_err() {
          both += &itself(text);
        } else {
          both += &format!("{{{text},{}}}", itself(text));
        }
      }
      '{' if open.len() == MOST_BRACES => return Err(ErrorKind::TooManyNestedAlternates),
      '{' => {
        open.push((at, both.len()));
        both += "{{";
      }
      '}' if let Some((from, begun)) = open.pop() => {
        let text = itself(&pattern[from..end]);
        if from >= only {
          both.truncate(begun);
          both += &text;
        } else {
          both += &format!("}},{text}}}");
        }
      }
      _ => both.push(letter),
    }
    at = end;
  }
  Ok(both)
}

/// How long the brackets are that the text begins with, such as `[a-z]`, `[!a]` or `[]a]`. `None` if nothing closes them.
fn brackets(text: &str) -> Option<usize> {
  let letters = text.strip_prefix('[')?;
  let letters = letters.strip_prefix(['!', '^']).unwrap_or(letters);
  let first = letters.chars().next()?;
  let close = letters[first.len_utf8()..].find(']')?;
  Some(text.len() - letters.len() + first.len_utf8() + close + 1)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::tools::path::Workspace;

  fn start(folder: &Path) -> Start {
    let place = Workspace::open(folder, &[], None).unwrap().find(".").unwrap();
    Start {
      top: place.full.clone(),
      place,
      trusted: Vec::new(),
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
    let stop = CancellationToken::new();
    let walk = |after: usize| {
      let seen = Mutex::new(0);
      let walked = start.walk(None, &stop, || {
        |_| {
          // Nobody counts on between the last one and the stop, however long that takes.
          let mut seen = seen.lock().unwrap();
          *seen += 1;
          if *seen == after {
            stop.cancel();
          }
        }
      });
      (walked.is_ok(), seen.into_inner().unwrap())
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
      // What is in brackets or braces also stands for itself.
      ("app/[slug]/page.tsx", r"app\[slug]\page.tsx"),
      ("app/[slug]/*", r"app\[slug]\page.tsx"),
      ("app/[slug]/*", r"app\s\page.tsx"),
      (r"app\[slug]\*", r"app\[SLUG]\page.tsx"),
      ("app/[slug]/", r"app\[slug]\deep\a.ts"),
      ("**/[slug]/**", r"app\[slug]\deep\a.ts"),
      ("app/[...all]/page.tsx", r"app\[...all]\page.tsx"),
      ("app/[[...all]]/*", r"app\[[...all]]\page.tsx"),
      ("app/[user-id]/*", r"app\[user-id]\page.tsx"),
      ("app/{a}/*", r"app\{a}\page.tsx"),
      ("app/{a}/*", r"app\a\page.tsx"),
      ("{{name}}/{b,c}", r"{{name}}\{b,c}"),
      ("{{name}}/{b,c}", r"{{name}}\c"),
      ("app/[slug]/[id]/*", r"app\[slug]\[id]\a.ts"),
      ("app/[slug]/[id]/*", r"app\[slug]\i\a.ts"),
      ("app/[slug]/[id]/*", r"app\s\[id]\a.ts"),
      ("app/[id].*", r"app\[id].tsx"),
      ("app/[id].{ts,tsx}", r"app\[id].tsx"),
      ("{[id],docs}/*", r"[id]\a.ts"),
      ("[slug]", r"app\[slug]\deep\a.ts"),
      ("app/{a,b}", r"app\{a,b}\deep\a.ts"),
      ("[[]slug[]]/*", r"[slug]\a.ts"),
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
      ("app/[slug]/*", r"app\slug\page.tsx"),
      ("app/[slug]/*", r"app\[slug]\deep\a.ts"),
      ("app/[user-id]/*", r"app\u\page.tsx"),
      ("!app/[slug]/*", r"app\[slug]\page.tsx"),
      ("![slug]", r"app\[slug]\deep\a.ts"),
      // As a pattern it means names of files.
      ("[ab]", r"a\a.ts"),
      ("{src,tests}", r"src\a.ts"),
    ] {
      assert!(!means(pattern, path), "{pattern} {path}");
    }
    let nested = |deep: usize, inside: &str| "{".repeat(deep) + inside + &"}".repeat(deep);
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
      "a}",
      "[slug]/[",
      &"[".repeat(MOST_OF_A_PATTERN),
      &"{".repeat(MOST_OF_A_PATTERN),
      &nested(6, "a"),
      // This one took 2 GB before it was refused.
      &nested(50, &"a".repeat(100_000)),
      &"a".repeat(MOST_OF_A_PATTERN + 1),
    ] {
      let refusal = Files::matching(wrong).err().unwrap();
      assert!(refusal.len() < 250, "{wrong:.20}: {refusal}");
    }
    // What is as long and as deep as it can be is none of these.
    assert!(means(&nested(5, "a,b"), "{{{{{a,b}}}}}") && means(&nested(5, "a,b"), "b"));
    let longest = nested(5, &"[a-z]".repeat((MOST_OF_A_PATTERN - 10) / 5));
    assert!(means(&longest, &longest));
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
