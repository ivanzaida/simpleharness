use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use simpleharness_link::changes::Lines;
use simpleharness_link::worktree::{Contents, Names, Unfiltered};

use super::git::{Git, GitError};
use super::repository::{Repository, blocking};
use super::table::Row;
use crate::tools::log::hash;

const MOST_NAMED: usize = 1000;
/// Of the files that git does not know yet, of which it counts no lines.
const MOST_COUNTED: usize = 2000;
const LARGEST_COUNTED: u64 = 1024 * 1024;
/// Whoever made one of these can have it in the settings by any name, and git takes no other letters here.
const LETTERS_OF_A_FILTER: &str = "-_";

pub async fn contents(git: &Git, repository: &Repository, row: &Row) -> Result<Contents, GitError> {
  let mut status = Status::read(git, repository, &[]).await?;
  let (hidden, unfiltered) = tokio::try_join!(hidden(git, repository), unfiltered(git, repository))?;
  status.uncommitted.extend(hidden);
  let commits = async {
    let since = format!("{}..HEAD", row.began);
    Ok(
      git
        .count(repository, &["rev-list", "--count", &since])
        .await
        .unwrap_or(0),
    )
  };
  let (commits, unmerged, lines) = tokio::try_join!(
    commits,
    unmerged(git, repository, &row.branch, status.branch.as_deref()),
    lines(git, repository, &row.began, &status.new),
  )?;
  Ok(Contents {
    seen: seen(&status.uncommitted),
    commit: status.commit.unwrap_or_default(),
    branch: status.branch,
    commits,
    unmerged,
    lines,
    uncommitted: names(status.uncommitted),
    ignored: names(status.ignored),
    unfiltered,
  })
}

fn names(all: BTreeSet<String>) -> Names {
  Names {
    count: all.len() as u64,
    first: all.into_iter().take(MOST_NAMED).collect(),
  }
}

fn seen(uncommitted: &BTreeSet<String>) -> String {
  let mut all = String::new();
  for name in uncommitted {
    all.push_str(name);
    all.push('\0');
  }
  hash(all.as_bytes())
}

#[derive(Debug, Default)]
pub struct Status {
  /// `None` before the first one.
  pub commit: Option<String>,
  pub branch: Option<String>,
  pub uncommitted: BTreeSet<String>,
  new: Vec<String>,
  ignored: BTreeSet<String>,
}

impl Status {
  /// `only` are paths from the top on, and the word that comes before them.
  pub async fn read(git: &Git, repository: &Repository, only: &[&str]) -> Result<Self, GitError> {
    let mut arguments = vec![
      "status",
      "--porcelain=v2",
      "--branch",
      "--untracked-files=all",
      "--no-renames",
      "--ignore-submodules=all",
    ];
    // For a project nobody wants to know what is ignored, and that takes long.
    arguments.extend(only.is_empty().then_some("--ignored=matching"));
    arguments.extend(only);
    let mut status = Self::default();
    git.each(repository, &arguments, "", |line| status.add(line)).await?;
    Ok(status)
  }

  fn add(&mut self, line: &str) {
    let Some((kind, rest)) = line.split_once(' ') else {
      return;
    };
    let last = |fields: usize| rest.splitn(fields, ' ').nth(fields - 1).map(plain_name);
    match kind {
      "#" => match rest.split_once(' ') {
        Some(("branch.oid", commit)) if commit != "(initial)" => self.commit = Some(commit.into()),
        Some(("branch.head", branch)) if branch != "(detached)" => self.branch = Some(branch.into()),
        _ => {}
      },
      "1" => self.uncommitted.extend(last(8)),
      "2" => self.uncommitted.extend(last(9)),
      "u" => self.uncommitted.extend(last(10)),
      "?" => {
        let name = plain_name(rest);
        self.new.push(name.clone());
        self.uncommitted.insert(name);
      }
      "!" => _ = self.ignored.insert(plain_name(rest)),
      _ => {}
    }
  }
}

/// Git puts a name in quotes that has some in it, or a sign that cannot be seen. No file of Windows is called so.
fn plain_name(name: &str) -> String {
  let quoted = name.strip_prefix('"').and_then(|name| name.strip_suffix('"'));
  quoted.unwrap_or(name).into()
}

/// What `git status` keeps to itself: files that somebody has told git to look away from, and repositories in this one,
/// which may have commits that are nowhere else.
async fn hidden(git: &Git, repository: &Repository) -> Result<Vec<String>, GitError> {
  let mut looked_away = Vec::new();
  let mut inner = Vec::new();
  let mut add = |line: &str| {
    let Some((about, name)) = line.split_once('\t') else {
      return;
    };
    let (tag, mode) = about.split_once(' ').unwrap_or((about, ""));
    let name = plain_name(name);
    if mode.starts_with("160000") {
      inner.push(name);
    } else if tag == "S" || tag.starts_with(|letter: char| letter.is_ascii_lowercase()) {
      looked_away.push(name);
    }
  };
  git
    .each(repository, &["ls-files", "-v", "--stage"], "", &mut add)
    .await?;
  let top = repository.top.clone();
  blocking(move || {
    looked_away.retain(|name| top.join(name).symlink_metadata().is_ok());
    inner.retain(|name| top.join(name).join(".git").symlink_metadata().is_ok());
    let inner = inner.into_iter().map(|name| name + "/");
    Ok(looked_away.into_iter().chain(inner).collect())
  })
  .await
}

async fn unmerged(git: &Git, repository: &Repository, own: &str, now: Option<&str>) -> Result<u64, GitError> {
  let branch = format!("refs/heads/{own}");
  let without = [Some(own), now].into_iter().flatten();
  let without: Vec<_> = without.map(|name| format!("--exclude={name}")).collect();
  let mut arguments = vec!["rev-list", "--count", "--ignore-missing", "HEAD", &branch, "--not"];
  arguments.extend(without.iter().map(String::as_str));
  arguments.extend(["--branches", "--remotes"]);
  git.count(repository, &arguments).await
}

async fn lines(git: &Git, repository: &Repository, began: &str, new: &[String]) -> Result<Option<Lines>, GitError> {
  let mut lines = Lines::default();
  let arguments = [
    "diff-index",
    "--numstat",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--ignore-submodules=all",
    began,
    "--",
  ];
  let add = |line: &str| {
    let mut counts = line.splitn(3, '\t');
    // A file that is no text has a dash there.
    let mut next = || counts.next().and_then(|count| count.parse().ok()).unwrap_or(0);
    lines.added += next();
    lines.removed += next();
  };
  if git.each(repository, &arguments, "", add).await.is_err() || new.len() > MOST_COUNTED {
    return Ok(None);
  }
  let (top, new) = (repository.top.clone(), new.to_vec());
  let added = blocking(move || Ok(new.iter().map(|name| lines_of(&top.join(name))).sum::<u64>()));
  lines.added += added.await?;
  Ok(Some(lines))
}

fn lines_of(file: &Path) -> u64 {
  let is_small = file
    .symlink_metadata()
    .is_ok_and(|found| found.is_file() && found.len() <= LARGEST_COUNTED);
  let mut bytes = Vec::new();
  let read = is_small
    .then(|| File::open(file).and_then(|mut file| file.read_to_end(&mut bytes)))
    .is_some_and(|read| read.is_ok());
  if !read || bytes.contains(&0) {
    return 0;
  }
  let ends = bytes.iter().filter(|byte| **byte == b'\n').count();
  let is_open = !bytes.is_empty() && !bytes.ends_with(b"\n");
  (ends + usize::from(is_open)) as u64
}

/// Such a file is as long as git has it. Once a program has made the real one of it, it is not.
async fn unfiltered(git: &Git, repository: &Repository) -> Result<Vec<Unfiltered>, GitError> {
  let mut found = Vec::new();
  for filter in &repository.filters {
    let is_named = |letter: char| letter.is_ascii_alphanumeric() || LETTERS_OF_A_FILTER.contains(letter);
    if filter.is_empty() || !filter.chars().all(is_named) {
      continue;
    }
    let of_filter = format!(":(attr:filter={filter})");
    let files = git
      .lines(repository, &["ls-files", "--stage", "--", &of_filter])
      .await?;
    let files = files.iter().filter_map(|line| line.split_once('\t'));
    let (about, names): (Vec<_>, Vec<_>) = files.unzip();
    if names.is_empty() {
      continue;
    }
    let numbers: String = about
      .iter()
      .filter_map(|about| about.split(' ').nth(1))
      .map(|number| format!("{number}\n"))
      .collect();
    let mut sizes: Vec<Option<u64>> = Vec::new();
    let arguments = ["cat-file", "--batch-check=%(objectsize)"];
    git
      .each(repository, &arguments, &numbers, |line| sizes.push(line.parse().ok()))
      .await?;
    let top = &repository.top;
    let is_as_kept = |name: &str, size: Option<u64>| {
      let there = fs::metadata(top.join(plain_name(name)));
      size.is_some() && there.map(|there| there.len()).ok() == size
    };
    let files = names.iter().zip(sizes).filter(|(name, size)| is_as_kept(name, *size));
    found.push(Unfiltered {
      filter: filter.clone(),
      files: files.count() as u64,
    });
  }
  found.retain(|unfiltered| unfiltered.files > 0);
  Ok(found)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn worktree_status_is_read_line_by_line() {
    let mut status = Status::default();
    let number = "5626abf0f72e58d7a153368ba57db4c673c0e171";
    for line in [
      &format!("# branch.oid {number}"),
      "# branch.head last-csv-row",
      "# branch.upstream origin/main",
      &format!("1 .M N... 100644 100644 100644 {number} {number} src/a file.rs"),
      &format!("u UU N... 100644 100644 100644 100644 {number} {number} {number} both.rs"),
      "? notes.md",
      "? \"with \\\"quotes\\\"\"",
      "! target/",
      "",
      "something new",
    ] {
      status.add(line);
    }
    assert_eq!(status.commit.as_deref(), Some(number));
    assert_eq!(status.branch.as_deref(), Some("last-csv-row"));
    let uncommitted: Vec<_> = status.uncommitted.iter().map(String::as_str).collect();
    assert_eq!(
      uncommitted,
      ["both.rs", "notes.md", "src/a file.rs", "with \\\"quotes\\\""]
    );
    assert_eq!(status.ignored.into_iter().collect::<Vec<_>>(), ["target/"]);
  }
}
