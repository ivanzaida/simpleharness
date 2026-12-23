//! `edit_file`: what the model reads, what is on the disk, what the log says.

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;

use futures_util::future::join_all;
use serde_json::json;
use simpleharness_core::tools::Toolbox;
use simpleharness_core::tools::log::{Change, hash};

use crate::support::project::{Project, call, edit, refused, succeeds};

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

/// What Windows PowerShell writes. `read_file` shows it, so the refusal must not say that it cannot be shown.
#[tokio::test]
async fn edit_says_what_to_do_with_a_file_in_utf_16() {
  let project = Project::new();
  let wide: Vec<_> = "\u{feff}one\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
  fs::write(project.path("a.txt"), &wide).unwrap();
  assert!(succeeds(project.read("a.txt").await).starts_with("1\tone\n"));
  let because = "`a.txt` is UTF-16. The file tools can show it but not change it. Turn it into UTF-8 with a command first, \
                 and then read it again.";
  refused(project.edit("a.txt", "one", "two").await, because);
  assert_eq!(fs::read(project.path("a.txt")).unwrap(), wide);

  fs::write(project.path("a.txt"), "one\r\n").unwrap();
  project.change("a.txt", "one", "two").await;
  assert_eq!(project.on_disk("a.txt"), "two\r\n");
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
  assert!(log[2].failed && log[2].changes.is_empty(), "{log:#?}");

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
