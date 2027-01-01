use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use simpleharness_link::changes::Lines;
use simpleharness_link::worktree::{Contents, Names, Unfiltered};

use super::git::{Git, GitError};
use super::index::{Index, unquoted};
use super::repository::{Repository, blocking};
use super::table::Row;
use crate::tools::log::hash;
use crate::tools::path::Workspace;

const MOST_NAMED: usize = 1000;
const MOST_COUNTED: usize = 2000;
const LARGEST_COUNTED: u64 = 1024 * 1024;
/// Beside those of ASCII and numbers. Git finds no files by a filter whose name has others, so those are not counted.
const LETTERS_OF_A_FILTER: &str = "-_";

/// With the reason if nobody can say what is not committed. Then there is only that in it which git finds without the index.
pub async fn contents(git: &Git, repository: &Repository, row: &Row) -> Result<(Contents, Option<GitError>), GitError> {
  let branch = git.branch(repository).await?;
  let mut contents = Contents {
    commit: git.commit(repository, "HEAD").await?.unwrap_or_default(),
    unmerged: unmerged(git, repository, &row.branch, branch.as_deref()).await?,
    branch,
    seen: row.unseen(),
    ..Contents::default()
  };
  let index = match Index::read(git, repository, "").await {
    Err(why @ GitError::ImpossibleName { .. }) => return Ok((contents, Some(why))),
    index => index?,
  };
  let mut status = Status::read(git, repository, &index, None).await?;
  let since = format!("{}..HEAD", row.began);
  let commits = git.count(repository, &["rev-list", "--count", &since, "--"]).await;
  contents.commits = commits.unwrap_or(0);
  (contents.lines, contents.unfiltered) = tokio::try_join!(
    lines(git, repository, &index, &row.began, &status.new),
    unfiltered(git, repository),
  )?;
  status.uncommitted.extend(index.kept_quiet());
  contents.seen = seen(repository, &status).await?;
  contents.uncommitted = names(status.uncommitted);
  contents.ignored = names(status.ignored);
  Ok((contents, None))
}

pub fn names(all: BTreeSet<String>) -> Names {
  Names {
    count: all.len() as u64,
    first: all.into_iter().take(MOST_NAMED).collect(),
  }
}

/// Git names a folder that it does not look into, and not what is in it, where something can be added as well.
async fn seen(repository: &Repository, status: &Status) -> Result<String, GitError> {
  let mut all = Vec::new();
  for names in [&status.uncommitted, &status.ignored] {
    names
      .iter()
      .for_each(|name| all.extend([name.as_bytes(), b"\0"].concat()));
    all.push(0);
  }
  let folders = status.uncommitted.iter().chain(&status.ignored);
  let folders: Vec<_> = folders
    .filter_map(|name| name.strip_suffix('/'))
    .map(str::to_owned)
    .collect();
  let top = repository.top.clone();
  blocking(move || {
    let workspace = Workspace::open(&top, &[], None)?;
    for folder in folders {
      for name in names_below(&workspace, &folder)? {
        all.extend(name);
        all.push(0);
      }
      all.push(0);
    }
    Ok(hash(&all))
  })
  .await
}

/// A link is named and not followed.
fn names_below(workspace: &Workspace, folder: &str) -> Result<BTreeSet<Vec<u8>>, GitError> {
  let mut names = BTreeSet::new();
  let Some(top) = look_at(workspace, folder)
    .map_err(GitError::fault)?
    .filter(|(_, found)| found.is_dir())
    .map(|(top, _)| top)
  else {
    return Ok(names);
  };
  let mut open = vec![top.clone()];
  while let Some(folder) = open.pop() {
    let entries = match fs::read_dir(&folder) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
      entries => entries?,
    };
    for entry in entries {
      let entry = entry?;
      let path = entry.path();
      if entry.file_type()?.is_dir() {
        open.push(path);
      } else {
        let name = path.strip_prefix(&top).unwrap_or(&path);
        names.insert(name.as_os_str().as_encoded_bytes().to_vec());
      }
    }
  }
  Ok(names)
}

/// Whether more is in it than git has written there. What a checkout that was cut off has not written yet, or has only opened, is
/// nothing of somebody.
pub async fn was_used(git: &Git, repository: &Repository) -> Result<bool, GitError> {
  let index = Index::read(git, repository, "").await?;
  let status = Status::read(git, repository, &index, None).await?;
  if !status.new.is_empty() || !status.ignored.is_empty() || index.kept_quiet().next().is_some() {
    return Ok(true);
  }
  let top = repository.top.clone();
  blocking(move || {
    let workspace = Workspace::open(&top, &[], None)?;
    for name in &status.uncommitted {
      let found = look_at(&workspace, name).map_err(GitError::fault)?;
      if found.is_some_and(|(_, found)| !found.is_file() || found.len() > 0) {
        return Ok(true);
      }
    }
    Ok(false)
  })
  .await
}

/// No link above it is followed to a share. One in its place is not followed at all.
fn look_at(workspace: &Workspace, name: &str) -> Result<Option<(PathBuf, Metadata)>, String> {
  let (above, last) = name.rsplit_once('/').unwrap_or((".", name));
  let path = workspace.find(above)?.full.join(last);
  Ok(path.symlink_metadata().ok().map(|found| (path, found)))
}

#[derive(Debug, Default)]
pub struct Status {
  pub uncommitted: BTreeSet<String>,
  new: Vec<String>,
  ignored: BTreeSet<String>,
}

impl Status {
  /// What is ignored is only read with all the rest: for a folder nobody wants to know it, and that takes long.
  pub async fn read(git: &Git, repository: &Repository, index: &Index, only: Option<&str>) -> Result<Self, GitError> {
    let below = only.map(|only| format!(":(top,literal){only}"));
    let mut arguments = vec![
      "status",
      "--porcelain=v2",
      "--untracked-files=all",
      "--no-renames",
      "--ignore-submodules=all",
    ];
    arguments.extend([
      if only.is_some() {
        "--ignored=no"
      } else {
        "--ignored=matching"
      },
      "--",
    ]);
    arguments.extend(below.as_deref());
    arguments.extend(index.kept_from_git());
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

fn plain_name(name: &str) -> String {
  String::from_utf8_lossy(&unquoted(name)).into_owned()
}

async fn unmerged(git: &Git, repository: &Repository, own: &str, now: Option<&str>) -> Result<u64, GitError> {
  let branch = format!("refs/heads/{own}");
  let without = [Some(own), now].into_iter().flatten();
  let without: Vec<_> = without.map(|name| format!("--exclude={name}")).collect();
  let mut arguments = vec!["rev-list", "--count", "--ignore-missing", "HEAD", &branch, "--not"];
  arguments.extend(without.iter().map(String::as_str));
  arguments.extend(["--branches", "--remotes", "--"]);
  git.count(repository, &arguments).await
}

async fn lines(
  git: &Git,
  repository: &Repository,
  index: &Index,
  began: &str,
  new: &[String],
) -> Result<Option<Lines>, GitError> {
  let mut lines = Lines::default();
  let mut arguments = vec![
    "diff-index",
    "--numstat",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--ignore-submodules=all",
    began,
    "--",
  ];
  arguments.extend(index.kept_from_git());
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
    let (top, names) = (
      repository.top.clone(),
      names.into_iter().map(plain_name).collect::<Vec<_>>(),
    );
    let as_kept = blocking(move || {
      let workspace = Workspace::open(&top, &[], None)?;
      let length = |name: &str| Some(look_at(&workspace, name).ok()??.1.len());
      let files = names.iter().zip(sizes);
      Ok(
        files
          .filter(|(name, size)| size.is_some() && length(name) == *size)
          .count(),
      )
    });
    found.push(Unfiltered {
      filter: filter.clone(),
      files: as_kept.await? as u64,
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
      "# branch.head last-csv-row",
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
    let uncommitted: Vec<_> = status.uncommitted.iter().map(String::as_str).collect();
    assert_eq!(uncommitted, ["both.rs", "notes.md", "src/a file.rs", "with \"quotes\""]);
    assert_eq!(status.ignored.into_iter().collect::<Vec<_>>(), ["target/"]);
  }
}
