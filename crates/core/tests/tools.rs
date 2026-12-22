//! `read_file` and `edit_file` through their one door: what the model reads, what is on the disk, what the log says.
#![allow(clippy::unwrap_used)]

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt, symlink_dir, symlink_file};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::join_all;
use serde_json::{Value, json};
use simpleharness_core::tools::log::{Change, Record, ToolLog, hash};
use simpleharness_core::tools::{FileTools, ToolAnswer, ToolCall, Toolbox};
use tempfile::TempDir;

/// A workspace `app` and a log beside it.
struct Project {
  tools: FileTools,
  folder: TempDir,
}

impl Project {
  fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("app/src")).unwrap();
    let log = ToolLog::open(&folder.path().join("log.jsonl")).unwrap();
    let tools = FileTools::new(&folder.path().join("app"), log).unwrap();
    Self { tools, folder }
  }

  fn with(files: &[(&str, &str)]) -> Self {
    let project = Self::new();
    for (path, contents) in files {
      fs::write(project.path(path), contents).unwrap();
    }
    project
  }

  fn path(&self, path: &str) -> PathBuf {
    self.folder.path().join("app").join(path)
  }

  fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.path(path)).unwrap()
  }

  /// What is in the workspace, so that a file of ours that was left there shows.
  fn names(&self) -> Vec<String> {
    let names = fs::read_dir(self.path(".")).unwrap();
    let mut names: Vec<_> = names
      .map(|entry| entry.unwrap().file_name().into_string().unwrap())
      .collect();
    names.sort();
    names
  }

  fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  fn changes(&self) -> Vec<Change> {
    self.log().into_iter().filter_map(|record| record.change).collect()
  }

  async fn call(&self, tool: &str, arguments: Value) -> ToolAnswer {
    self.tools.call("tester", call(tool, arguments)).await
  }

  async fn read(&self, path: &str) -> ToolAnswer {
    self.call("read_file", json!({"path": path})).await
  }

  async fn edit(&self, path: &str, old: &str, new: &str) -> ToolAnswer {
    self.call("edit_file", edit(path, old, new)).await
  }

  /// Reads the file and edits it, which has to work.
  async fn change(&self, path: &str, old: &str, new: &str) {
    succeeds(self.read(path).await);
    succeeds(self.edit(path, old, new).await);
  }
}

fn call(tool: &str, arguments: Value) -> ToolCall {
  ToolCall {
    id: "1".into(),
    tool: tool.into(),
    arguments,
  }
}

fn edit(path: &str, old: &str, new: &str) -> Value {
  json!({"path": path, "old_string": old, "new_string": new})
}

#[track_caller]
fn succeeds(answer: ToolAnswer) -> String {
  assert!(!answer.failed, "{}", answer.text);
  answer.text
}

#[track_caller]
fn refused(answer: ToolAnswer, because: &str) {
  assert!(answer.failed, "{}", answer.text);
  assert!(answer.text.contains(because), "{}", answer.text);
}

fn junction(link: &Path, target: &Path) {
  let made = Command::new("cmd")
    .args(["/c", "mklink", "/J"])
    .args([link, target])
    .output()
    .unwrap();
  assert!(made.status.success(), "{made:?}");
}

// --- Reading ---

#[tokio::test]
async fn read_numbers_the_lines() {
  let project = Project::with(&[("a.txt", "\u{feff}one\r\n\r\nthree\nfour"), ("empty.txt", "")]);
  assert_eq!(
    succeeds(project.read("a.txt").await),
    "1\tone\n2\t\n3\tthree\n4\tfour\n"
  );
  assert_eq!(succeeds(project.read("empty.txt").await), "`empty.txt` is empty.");

  let part = project
    .call("read_file", json!({"path": "a.txt", "offset": 2, "limit": 2}))
    .await;
  assert_eq!(
    succeeds(part),
    "2\t\n3\tthree\n\n[This is line 2 to 3 of 4. To read on, call `read_file` with offset 4.]\n"
  );
  let rest = project
    .call("read_file", json!({"path": "a.txt", "offset": 4, "limit": null}))
    .await;
  assert_eq!(succeeds(rest), "4\tfour\n");
  let beyond = project.call("read_file", json!({"path": "a.txt", "offset": 5})).await;
  refused(beyond, "ends with line 4");
}

#[tokio::test]
async fn read_stops_after_2000_lines() {
  let lines = |count: usize| (1..=count).map(|n| format!("line {n}\n")).collect::<String>();
  let project = Project::with(&[("whole.txt", &lines(2000)), ("long.txt", &lines(2001))]);
  assert!(succeeds(project.read("whole.txt").await).ends_with("2000\tline 2000\n"));

  let long = succeeds(project.read("long.txt").await);
  assert!(long.ends_with(
    "2000\tline 2000\n\n[This is line 1 to 2000 of 2001. To read on, call `read_file` with offset 2001.]\n"
  ));
  let all = project
    .call("read_file", json!({"path": "long.txt", "limit": 5000}))
    .await;
  assert_eq!(succeeds(all), long);
  let rest = project
    .call("read_file", json!({"path": "long.txt", "offset": 2001}))
    .await;
  assert_eq!(succeeds(rest), "2001\tline 2001\n");
}

#[tokio::test]
async fn read_stops_after_256_kb() {
  let line = format!("{}\n", "x".repeat(1023));
  let project = Project::with(&[
    ("whole.txt", &line.repeat(256)),
    ("long.txt", &line.repeat(257)),
    ("one-line.txt", &format!("{}\nlast\n", "ä".repeat(200_000))),
  ]);
  assert!(!succeeds(project.read("whole.txt").await).contains("To read on"));
  let long = succeeds(project.read("long.txt").await);
  assert!(long.ends_with("[This is line 1 to 256 of 257. To read on, call `read_file` with offset 257.]\n"));

  let line = succeeds(project.read("one-line.txt").await);
  let (shown, notes) = line.split_once("\n\n").unwrap();
  assert_eq!(shown, format!("1\t{}", "ä".repeat(128 * 1024)));
  assert!(
    notes.starts_with("[Line 1 has 400001 bytes, and these are the first 262144."),
    "{notes}"
  );
  assert!(notes.contains("offset 2.]"), "{notes}");
}

#[tokio::test]
async fn read_refuses_what_is_no_text_file() {
  let project = Project::new();
  fs::write(project.path("logo.png"), b"\x89PNG\0\0").unwrap();
  fs::write(project.path("latin.txt"), b"caf\xe9").unwrap();
  File::create(project.path("huge.txt"))
    .unwrap()
    .set_len(128 * 1024 * 1024 + 1)
    .unwrap();
  refused(project.read("logo.png").await, "`logo.png` is a binary file");
  refused(project.read("latin.txt").await, "another encoding than UTF-8");
  refused(project.read("huge.txt").await, "stop at 128 MB");
  refused(project.read("src").await, "`src` is a folder. Give the path of a file");
  refused(project.read(".").await, "`.` is a folder");
  refused(
    project.read("src/none.rs").await,
    "There is no file `src/none.rs`. Check the path",
  );
  refused(project.read("none/none.rs").await, "There is no file `none/none.rs`");
}

#[tokio::test]
async fn read_and_edit_say_what_is_wrong_with_the_arguments() {
  let project = Project::with(&[("a.txt", "one\n")]);
  refused(project.call("read_file", json!({})).await, "missing field `path`");
  // Otherwise it would get the first line and take it for the one it asked for.
  let other_name = json!({"path": "a.txt", "start_line": 39, "limit": 1});
  refused(
    project.call("read_file", other_name).await,
    "unknown field `start_line`",
  );
  let long = "a.txt ".repeat(1000);
  let no_object = [
    Value::Null,
    json!("{\"path\": \"a.txt\""),
    json!(long),
    json!(["a.txt", "one", "1", null]),
    json!(["a.txt", null, null]),
    json!(1),
  ];
  for arguments in no_object {
    succeeds(project.read("a.txt").await);
    for tool in ["read_file", "edit_file"] {
      let answer = project.call(tool, arguments.clone()).await;
      assert!(
        !answer.text.contains("Arguments") && !answer.text.contains("a.txt"),
        "{}",
        answer.text
      );
      refused(answer, "The arguments have to be a JSON object");
    }
  }
  assert_eq!(project.on_disk("a.txt"), "one\n");
  // A field of the wrong type does not come back whole.
  let mut wrong = edit("a.txt", "one", "1");
  wrong["replace_all"] = long.into();
  let answer = project.call("edit_file", wrong).await;
  assert!(answer.text.len() < 400, "{}", answer.text);
  refused(answer, "expected a boolean. Correct them");
  refused(
    project.call("read_file", json!({"path": "a.txt", "offset": 0})).await,
    "nonzero",
  );
  refused(
    project
      .call("read_file", json!({"path": "a.txt", "limit": "ten"}))
      .await,
    "\"ten\"",
  );
  refused(
    project
      .call("edit_file", json!({"path": "a.txt", "old_string": "one"}))
      .await,
    "`new_string`",
  );
  refused(
    project.call("write_file", json!({})).await,
    "There is no tool `write_file`. The tools are `read_file` and",
  );

  let offered = project.tools.definitions();
  assert_eq!(
    offered.iter().map(|tool| &tool.name).collect::<Vec<_>>(),
    ["read_file", "edit_file"]
  );
  assert_eq!(
    offered[1].parameters["required"],
    json!(["path", "old_string", "new_string"])
  );
}

// --- Editing ---

#[tokio::test]
async fn edit_replaces_the_text_and_logs_the_change() {
  let project = Project::with(&[("src/a.rs", "one\ntwo\nthree\n")]);
  succeeds(project.read("src/a.rs").await);
  let answer = succeeds(project.edit("src/a.rs", "two\n", "2\n").await);
  assert_eq!(answer, "Replaced the text in `src/a.rs`, on line 2.");
  assert_eq!(project.on_disk("src/a.rs"), "one\n2\nthree\n");
  // It knows the file as it left it.
  succeeds(project.edit("src/a.rs", "one\n", "").await);
  assert_eq!(project.on_disk("src/a.rs"), "2\nthree\n");

  let change = |before: &str, after: &str| Change {
    path: "src/a.rs".into(),
    before: Some(hash(before.as_bytes())),
    after: Some(hash(after.as_bytes())),
  };
  let expected = [
    change("one\ntwo\nthree\n", "one\n2\nthree\n"),
    change("one\n2\nthree\n", "2\nthree\n"),
  ];
  assert_eq!(project.changes(), expected);
}

#[tokio::test]
async fn edit_needs_the_text_to_be_there_once() {
  let contents = "}\n}\n}\nä x ä\n";
  let project = Project::with(&[("a.txt", contents)]);
  succeeds(project.read("a.txt").await);
  refused(project.edit("a.txt", "none", "x").await, "`old_string` is not in it");
  refused(
    project.edit("a.txt", "ä", "x").await,
    "more than once, on line 4 and on line 4",
  );
  // The two overlap.
  refused(
    project.edit("a.txt", "}\n}\n", "x").await,
    "more than once, on line 1 and on line 2",
  );
  refused(project.edit("a.txt", "", "x").await, "`old_string` is empty");
  refused(project.edit("a.txt", "x", "x").await, "the same");
  assert_eq!(project.on_disk("a.txt"), contents);
  assert_eq!(project.changes(), []);

  let mut everywhere = edit("a.txt", "}", "]]");
  everywhere["replace_all"] = true.into();
  let answer = succeeds(project.call("edit_file", everywhere).await);
  assert_eq!(answer, "Replaced the text in `a.txt` in 3 places, first on line 1.");
  assert_eq!(project.on_disk("a.txt"), "]]\n]]\n]]\nä x ä\n");
}

#[tokio::test]
async fn edit_keeps_line_ends_and_byte_order_mark() {
  let project = Project::with(&[
    ("crlf.txt", "\u{feff}one\r\ntwo\r\nthree\r\n"),
    ("lf.txt", "one\ntwo\n"),
    ("both.txt", "one\r\ntwo\nthree\r\nfour\nfive\n"),
  ]);
  project.change("crlf.txt", "one\ntwo\n", "1\nand a half\n2\n").await;
  assert_eq!(project.on_disk("crlf.txt"), "\u{feff}1\r\nand a half\r\n2\r\nthree\r\n");
  // A line's end alone, and with the `\r` that a model may send.
  project.change("crlf.txt", "\r\nthree", " three").await;
  assert_eq!(project.on_disk("crlf.txt"), "\u{feff}1\r\nand a half\r\n2 three\r\n");
  project.change("lf.txt", "one\r\n", "1\r\n1.5\r\n").await;
  assert_eq!(project.on_disk("lf.txt"), "1\n1.5\ntwo\n");

  project
    .change("both.txt", "one\ntwo\nthree\n", "one\nTWO\nthree\n")
    .await;
  assert_eq!(project.on_disk("both.txt"), "one\r\nTWO\nthree\r\nfour\nfive\n");
  project.change("both.txt", "one\nTWO\nthree\n", "1\n2\n3\n").await;
  assert_eq!(project.on_disk("both.txt"), "1\r\n2\n3\r\nfour\nfive\n");
  // A line put in between leaves the others alone. Its own end is what the file has more of.
  project.change("both.txt", "1\n2\n3\n", "1\n2\n2.5\n3\n").await;
  assert_eq!(project.on_disk("both.txt"), "1\r\n2\n2.5\n3\r\nfour\nfive\n");
}

#[tokio::test]
async fn edit_needs_the_file_to_be_read_and_unchanged() {
  let project = Project::with(&[("a.txt", "one\ntwo\n")]);
  refused(project.edit("a.txt", "one", "1").await, "You have not read `a.txt`");
  let other = project
    .tools
    .call("other", call("read_file", json!({"path": "a.txt"})))
    .await;
  succeeds(other);
  refused(project.edit("a.txt", "one", "1").await, "You have not read `a.txt`");
  assert_eq!(project.on_disk("a.txt"), "one\ntwo\n");

  succeeds(project.read("a.txt").await);
  fs::write(project.path("a.txt"), "one\nzwei\n").unwrap();
  refused(
    project.edit("a.txt", "one", "1").await,
    "`a.txt` has changed since you read it. Read it again",
  );
  assert_eq!(project.on_disk("a.txt"), "one\nzwei\n");
  project.change("a.txt", "one", "1").await;

  // What another agent changed has to be read again too.
  let stale = project
    .tools
    .call("other", call("edit_file", edit("a.txt", "zwei", "2")))
    .await;
  refused(stale, "has changed since");
  assert_eq!(project.on_disk("a.txt"), "1\nzwei\n");
}

#[tokio::test]
async fn edit_does_not_write_what_it_may_not() {
  let project = Project::with(&[("a.txt", "one"), ("spaces.txt", &" ".repeat(1024))]);
  let set_readonly = |readonly| {
    let mut permissions = fs::metadata(project.path("a.txt")).unwrap().permissions();
    permissions.set_readonly(readonly);
    fs::set_permissions(project.path("a.txt"), permissions).unwrap();
  };
  set_readonly(true);
  succeeds(project.read("a.txt").await);
  let answer = project.edit("a.txt", "one", "1").await;
  set_readonly(false);
  refused(answer, "`a.txt` cannot be written");
  // By the rights of the file, not by its mark.
  icacls(&project.path("a.txt"), &["/deny", "*S-1-1-0:(WD)"]);
  refused(project.edit("a.txt", "one", "1").await, "`a.txt` cannot be written");
  assert_eq!(project.on_disk("a.txt"), "one");

  // 1 MB in each of 1024 places.
  succeeds(project.read("spaces.txt").await);
  let mut everywhere = edit("spaces.txt", " ", &"x".repeat(1024 * 1024));
  everywhere["replace_all"] = true.into();
  refused(project.call("edit_file", everywhere).await, "beyond 128 MB");

  refused(
    project.edit("none.txt", "one", "1").await,
    "There is no file `none.txt`",
  );
  assert_eq!(project.changes(), []);
  assert_eq!(project.names(), ["a.txt", "spaces.txt", "src"]);
}

/// One move puts the new file in place: whoever has the old one open keeps it whole.
#[tokio::test]
async fn edit_replaces_the_file_in_one_move() {
  let project = Project::with(&[("a.txt", "one\ntwo\n")]);
  let mut old = File::open(project.path("a.txt")).unwrap();
  project.change("a.txt", "one", "1").await;
  let mut contents = String::new();
  old.read_to_string(&mut contents).unwrap();
  assert_eq!(contents, "one\ntwo\n");
  assert_eq!(project.on_disk("a.txt"), "1\ntwo\n");

  // A program that lets nobody replace the file.
  let held = OpenOptions::new()
    .read(true)
    .share_mode(1)
    .open(project.path("a.txt"))
    .unwrap();
  refused(project.edit("a.txt", "two", "2").await, "Nothing was changed");
  drop(held);
  assert_eq!(project.on_disk("a.txt"), "1\ntwo\n");
  let log = project.log();
  assert_eq!(log.len(), 3, "{log:#?}");
  assert!(log[2].failed && log[2].change.is_none(), "{log:#?}");

  succeeds(project.edit("a.txt", "two", "2").await);
  assert_eq!(project.on_disk("a.txt"), "1\n2\n");
  assert_eq!(project.names(), ["a.txt", "src"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_waits_for_the_edit_before_it() {
  let before: String = (0..40).map(|n| format!("<{n}>\n")).collect();
  let project = Project::with(&[("a.txt", &before)]);
  succeeds(project.read("a.txt").await);
  let answers = join_all((0..40).map(|n| {
    let arguments = edit("a.txt", &format!("<{n}>"), &format!("[{n}]"));
    project.tools.call("tester", call("edit_file", arguments))
  }));
  for answer in answers.await {
    succeeds(answer);
  }
  let after = before.replace('<', "[").replace('>', "]");
  assert_eq!(project.on_disk("a.txt"), after);
  let changes = project.changes();
  assert_eq!(changes.len(), 40);
  assert!(changes.windows(2).all(|two| two[0].after == two[1].before));
  assert_eq!(changes[39].after, Some(hash(after.as_bytes())));
}

/// What a new file would not have by itself.
#[tokio::test]
async fn edit_keeps_rights_attributes_and_streams() {
  const HIDDEN: u32 = 2;
  let project = Project::with(&[("closed.txt", "one"), ("more.txt", "one"), ("moved.txt", "")]);
  // Only for the group "Users", whatever the folder says; and one right beside those from the folder.
  icacls(
    &project.path("closed.txt"),
    &["/inheritance:r", "/grant:r", "*S-1-5-32-545:(M)"],
  );
  icacls(&project.path("more.txt"), &["/grant", "*S-1-5-19:(R)"]);
  // A file that is moved keeps what its old folder gave it.
  let other = project.folder.path().join("other");
  fs::create_dir(&other).unwrap();
  icacls(&other, &["/grant", "*S-1-5-20:(OI)(R)"]);
  fs::write(other.join("moved.txt"), "one").unwrap();
  fs::rename(other.join("moved.txt"), project.path("moved.txt")).unwrap();

  for path in ["closed.txt", "more.txt", "moved.txt"] {
    let file = project.path(path);
    fs::write(project.path(&format!("{path}:Zone.Identifier")), "ZoneId=3").unwrap();
    let hidden = Command::new("attrib").arg("+h").arg(&file).status().unwrap();
    assert!(hidden.success());
    let before = rights(&project, &file);
    project.change(path, "one", "1").await;
    assert_eq!(project.on_disk(path), "1");
    assert_eq!(rights(&project, &file), before);
    assert_ne!(fs::metadata(&file).unwrap().file_attributes() & HIDDEN, 0);
    assert_eq!(project.on_disk(&format!("{path}:Zone.Identifier")), "ZoneId=3");
  }
  let own = [
    ("closed.txt", "D:P"),
    ("more.txt", ";;;LS)"),
    ("moved.txt", "ID;FR;;;NS)"),
  ];
  for (path, part) in own {
    let rights = rights(&project, &project.path(path));
    assert!(rights.contains(part), "{path}: {rights}");
  }
}

fn icacls(file: &Path, arguments: &[&str]) {
  let done = Command::new("icacls").arg(file).args(arguments).output().unwrap();
  assert!(done.status.success(), "{done:?}");
}

/// The rights of a file in the short form that Windows has for them.
fn rights(project: &Project, file: &Path) -> String {
  let saved = project.folder.path().join("rights");
  icacls(file, &["/save", saved.to_str().unwrap()]);
  let saved: Vec<u16> = fs::read(saved)
    .unwrap()
    .chunks_exact(2)
    .map(|two| u16::from_le_bytes([two[0], two[1]]))
    .collect();
  String::from_utf16(&saved).unwrap()
}

// --- Paths ---

#[tokio::test]
async fn path_out_of_the_workspace_is_refused_in_every_spelling() {
  let project = Project::with(&[("a.txt", "inside\n")]);
  let outside = project.folder.path();
  let secret = outside.join("secret.txt");
  fs::write(&secret, "secret\n").unwrap();
  // Its name begins like the workspace's.
  fs::create_dir(outside.join("app-old")).unwrap();
  fs::write(outside.join("app-old/secret.txt"), "secret\n").unwrap();
  junction(&project.path("link"), outside);
  fs::create_dir(outside.join("gone")).unwrap();
  junction(&project.path("nowhere"), &outside.join("gone"));
  fs::remove_dir(outside.join("gone")).unwrap();

  let secret = secret.to_str().unwrap();
  let app = project.path("");
  let app = app.to_str().unwrap().trim_end_matches(['\\', '/']);
  let (drive, below) = secret.split_at(2);
  let spellings = [
    "../secret.txt",
    r"..\secret.txt",
    "src/../../secret.txt",
    "none/../../secret.txt",
    "../app-old/secret.txt",
    "../APP-OLD/SECRET.TXT",
    secret,
    &secret.to_ascii_uppercase(),
    &secret.to_ascii_lowercase(),
    &secret.replace('\\', "/"),
    below,
    &format!(r"\\?\{secret}"),
    &format!(r"\\?\{app}\..\secret.txt"),
    &format!(r"\\?\{app}\src/../../secret.txt"),
    &format!(r"\\.\{secret}"),
    &format!(r"\??\{secret}"),
    &format!("//?/{}", secret.replace('\\', "/")),
    &format!(r"\\localhost\{}${below}", &drive[..1]),
    &format!(r"\\?\UNC\localhost\{}${below}", &drive[..1]),
    &format!(r"\\?\GLOBALROOT\DosDevices\{secret}"),
    &format!("{app}-old/secret.txt"),
    "link/secret.txt",
    "LINK/app-old/secret.txt",
    "src/../link/secret.txt",
    "nowhere/secret.txt",
    "nowhere",
    &format!("{drive}secret.txt"),
    &format!("{drive}a.txt"),
    "a.txt:b",
    "a.txt::$DATA",
    "../secret.txt::$DATA",
    "NUL",
    "nul.txt",
    "src/Con",
    "aux .c",
    "COM1",
    "lpt².log",
    "CONIN$",
    r"\\.\NUL",
    r"\\.\pipe\simpleharness",
    "../none.txt",
    "Q:/none/none.txt",
  ];
  for path in spellings {
    // Read before the edit, so that "not read" is not what stops it.
    for answer in [project.read(path).await, project.edit(path, "secret", "changed").await] {
      assert!(answer.failed, "{path}: {}", answer.text);
      assert!(!answer.text.contains("not read"), "{path}: {}", answer.text);
      assert!(!answer.text.contains("There is no file"), "{path}: {}", answer.text);
    }
  }
  assert_eq!(fs::read_to_string(secret).unwrap(), "secret\n");
  assert_eq!(
    fs::read_to_string(outside.join("app-old/secret.txt")).unwrap(),
    "secret\n"
  );
  // Each refusal is in the log, with the path as it was given.
  let log = project.log();
  assert_eq!(log.len(), spellings.len() * 2);
  assert!(log.iter().all(|record| record.failed && record.change.is_none()));
  assert_eq!(log[0].arguments["path"], "../secret.txt");
}

#[tokio::test]
async fn path_inside_the_workspace_is_the_same_file_in_every_spelling() {
  let project = Project::with(&[("src/Main.rs", "0")]);
  junction(&project.path("link"), &project.path("src"));
  let full = project.path(r"src\Main.rs");
  let full = full.to_str().unwrap();
  let app = project.path("");
  let app = app.to_str().unwrap().trim_end_matches(['\\', '/']);
  let spellings = [
    "src/Main.rs",
    r"src\Main.rs",
    "./src//Main.rs",
    "SRC/main.RS",
    "src/../src/Main.rs",
    "none/../src/Main.rs",
    "../app/src/Main.rs",
    "link/Main.rs",
    "link/../src/main.rs",
    full,
    &full.to_ascii_uppercase(),
    &full.replace('\\', "/"),
    &full[2..],
    &format!(r"\\?\{full}"),
    &format!(r"\\?\{app}\link\..\src\MAIN.rs"),
    &format!("//?/{}", full.replace('\\', "/")),
  ];
  // Read once. Every other spelling is then known to be the same file.
  succeeds(project.read(full).await);
  for (number, path) in spellings.iter().enumerate() {
    assert_eq!(succeeds(project.read(path).await), format!("1\t{number}\n"), "{path}");
    succeeds(project.edit(path, &number.to_string(), &(number + 1).to_string()).await);
  }
  assert_eq!(project.on_disk("src/Main.rs"), spellings.len().to_string());
  let changes = project.changes();
  assert_eq!(changes.len(), spellings.len());
  assert!(
    changes.iter().all(|change| change.path == "src/Main.rs"),
    "{changes:#?}"
  );
}

#[tokio::test]
async fn path_through_a_symbolic_link_is_followed() {
  let project = Project::with(&[("src/a.txt", "one\n")]);
  let secret = project.folder.path().join("secret.txt");
  fs::write(&secret, "secret\n").unwrap();
  match symlink_file(&secret, project.path("secret.txt")) {
    // ERROR_PRIVILEGE_NOT_HELD: only for administrators, or in developer mode.
    Err(error) if error.raw_os_error() == Some(1314) => {
      eprintln!("skipped: Windows does not let this account make symbolic links");
      return;
    }
    made => made.unwrap(),
  }
  symlink_dir(project.folder.path(), project.path("up")).unwrap();
  symlink_file(project.folder.path().join("gone.txt"), project.path("gone.txt")).unwrap();
  symlink_file("src/a.txt".replace('/', "\\"), project.path("inside.txt")).unwrap();
  for path in ["secret.txt", "up/secret.txt", "up/none.txt"] {
    refused(project.read(path).await, "is outside the workspace");
    refused(
      project.edit(path, "secret", "changed").await,
      "is outside the workspace",
    );
  }
  refused(project.read("gone.txt").await, "cannot be found");
  assert_eq!(fs::read_to_string(&secret).unwrap(), "secret\n");

  // The file at its end is changed, and the link stays one.
  project.change("inside.txt", "one", "1").await;
  assert_eq!(project.on_disk("src/a.txt"), "1\n");
  assert!(project.path("inside.txt").is_symlink());
  assert_eq!(project.changes()[0].path, "src/a.txt");
}

#[tokio::test]
async fn path_with_short_names_is_the_long_one() {
  let project = Project::new();
  let (inside, outside) = (
    project.path("a long folder"),
    project.folder.path().join("outside of it"),
  );
  for folder in [&inside, &outside] {
    fs::create_dir(folder).unwrap();
    fs::write(folder.join("a long name.txt"), "one\n").unwrap();
  }
  let short = |path: &Path| {
    let said = Command::new("cmd")
      .args(["/c", "for", "%I", "in", "("])
      .arg(path)
      .args([")", "do", "@echo", "%~sI"])
      .output()
      .unwrap();
    String::from_utf8(said.stdout).unwrap().trim().to_owned()
  };
  let (inside, outside) = (
    short(&inside.join("a long name.txt")),
    short(&outside.join("a long name.txt")),
  );
  if !inside.ends_with("~1.TXT") {
    eprintln!("skipped: this drive has no short names, only {inside}");
    return;
  }
  let below: Vec<_> = outside.rsplit('\\').take(2).collect();
  for path in [&outside, &format!("../{}/{}", below[1], below[0])] {
    refused(project.read(path).await, "is outside the workspace");
    refused(project.edit(path, "one", "1").await, "is outside the workspace");
  }
  project.change(&inside, "one", "1").await;
  assert_eq!(project.changes()[0].path, "a long folder/a long name.txt");
}

#[test]
fn path_of_the_workspace_has_to_be_a_folder() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("a.txt");
  fs::write(&file, "").unwrap();
  let open = |workspace: &Path| FileTools::new(workspace, ToolLog::open(&folder.path().join("log")).unwrap());
  assert!(open(&file).is_err());
  assert!(open(&folder.path().join("none")).is_err());
  assert!(open(folder.path()).is_ok());
}

// --- The log ---

#[tokio::test]
async fn log_has_one_record_for_each_call() {
  let long = "ä".repeat(5000);
  let project = Project::with(&[("a.txt", &format!("ones {long}\n"))]);
  let began = std::time::SystemTime::now();
  succeeds(project.read("a.txt").await);
  succeeds(project.edit("a.txt", "one", "1").await);
  refused(project.edit("a.txt", "none", "1").await, "not in it");
  refused(project.read("../a.txt").await, "outside");
  refused(project.read("none.txt").await, "no file");
  refused(project.call("run_command", json!({"command": "dir"})).await, "no tool");
  refused(project.call("read_file", json!([1])).await, "arguments");

  let log = project.log();
  assert_eq!(
    log.iter().map(|record| record.failed).collect::<Vec<_>>(),
    [false, false, true, true, true, true, true]
  );
  assert_eq!(project.changes().len(), 1);
  assert!(log[1].change.is_some());
  assert!(log.iter().all(|record| record.agent == "tester"));
  assert!(log.is_sorted_by_key(|record| record.time));
  let since = Duration::from_millis(log[0].time + 1);
  assert!(since >= began.duration_since(std::time::UNIX_EPOCH).unwrap());
  assert_eq!(log[5].tool, "run_command");
  assert_eq!(log[5].arguments, json!({"command": "dir"}));
  // Its beginning. The 2,048th byte is in the middle of a character.
  assert!(log[0].answer.starts_with("1\tones ää"));
  assert_eq!(log[0].answer.len(), 2047);
}

#[tokio::test]
async fn log_is_continued_after_a_line_that_was_cut_off() {
  const HALF: &str = "{\"time\":17";
  let folder = tempfile::tempdir().unwrap();
  let path = folder.path().join("log.jsonl");
  let workspace = folder.path().join("app");
  fs::create_dir(&workspace).unwrap();
  let mut expected = Vec::new();
  for round in 0..3 {
    let tools = FileTools::new(&workspace, ToolLog::open(&path).unwrap()).unwrap();
    let file = format!("none{round}.txt");
    let answer = tools.call("tester", call("read_file", json!({"path": file}))).await;
    refused(answer.clone(), &format!("There is no file `{file}`"));
    expected.push(Some(answer.text));
    drop(tools);

    let log = fs::read_to_string(&path).unwrap();
    let found: Vec<_> = log
      .lines()
      .map(|line| match serde_json::from_str::<Record>(line) {
        Ok(record) => Some(record.answer),
        Err(_) => {
          assert_eq!(line, HALF);
          None
        }
      })
      .collect();
    assert_eq!(found, expected);
    // After the last line that is whole, nothing is put in between.
    if round == 0 {
      let mut end = OpenOptions::new().append(true).open(&path).unwrap();
      end.write_all(HALF.as_bytes()).unwrap();
      expected.push(None);
    }
  }
}

#[test]
fn log_is_not_shared_with_others_that_write() {
  let folder = tempfile::tempdir().unwrap();
  let path = folder.path().join("log.jsonl");
  let log = ToolLog::open(&path).unwrap();
  assert!(ToolLog::open(&path).is_err(), "two would write over each other");
  assert!(fs::remove_file(&path).is_err());
  assert!(File::open(&path).is_ok());
  drop(log);
  assert!(ToolLog::open(&path).is_ok());
}

#[tokio::test]
async fn log_that_cannot_be_written_stops_the_edit() {
  let project = Project::with(&[("a.txt", "one")]);
  succeeds(project.read("a.txt").await);
  let held = File::open(project.folder.path().join("log.jsonl")).unwrap();
  held.lock().unwrap();
  refused(
    project.edit("a.txt", "one", "1").await,
    "The tool log cannot be written",
  );
  refused(project.read("a.txt").await, "The tool log cannot be written");
  held.unlock().unwrap();
  assert_eq!(project.on_disk("a.txt"), "one");
  assert_eq!(project.log().len(), 1);
  succeeds(project.edit("a.txt", "one", "1").await);
  assert_eq!(project.changes().len(), 1);
}

/// Gives up edits at every moment there is, from before they begin to after they are done.
#[test]
fn log_and_disk_agree_after_a_call_was_given_up() {
  let runtime = tokio::runtime::Builder::new_current_thread()
    // With one thread, a call that is answered shows that the one before it has ended.
    .max_blocking_threads(1)
    .build()
    .unwrap();
  runtime.block_on(async {
    let project = Project::with(&[("a.txt", "0")]);
    succeeds(project.read("a.txt").await);
    let mut value = 0;
    let mut outcomes = [0, 0];
    for round in 0..100_u32 {
      let arguments = edit("a.txt", &value.to_string(), &(value + 1).to_string());
      let mut work = project.tools.call("tester", call("edit_file", arguments));
      if round > 0 {
        assert!((&mut work).now_or_never().is_none());
        std::thread::sleep(Duration::from_micros(u64::from(round) * 40));
      }
      drop(work);
      succeeds(project.read("a.txt").await);

      let now: usize = project.on_disk("a.txt").parse().unwrap();
      assert!(now == value || now == value + 1);
      assert!(round > 0 || now == value, "it was never begun");
      outcomes[now - value] += 1;
      value = now;
      let changes = project.changes();
      assert_eq!(changes.len(), value);
      if let Some(last) = changes.last() {
        assert_eq!(last.after, Some(hash(value.to_string().as_bytes())));
      }
    }
    assert!(outcomes[1] > 0, "{outcomes:?}");
  });
}

/// An edit that still waits when its turn is stopped must not happen afterwards.
#[test]
fn log_and_disk_know_nothing_of_a_call_that_never_began() {
  let runtime = tokio::runtime::Builder::new_current_thread()
    .max_blocking_threads(1)
    .build()
    .unwrap();
  runtime.block_on(async {
    let project = Project::with(&[("a.txt", "one")]);
    succeeds(project.read("a.txt").await);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let busy = tokio::task::spawn_blocking(move || wait.recv());
    let mut work = project
      .tools
      .call("tester", call("edit_file", edit("a.txt", "one", "1")));
    assert!((&mut work).now_or_never().is_none());
    drop(work);
    go.send(()).unwrap();
    busy.await.unwrap().unwrap();
    succeeds(project.read("a.txt").await);
    assert_eq!(project.on_disk("a.txt"), "one");
    assert_eq!(project.log().len(), 2);
  });
}
