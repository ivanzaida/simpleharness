//! `list_files`.

use std::fs::{self, File};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use simpleharness_core::tools::list_files::ListFiles;

use crate::support::project::{Project, junction, refused, succeeds};

/// With an empty folder `src`.
fn project(files: &[&str]) -> Project {
  let project = Project::with_tools(vec![Arc::new(ListFiles)]);
  add(&project, files);
  project
}

fn add(project: &Project, files: &[&str]) {
  for path in files {
    let path = project.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
  }
}

async fn list(project: &Project, arguments: Value) -> String {
  succeeds(project.call("list_files", arguments).await)
}

/// The files found, sorted, for tests that are not about their order.
async fn found(project: &Project, arguments: Value) -> Vec<String> {
  let answer = list(project, arguments).await;
  let mut paths: Vec<_> = answer.lines().map(str::to_owned).collect();
  paths.sort();
  paths
}

#[tokio::test]
async fn list_files_lists_folders_first() {
  let project = project(&["b.txt", "A.txt", ".env", "Docs/a.md", ".git/config", "src/deep/c.rs"]);
  assert_eq!(list(&project, json!({})).await, "Docs/\nsrc/\n.env\nA.txt\nb.txt\n");
  assert_eq!(list(&project, json!({"path": "src"})).await, "deep/\n");
  assert_eq!(list(&project, json!({"path": r".\SRC\deep\"})).await, "c.rs\n");
  let full = project.path("Docs");
  assert_eq!(list(&project, json!({"path": full, "pattern": null})).await, "a.md\n");

  fs::create_dir(project.path("empty")).unwrap();
  let empty = list(&project, json!({"path": "empty"})).await;
  assert!(empty.starts_with("There is nothing in `empty`."), "{empty}");
}

#[tokio::test]
async fn list_files_finds_those_changed_last_first() {
  let project = project(&[
    "old.rs",
    "src/newest.rs",
    "src/deep/new.rs",
    "src/newer.txt",
    ".hidden/older.rs",
  ]);
  let now = SystemTime::now();
  for (minutes, path) in [
    (5, "old.rs"),
    (9, ".hidden/older.rs"),
    (3, "src/deep/new.rs"),
    (2, "src/newer.txt"),
    (1, "src/newest.rs"),
  ] {
    let file = File::options().write(true).open(project.path(path)).unwrap();
    file.set_modified(now - Duration::from_secs(minutes * 60)).unwrap();
  }
  assert_eq!(
    list(&project, json!({"pattern": "**/*.rs"})).await,
    "src/newest.rs\nsrc/deep/new.rs\nold.rs\n.hidden/older.rs\n"
  );
  // The path of a file is one that every tool takes, also when the pattern counts from another folder.
  assert_eq!(
    list(&project, json!({"path": "src", "pattern": "*"})).await,
    "src/newest.rs\nsrc/newer.txt\nsrc/deep/new.rs\n"
  );
  assert_eq!(
    list(&project, json!({"path": "src", "pattern": "deep/*.RS"})).await,
    "src/deep/new.rs\n"
  );
  let none = list(&project, json!({"path": "src", "pattern": "src/*.rs"})).await;
  assert!(
    none.starts_with("No file matches. The pattern counts from `src`."),
    "{none}"
  );
}

#[tokio::test]
async fn list_files_leaves_out_what_is_ignored() {
  let project = project(&[
    "a.rs",
    "a.log",
    "target/debug/a.rs",
    "src/a.log",
    "src/keep.log",
    "src/gen/a.rs",
    ".git/a.rs",
    "sub/.git/a.rs",
    "sub/a.rs",
  ]);
  // Without a repository this one is not of the project.
  fs::write(project.folder.path().join(".gitignore"), "*.rs\n").unwrap();
  fs::remove_dir_all(project.path(".git")).unwrap();
  fs::write(project.path(".gitignore"), "/TARGET/\n*.log\n[wrong\nsrc/gen/\n").unwrap();
  fs::write(project.path("src/.gitignore"), "!keep.log\n").unwrap();
  let all = [".gitignore", "a.rs", "src/.gitignore", "src/keep.log", "sub/a.rs"];
  assert_eq!(found(&project, json!({"pattern": "*"})).await, all);
  assert_eq!(list(&project, json!({})).await, "src/\nsub/\n.gitignore\na.rs\n");
  // What the folder above says holds in a folder of it as well.
  assert_eq!(
    found(&project, json!({"path": "src", "pattern": "*"})).await,
    ["src/.gitignore", "src/keep.log"]
  );
  let none = list(&project, json!({"pattern": "a.log"})).await;
  assert!(none.contains("set `include_ignored`"), "{none}");

  // Who names such a folder wants to see it.
  assert_eq!(list(&project, json!({"path": "target"})).await, "debug/\n");
  assert_eq!(
    found(&project, json!({"pattern": "*.{log,rs}", "include_ignored": true})).await,
    [
      "a.log",
      "a.rs",
      "src/a.log",
      "src/gen/a.rs",
      "src/keep.log",
      "sub/a.rs",
      "target/debug/a.rs"
    ]
  );

  // The same with git, where the rest of the repository has its say.
  fs::create_dir_all(project.path(".git/info")).unwrap();
  fs::write(project.path(".git/info/exclude"), "sub\n").unwrap();
  assert_eq!(found(&project, json!({"pattern": "*"})).await, all[..4]);
  assert_eq!(
    found(&project, json!({"path": "src", "pattern": "*"})).await,
    ["src/.gitignore", "src/keep.log"]
  );
  fs::remove_dir_all(project.path(".git")).unwrap();
  fs::create_dir(project.folder.path().join(".git")).unwrap();
  assert_eq!(
    found(&project, json!({"path": "src", "pattern": "*"})).await,
    ["src/.gitignore", "src/keep.log"]
  );
  let none = list(&project, json!({"path": "src", "pattern": "*.rs"})).await;
  assert!(none.starts_with("No file matches."), "{none}");
}

#[tokio::test]
async fn list_files_follows_no_links() {
  let project = project(&["src/a.rs"]);
  let outside = project.folder.path().join("outside");
  fs::create_dir(&outside).unwrap();
  fs::write(outside.join("secret.rs"), "").unwrap();
  junction(&project.path("out"), &outside);
  junction(&project.path(r"src\round"), &project.path(""));
  assert_eq!(list(&project, json!({})).await, "out/ (link)\nsrc/\n");
  assert_eq!(found(&project, json!({"pattern": "**/*.rs"})).await, ["src/a.rs"]);
}

#[tokio::test]
async fn list_files_says_what_did_not_fit() {
  let project = project(&[]);
  let name = |number: usize| format!("{number:04}-{}.txt", "x".repeat(40));
  for number in 0..1000 {
    fs::write(project.path(&name(number)), "").unwrap();
  }
  let last = File::options().write(true).open(project.path(&name(700))).unwrap();
  last.set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();

  let files = list(&project, json!({"pattern": "*.txt"})).await;
  assert!(files.starts_with(&format!("{}\n", name(700))), "{files}");
  assert!(
    files.contains("\n\n[Cut here: 1000 files match, and these were changed last."),
    "{files}"
  );
  assert!((15_000..21_000).contains(&files.len()), "{}", files.len());

  let names = list(&project, json!({})).await;
  assert!(names.starts_with(&format!("src/\n{}\n", name(0))), "{names}");
  assert!(names.contains("\n\n[Cut here: there are 1001 names in `.`."), "{names}");
  let narrower = list(&project, json!({"pattern": "/09*"})).await;
  assert_eq!(narrower.lines().count(), 100, "{narrower}");
}

#[tokio::test]
async fn list_files_goes_on_without_a_folder_it_cannot_read() {
  let project = project(&["a.rs", "locked/b.rs"]);
  let locked = project.path("locked");
  // Everybody, by a name that is the same in every language.
  let icacls = |change: &str, who: &str| {
    let changed = Command::new("icacls")
      .arg(&locked)
      .args([change, who])
      .output()
      .unwrap();
    assert!(changed.status.success(), "{changed:?}");
  };
  icacls("/deny", "*S-1-1-0:(RD)");
  let files = list(&project, json!({"pattern": "*.rs"})).await;
  icacls("/remove:d", "*S-1-1-0");
  assert!(files.starts_with("a.rs\n\n[Could not be read: `locked` ("), "{files}");
}

#[tokio::test]
async fn list_files_refuses_what_it_cannot_list() {
  let project = project(&["a.rs", ".git/hooks/a.sample"]);
  let call = |arguments: Value| project.call("list_files", arguments);
  refused(
    call(json!({"path": "a.rs"})).await,
    "`a.rs` is a file. Read it with `read_file`",
  );
  refused(
    call(json!({"path": "none"})).await,
    "There is no `none`. Check the path",
  );
  refused(call(json!({"path": ".git"})).await, "belongs to git");
  refused(
    call(json!({"path": ".GIT/hooks", "pattern": "*"})).await,
    "belongs to git",
  );
  refused(call(json!({"pattern": "../*"})).await, "Give the folder as `path`");
  refused(call(json!({"pattern": "[a"})).await, "The pattern is wrong: ");
  refused(call(json!({"pattern": ""})).await, "The pattern is empty");
  refused(call(json!({"depth": 2})).await, "unknown field `depth`");
}
