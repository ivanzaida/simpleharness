use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::conversation::Chats;
use simpleharness_core::store::Store;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::worktrees::table::{Row, Stage};
use simpleharness_core::worktrees::{WorktreeError, Worktrees};
use simpleharness_link::chat::ChatId;
use simpleharness_link::server::Switches;
use simpleharness_link::worktree::{Contents, Stand, WorktreeId};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use super::program::{here, install};

pub fn git_says(folder: &Path, arguments: &[&str]) -> Result<String, String> {
  let ran = Command::new("git")
    // The person may sign each commit, or have programs of their own there.
    .env("GIT_CONFIG_GLOBAL", "/dev/null")
    .args(["-c", "user.name=somebody", "-c", "user.email=somebody@example.com"])
    .args(["-c", "protocol.file.allow=always"])
    .args(arguments)
    .current_dir(folder)
    .output()
    .unwrap();
  let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
  match ran.status.success() {
    true => Ok(said(&ran.stdout)),
    false => Err(said(&ran.stderr)),
  }
}

#[track_caller]
pub fn git(folder: &Path, arguments: &[&str]) -> String {
  git_says(folder, arguments).unwrap_or_else(|error| panic!("{arguments:?}: {error}"))
}

pub fn write(folder: &Path, files: &[(&str, &str)]) {
  for (name, text) in files {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
  }
}

pub fn commit(folder: &Path, files: &[(&str, &str)]) -> String {
  write(folder, files);
  git(folder, &["add", "--all", "."]);
  git(folder, &["commit", "--quiet", "--allow-empty", "--message", "a commit"]);
  git(folder, &["rev-parse", "HEAD"])
}

pub fn commits(message: &str) -> Value {
  let command = format!(
    "git add --all; git -c user.name=a -c user.email=a@b.c -c commit.gpgSign=false commit --quiet --message '{message}'"
  );
  json!({"command": command})
}

pub struct Desk {
  pub folder: TempDir,
  pub project: PathBuf,
  pub store: Arc<Store>,
  pub chats: Arc<Chats>,
  pub worktrees: Arc<Worktrees>,
}

impl Desk {
  pub async fn new() -> Self {
    Self::at("app").await
  }

  pub async fn at(project: &str) -> Self {
    Self::with_references(project, "files").await
  }

  pub async fn with_references(project: &str, kept_as: &str) -> Self {
    let desk = Self::empty(project).await;
    let kept_as = format!("--ref-format={kept_as}");
    git(&desk.project, &["init", "--quiet", "--initial-branch=main", &kept_as]);
    commit(
      &desk.project,
      &[
        ("a.txt", "one\n"),
        ("src/csv.rs", "fn rows() {}\n"),
        (".gitignore", ".env\n"),
      ],
    );
    desk
  }

  pub async fn empty(project: &str) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let top = PathBuf::from(simpleharness_core::tools::path::plain(
      &folder.path().canonicalize().unwrap(),
    ));
    let project = top.join(project);
    fs::create_dir_all(&project).unwrap();
    let (store, chats, worktrees) = Self::runner(folder.path(), "data", None).await;
    Self {
      folder,
      project,
      store,
      chats,
      worktrees,
    }
  }

  pub async fn runner(folder: &Path, data: &str, program: Option<PathBuf>) -> (Arc<Store>, Arc<Chats>, Arc<Worktrees>) {
    let data = folder.join(data);
    fs::create_dir_all(&data).unwrap();
    let store = Arc::new(Store::open(&data.join("a.db")).unwrap());
    let chats = Arc::new(Chats::open(store.clone()).await.unwrap());
    let worktrees = Arc::new(Worktrees::new(store.clone(), data, program));
    (store, chats, worktrees)
  }

  /// The database of the one before has to be closed first.
  pub async fn again(&mut self, program: Option<PathBuf>) {
    let (store, chats, worktrees) = Self::runner(self.folder.path(), "other", None).await;
    (self.chats, self.worktrees) = (chats, worktrees);
    self.store = store;
    let (store, chats, worktrees) = Self::runner(self.folder.path(), "data", program).await;
    (self.store, self.chats, self.worktrees) = (store, chats, worktrees);
  }

  pub fn named(&self) -> &str {
    self.project.to_str().unwrap()
  }

  pub async fn wanted(&self) -> Result<(WorktreeId, ChatId), WorktreeError> {
    self.wanted_from(self.named(), None).await
  }

  pub async fn wanted_from(&self, project: &str, from: Option<&str>) -> Result<(WorktreeId, ChatId), WorktreeError> {
    let row = self.worktrees.wanted(project, from).await?;
    let chat = self
      .chats
      .begin_in(project, Mode::Write, Some(row), Switches::new())
      .await
      .unwrap()
      .id();
    let listed = self.chats.listed(chat).await.unwrap();
    Ok((listed.worktree.unwrap().id, chat))
  }

  pub async fn make(&self, title: &str) -> Row {
    let (id, chat) = self.wanted().await.unwrap();
    self.makes(id, title, chat).await.unwrap()
  }

  pub async fn makes(&self, id: WorktreeId, title: &str, chat: ChatId) -> Result<Row, WorktreeError> {
    self.worktrees.make(id, title, chat, &CancellationToken::new()).await
  }

  pub async fn row(&self, id: WorktreeId) -> Row {
    self.worktrees.row(id).await.unwrap()
  }

  pub async fn stand(&self, id: WorktreeId) -> Stand {
    self.worktrees.stand(&self.row(id).await).await.unwrap()
  }

  #[track_caller]
  pub fn there(stand: Stand) -> Contents {
    match stand {
      Stand::There(contents) => contents,
      other => panic!("{other:?}"),
    }
  }

  pub async fn contents(&self, id: WorktreeId) -> Contents {
    Self::there(self.stand(id).await)
  }

  pub async fn remove(&self, id: WorktreeId) -> Result<Vec<String>, WorktreeError> {
    let seen = self.contents(id).await.seen;
    self.worktrees.remove(id, &seen).await
  }

  pub async fn restore(&self, id: WorktreeId) -> Result<Row, WorktreeError> {
    self.worktrees.restore(id, &CancellationToken::new()).await
  }

  pub fn branches(&self) -> Vec<String> {
    let all = git(
      &self.project,
      &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    );
    all.lines().map(str::to_owned).collect()
  }

  pub fn left(&self) -> Vec<String> {
    let names = |folder: PathBuf| {
      let all = fs::read_dir(folder).into_iter().flatten();
      all.map(|found| found.unwrap().file_name().into_string().unwrap())
    };
    let folders = names(self.project.join(".simpleharness/worktrees"));
    let mut left: Vec<_> = folders.chain(names(self.project.join(".git/worktrees"))).collect();
    left.sort();
    left
  }

  #[track_caller]
  pub fn is_as_before(&self) {
    assert_eq!(self.left(), Vec::<String>::new());
    assert_eq!(self.branches(), ["main"]);
  }
}

pub fn top(row: &Row) -> &Path {
  assert_eq!(row.stage, Stage::Made);
  row.top.as_ref()
}

/// Only the first call with this word is another one.
pub fn stand_in(folder: &Path, word: &str, then: &str, is_after: bool) -> PathBuf {
  let name = format!("git-{word}-{is_after}");
  let git = here("git.exe", "git");
  let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
    .map(|folder| folder.join(git))
    .find(|git| git.is_file())
    .unwrap();
  let once = folder.join(&name).with_extension("once").display().to_string();
  let _ = fs::remove_file(&once);
  let in_cmd = {
    let real = format!("\"{}\" %*", real.display());
    let before = if is_after { &*real } else { "rem" };
    format!(
      "@echo off\r\nsetlocal\r\nif exist \"{once}\" goto other\r\nset \"ALL=%*\"\r\necho \"%ALL:\"='%\" | findstr /C:\" {word}\" >nul || goto other\r\necho 1 > \"{once}\"\r\n{before}\r\n{then}\r\n:other\r\n{real}\r\n"
    )
  };
  let in_sh = {
    let real = format!("'{}' \"$@\"", real.display());
    let before = if is_after { &*real } else { ":" };
    format!(
      "[ -e '{once}' ] && exec {real}\ncase \" $*\" in *' {word}'*) ;; *) exec {real} ;; esac\n\
       echo 1 > '{once}'\n{before}\n{then}\nexec {real}\n"
    )
  };
  install(folder, &name, here(&in_cmd, &in_sh));
  folder.join(here(&format!("{name}.cmd"), &name))
}

pub fn waits_for_ever(folder: &Path) -> (PathBuf, String) {
  let reached = folder.join("reached");
  let _ = fs::remove_file(&reached);
  let shown = reached.display();
  let then = here(
    &format!("echo 1 > \"{shown}\"\r\nping -n 1000 127.0.0.1 >nul"),
    &format!("echo 1 > '{shown}'\nexec sleep 1000"),
  )
  .to_owned();
  (reached, then)
}

/// Says that it was reached and waits, and then git does what it was asked for.
pub fn waits_for_go(reached: &Path, go: &Path) -> String {
  let (reached, go) = (reached.display(), go.display());
  here(
    &format!(
      "echo 1 > \"{reached}\"\r\n:wait\r\nif exist \"{go}\" goto other\r\nping -n 1 127.0.0.1 >nul\r\ngoto wait"
    ),
    &format!("echo 1 > '{reached}'\nuntil [ -e '{go}' ]; do sleep 0.02; done"),
  )
  .to_owned()
}

/// As git does it when nothing helps.
pub fn fails(why: &str) -> String {
  here(
    &format!("echo fatal: {why} 1>&2\r\nexit /b 128"),
    &format!("echo \"fatal: {why}\" >&2\nexit 128"),
  )
  .to_owned()
}

pub async fn is_there(file: &Path) {
  let there = async {
    while !file.exists() {
      sleep(Duration::from_millis(10)).await;
    }
  };
  timeout(Duration::from_secs(60), there)
    .await
    .expect("git was not asked for it");
}

pub fn git_init(folder: &Path) {
  let git = Command::new("git")
    .args(["init", "--quiet", "--initial-branch=name-of-the-branch"])
    .current_dir(folder)
    .status();
  assert!(git.unwrap().success());
}
