use std::collections::HashMap;
use std::path::Path;

use tokio::runtime::Handle;

use super::git::{Git, GitError};
use super::repository::Repository;
use crate::tools::text::BYTE_ORDER_MARK;

/// So the mode of a file begins, and that of a link is another one.
const FILE: &str = "100";

/// As git keeps them, and so they come into a worktree: no filter is run.
pub struct Committed {
  git: Git,
  repository: Repository,
  /// By their path in small letters, for on Windows `a.js` is `A.js` as well.
  files: HashMap<String, String>,
  /// The branch or the commit that the person has chosen for it. `None` if it is where the project is at.
  pub begins_at: Option<String>,
}

impl Committed {
  pub(super) async fn at(
    git: Git,
    repository: Repository,
    commit: &str,
    begins_at: Option<String>,
  ) -> Result<Self, GitError> {
    let mut files = HashMap::new();
    let add = |line: &str| {
      if let Some((about, name)) = line.split_once('\t') {
        files.insert(name.to_lowercase(), about.to_owned());
      }
    };
    git.each(&repository, &["ls-tree", "-r", commit], "", add).await?;
    Ok(Self {
      git,
      repository,
      files,
      begins_at,
    })
  }

  fn find(&self, file: &Path) -> Option<&str> {
    let below = file.strip_prefix(&self.repository.top).ok()?;
    let names: Vec<_> = below.iter().map(|name| name.to_string_lossy()).collect();
    self.files.get(&names.join("/").to_lowercase()).map(String::as_str)
  }

  /// One that is not in the repository stays where it is.
  pub fn has(&self, file: &Path) -> bool {
    !file.starts_with(&self.repository.top) || self.find(file).is_some()
  }

  /// `None` if it is not there. An error says nothing about the file: it can be a link. It blocks.
  pub fn read(&self, file: &Path) -> Option<Result<String, GitError>> {
    let about = self.find(file)?;
    let number = about.rsplit(' ').next().filter(|_| about.starts_with(FILE));
    let Some(number) = number else {
      return Some(Err(GitError::Nothing));
    };
    let arguments = ["cat-file", "blob", number];
    let lines = Handle::current().block_on(self.git.lines(&self.repository, &arguments));
    Some(lines.map(|lines| lines.join("\n").trim_start_matches(BYTE_ORDER_MARK).to_owned()))
  }
}
