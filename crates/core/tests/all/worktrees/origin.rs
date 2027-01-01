use std::fs;
use std::path::Path;

use simpleharness_core::worktrees::git::GitError;
use simpleharness_link::project::Origin;

use crate::support::repository::{Desk, commit, git, write};

pub async fn origin(desk: &Desk, project: &Path) -> Result<Option<Origin>, GitError> {
  match desk.worktrees.written(project.to_str().unwrap()).await {
    Some(written) => desk.worktrees.origin(&written).await,
    None => Ok(None),
  }
}

async fn told(desk: &Desk, project: &Path) -> Option<(String, String)> {
  let origin = origin(desk, project).await.unwrap();
  origin.map(|origin| (origin.address, origin.path))
}

fn at(address: &str, path: &str) -> Option<(String, String)> {
  Some((address.into(), path.into()))
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_is_told_with_the_path_in_the_repository() {
  let desk = Desk::new().await;
  let app = &desk.project;
  assert_eq!(told(&desk, app).await, None, "it has none yet");
  git(app, &["remote", "add", "other", "https://github.com/lee/app"]);
  assert_eq!(told(&desk, app).await, None);
  git(
    app,
    &["remote", "add", "origin", "https://kim:secret@GitHub.com/kim/app.git"],
  );
  assert_eq!(told(&desk, app).await, at("github.com/kim/app", ""));
  write(app, &[("crates/web/a.txt", "")]);
  assert_eq!(
    told(&desk, &app.join("crates/web")).await,
    at("github.com/kim/app", "crates/web")
  );
  git(
    app,
    &["remote", "set-url", "--add", "origin", "https://github.com/kim/mirror"],
  );
  assert_eq!(told(&desk, app).await, at("github.com/kim/app", ""));
  git(app, &["remote", "remove", "origin"]);
  git(app, &["remote", "add", "origin", desk.folder.path().to_str().unwrap()]);
  assert_eq!(told(&desk, app).await, None, "it is a folder of this computer");
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_of_a_folder_without_a_repository_is_none() {
  let desk = Desk::empty("app").await;
  assert_eq!(told(&desk, &desk.project).await, None);
  assert_eq!(told(&desk, &desk.project.join("gone")).await, None);
  write(&desk.project, &[(".git", "gitdir: ../nowhere\n")]);
  assert_eq!(told(&desk, &desk.project).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_of_a_worktree_and_of_a_submodule_is_that_of_their_repository() {
  let desk = Desk::new().await;
  let folder = desk.folder.path();
  let part = folder.join("part");
  fs::create_dir(&part).unwrap();
  git(&part, &["init", "--quiet"]);
  commit(&part, &[("b.txt", "one\n")]);
  git(&desk.project, &["remote", "add", "origin", "git@github.com:kim/app"]);
  let part = part.to_str().unwrap();
  git(&desk.project, &["submodule", "--quiet", "add", part, "inside/part"]);
  let part = desk.project.join("inside/part");
  assert_eq!(told(&desk, &part).await, None, "it is a folder of this computer");
  git(&part, &["remote", "set-url", "origin", "git@github.com:kim/part"]);
  assert_eq!(told(&desk, &part).await, at("github.com/kim/part", ""));
  assert_eq!(
    told(&desk, &desk.project.join("inside")).await,
    at("github.com/kim/app", "inside")
  );

  let beside = folder.join("beside");
  git(&desk.project, &["worktree", "add", "--quiet", beside.to_str().unwrap()]);
  assert_eq!(told(&desk, &beside).await, at("github.com/kim/app", ""));
  assert_eq!(told(&desk, &beside.join("src")).await, at("github.com/kim/app", "src"));
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_is_in_no_error() {
  let desk = Desk::new().await;
  let config = desk.project.join(".git/config");
  for broken in [
    "[remote \"origin\"]\n\turl = https://kim:secret@github.com/kim/app\n[broken",
    "[remote \"origin\"]\n\turl = \"https://kim:secret@github.com/kim/app\n",
    "[remote \"origin\"]\n\thttps://kim:secret@github.com/kim/app\n",
  ] {
    fs::write(&config, broken).unwrap();
    let error = origin(&desk, &desk.project).await.unwrap_err();
    assert!(!format!("{error} {error:?}").contains("secret"), "{error:?}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_is_not_told_without_git() {
  let mut desk = Desk::new().await;
  git(
    &desk.project,
    &["remote", "add", "origin", "https://github.com/kim/app"],
  );
  desk.again(Some(desk.folder.path().join("no-git"))).await;
  assert!(origin(&desk, &desk.project).await.is_err());
}
