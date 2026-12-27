use std::fs;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::tools::log::{Change, hash};
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{EditFile, ReadFile, ToolAnswer};

use crate::support::program::here;
use crate::support::project::{Project, refused, succeeds};

fn project(files: &[(&str, &str)]) -> Project {
  let project = Project::with_tools(vec![Arc::new(ReadFile), Arc::new(EditFile), Arc::new(WriteFile)]);
  for (path, contents) in files {
    fs::write(project.path(path), contents).unwrap();
  }
  project
}

async fn write(project: &Project, path: &str, content: &str) -> ToolAnswer {
  project
    .call("write_file", json!({"path": path, "content": content}))
    .await
}

#[tokio::test]
async fn write_file_makes_a_file_and_the_folders_on_the_way() {
  let project = project(&[]);
  let answer = succeeds(write(&project, "src/new/deep/a.txt", "one\r\ntwo\n").await);
  assert_eq!(answer, "Made `src/new/deep/a.txt`. It has 2 lines.");
  assert_eq!(project.on_disk("src/new/deep/a.txt"), "one\r\ntwo\n");
  let expected = Change {
    path: "src/new/deep/a.txt".into(),
    before: None,
    after: Some(hash(b"one\r\ntwo\n")),
  };
  assert_eq!(project.changes(), [expected]);

  succeeds(project.edit("src/new/deep/a.txt", "one", "1").await);
  succeeds(write(&project, "src/new/deep/a.txt", "").await);
  assert_eq!(project.on_disk("src/new/deep/a.txt"), "");
  succeeds(write(&project, "src/new/deep/b.txt", "b").await);
  assert_eq!(fs::read_dir(project.path("src/new/deep")).unwrap().count(), 2);
  assert_eq!(project.names(), ["src"]);
}

#[tokio::test]
async fn write_file_replaces_only_what_was_read_and_is_unchanged() {
  let project = project(&[("a.txt", "one\n")]);
  refused(write(&project, "a.txt", "1\n").await, "You have not read `a.txt`");
  succeeds(project.read("a.txt").await);
  fs::write(project.path("a.txt"), "by a person\n").unwrap();
  refused(
    write(&project, "a.txt", "1\n").await,
    "`a.txt` has changed since you read it. Read it again",
  );
  assert_eq!(project.on_disk("a.txt"), "by a person\n");
  assert_eq!(project.changes(), []);

  succeeds(project.read("a.txt").await);
  let answer = succeeds(write(&project, "a.txt", "1\n").await);
  assert_eq!(answer, "Replaced `a.txt`. It has 1 line.");
  assert_eq!(project.on_disk("a.txt"), "1\n");

  fs::remove_file(project.path("a.txt")).unwrap();
  succeeds(write(&project, "a.txt", "2\n").await);
  assert_eq!(project.on_disk("a.txt"), "2\n");
}

#[tokio::test]
async fn write_file_keeps_line_ends_and_byte_order_mark() {
  let project = project(&[
    ("crlf.txt", "\u{feff}one\r\ntwo\r\n"),
    ("lf.txt", "one\ntwo\n"),
    ("one_line.txt", "one"),
  ]);
  for path in ["crlf.txt", "lf.txt", "one_line.txt"] {
    succeeds(project.read(path).await);
  }
  succeeds(write(&project, "crlf.txt", "1\n2\n3").await);
  assert_eq!(project.on_disk("crlf.txt"), "\u{feff}1\r\n2\r\n3");
  succeeds(write(&project, "crlf.txt", "\u{feff}1\r\n2\n").await);
  assert_eq!(project.on_disk("crlf.txt"), "\u{feff}1\r\n2\r\n");
  succeeds(write(&project, "lf.txt", "1\r\n2\r\n").await);
  assert_eq!(project.on_disk("lf.txt"), "1\n2\n");
  succeeds(write(&project, "one_line.txt", "1\r\n2\r\n").await);
  assert_eq!(project.on_disk("one_line.txt"), "1\r\n2\r\n");
}

#[tokio::test]
async fn write_file_with_the_same_content_changes_nothing() {
  let project = project(&[("a.txt", "\u{feff}one\r\ntwo\nthree\r\n")]);
  let written = || fs::metadata(project.path("a.txt")).unwrap().modified().unwrap();
  let before = written();
  succeeds(project.read("a.txt").await);
  let answer = succeeds(write(&project, "a.txt", "one\ntwo\nthree\n").await);
  assert_eq!(answer, "`a.txt` already has exactly this text. Nothing was changed.");
  assert_eq!(project.on_disk("a.txt"), "\u{feff}one\r\ntwo\nthree\r\n");
  assert_eq!(written(), before);
  assert_eq!(project.changes(), []);
  assert_eq!(project.log().len(), 2);
}

#[tokio::test]
async fn write_file_with_the_same_content_logs_ordinary_text() {
  let text = "The `.env` holds keys.\n";
  let project = project(&[("a.txt", text)]);
  succeeds(project.read("a.txt").await);
  let answer = succeeds(write(&project, "a.txt", text).await);
  assert_eq!(answer, "`a.txt` already has exactly this text. Nothing was changed.");
  let log = project.log();
  assert_eq!(log.len(), 2);
  assert_eq!(log[1].arguments, json!({"path": "a.txt", "content": text}));
  assert_eq!(log[1].answer, answer);
}

/// Our paths begin with `\\?\`, and with that Windows would make all of them.
#[cfg(windows)]
pub const NOT_FOR_WINDOWS: [(&str, &str); 10] = [
  ("b.txt.", "the name `b.txt.` ends with a dot or a space"),
  ("src/...", "the name `...` ends with a dot or a space"),
  ("new./b.txt", "the name `new.` ends with a dot or a space"),
  ("src/new /deep/b.txt", "the name `new ` ends with a dot or a space"),
  ("nul", "a device of Windows"),
  ("con", "a device of Windows"),
  ("src/aux", "a device of Windows"),
  ("com1", "a device of Windows"),
  ("prn/b.txt", "a device of Windows"),
  ("a.txt:stream", "a stream inside a file"),
];

#[cfg(windows)]
#[tokio::test]
async fn write_file_makes_no_name_that_windows_does_not_know() {
  let project = project(&[("a.txt", "one\n")]);
  for (name, because) in NOT_FOR_WINDOWS {
    refused(write(&project, name, "x").await, because);
  }
  refused(write(&project, "b.txt ", "x").await, "ends with a dot or a space");
  assert_eq!(project.names(), ["a.txt", "src"]);
  assert!(fs::read(project.path("a.txt:stream")).is_err());

  let odd = project.path(".").canonicalize().unwrap().join("odd.");
  fs::create_dir(&odd).unwrap();
  fs::write(odd.join("a.txt."), "one").unwrap();
  succeeds(project.read("odd./a.txt.").await);
  succeeds(write(&project, "odd./a.txt.", "1").await);
  assert_eq!(fs::read_to_string(odd.join("a.txt.")).unwrap(), "1");
  succeeds(write(&project, "odd./b.txt", "2").await);
  assert_eq!(fs::read_to_string(odd.join("b.txt")).unwrap(), "2");
  // Otherwise the folder of the test could not be removed.
  fs::remove_dir_all(odd).unwrap();
}

#[tokio::test]
async fn write_file_makes_no_folders_without_an_end() {
  let project = project(&[]);
  let path = format!("new/{}b.txt", "d/".repeat(10_000));
  refused(write(&project, &path, "b").await, "leads too deep");
  assert_eq!(project.names(), ["src"]);
  succeeds(write(&project, "new/d/b.txt", "b").await);
  assert_eq!(project.on_disk("new/d/b.txt"), "b");
}

#[tokio::test]
async fn write_file_refuses_what_is_no_text_file() {
  let project = project(&[("a.txt", "one"), ("b.bin", "\0")]);
  refused(write(&project, "src", "x").await, "`src` is a folder");
  refused(write(&project, ".", "x").await, "is a folder");
  refused(
    write(&project, "a.txt/b.txt", "x").await,
    "`a.txt/b.txt` cannot be made",
  );
  let long = format!("new/{}.txt", "c".repeat(300));
  let no_name = here("new/what?.txt", &long);
  refused(write(&project, no_name, "x").await, "cannot be made");
  refused(write(&project, "b.bin", "x").await, "is a binary file");
  refused(write(&project, "c.txt", "x\0").await, "null character");
  let large = "x".repeat(128 * 1024 * 1024 + 1);
  refused(write(&project, "c.txt", &large).await, "beyond 128 MB");
  let refusal = project.call("write_file", json!({"path": "a.txt", "text": "x"})).await;
  refused(refusal, "unknown field `text`");
  assert_eq!(project.names(), ["a.txt", "b.bin", "src"]);
}
