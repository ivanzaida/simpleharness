//! `apply_patch`: what the model reads, what is on the disk, what the log says.

use std::fs;
use std::os::windows::fs::{MetadataExt, symlink_file};
use std::process::Command;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::tools::apply_patch::ApplyPatch;
use simpleharness_core::tools::log::{Change, hash};
use simpleharness_core::tools::{EditFile, ReadFile, ToolAnswer};

use crate::support::project::{Project, junction, refused, succeeds};
use crate::write_file::NOT_FOR_WINDOWS;

/// With these files, all of them read.
async fn project(files: &[(&str, &str)]) -> Project {
  let project = Project::with_tools(vec![Arc::new(ReadFile), Arc::new(EditFile), Arc::new(ApplyPatch)]);
  for (path, contents) in files {
    fs::write(project.path(path), contents).unwrap();
    succeeds(project.read(path).await);
  }
  project
}

/// Without the first line and the last one.
async fn patch(project: &Project, lines: &str) -> ToolAnswer {
  whole(project, &format!("*** Begin Patch\n{lines}\n*** End Patch")).await
}

async fn whole(project: &Project, patch: &str) -> ToolAnswer {
  project.call("apply_patch", json!({"patch": patch})).await
}

/// What becomes of a file with this text.
async fn update(before: &str, pieces: &str) -> Result<String, String> {
  let project = project(&[("a.txt", before)]).await;
  let answer = patch(&project, &format!("*** Update File: a.txt\n{pieces}")).await;
  let after = project.on_disk("a.txt");
  assert_eq!(project.names(), ["a.txt", "src"]);
  if answer.failed {
    assert_eq!(after, before);
    assert_eq!(project.changes(), []);
    return Err(answer.text);
  }
  Ok(after)
}

async fn becomes(before: &str, pieces: &str, after: &str) {
  assert_eq!(update(before, pieces).await.as_deref(), Ok(after), "{pieces}");
}

async fn is_refused(before: &str, pieces: &str, because: &str) {
  let refusal = update(before, pieces).await.unwrap_err();
  assert!(refusal.contains(because), "{refusal}");
}

// --- All of it or nothing ---

#[tokio::test]
async fn apply_patch_does_all_that_it_says() {
  let files = [
    ("a.txt", "one\ntwo\n"),
    ("gone.txt", "gone\n"),
    ("src/b.txt", "1\n2\n3\n"),
    ("src/c.txt", "c\n"),
  ];
  let project = project(&files).await;
  let answer = patch(
    &project,
    "*** Update File: a.txt\n@@\n one\n-two\n+2\n*** Add File: new/deep/d.txt\n+first\n+\n+third\n*** Delete File: \
     gone.txt\n*** Update File: src/b.txt\n*** Move to: moved/b.txt\n@@\n-1\n+one\n 2\n-3\n+three\n*** Update File: \
     src/c.txt\n*** Move to: c.txt",
  )
  .await;
  assert_eq!(
    succeeds(answer),
    "Changed `a.txt` on line 2.\nAdded `new/deep/d.txt`.\nDeleted `gone.txt`.\nMoved `src/b.txt` to `moved/b.txt` and \
     changed it in 2 places, first on line 1.\nMoved `src/c.txt` to `c.txt`."
  );
  assert_eq!(project.on_disk("a.txt"), "one\n2\n");
  assert_eq!(project.on_disk("new/deep/d.txt"), "first\n\nthird\n");
  assert_eq!(project.on_disk("moved/b.txt"), "one\n2\nthree\n");
  assert_eq!(project.on_disk("c.txt"), "c\n");
  assert_eq!(project.names(), ["a.txt", "c.txt", "moved", "new", "src"]);
  assert_eq!(fs::read_dir(project.path("src")).unwrap().count(), 0);

  let change = |path: &str, before: Option<&str>, after: Option<&str>| Change {
    path: path.into(),
    before: before.map(|text| hash(text.as_bytes())),
    after: after.map(|text| hash(text.as_bytes())),
  };
  let expected = [
    change("a.txt", Some("one\ntwo\n"), Some("one\n2\n")),
    change("new/deep/d.txt", None, Some("first\n\nthird\n")),
    change("gone.txt", Some("gone\n"), None),
    change("moved/b.txt", None, Some("one\n2\nthree\n")),
    change("src/b.txt", Some("1\n2\n3\n"), None),
    change("c.txt", None, Some("c\n")),
    change("src/c.txt", Some("c\n"), None),
  ];
  assert_eq!(project.changes(), expected);

  // It knows the files as it left them, under their new names.
  succeeds(project.edit("moved/b.txt", "one", "1").await);
  succeeds(project.edit("new/deep/d.txt", "first", "1st").await);
  refused(project.edit("src/c.txt", "c", "C").await, "There is no file");
}

/// The last file cannot be put in place, because the folder of another one has taken its name.
#[tokio::test]
async fn apply_patch_does_nothing_if_one_file_cannot_be_written() {
  let files = [("a.txt", "one\n"), ("b.txt", "two\n"), ("src/c.txt", "three\n")];
  let project = project(&files).await;
  let state = |path| {
    let found = fs::metadata(project.path(path)).unwrap();
    (found.creation_time(), found.last_write_time())
  };
  let before = files.map(|(path, _)| state(path));
  let answer = patch(
    &project,
    "*** Update File: a.txt\n-one\n+1\n*** Delete File: b.txt\n*** Update File: src/c.txt\n*** Move to: \
     new/deep/c.txt\n*** Add File: d.txt\n+d\n*** Add File: x\n+x\n*** Add File: x/y.txt\n+y",
  )
  .await;
  refused(answer, "There is already something at `x`");
  for (path, contents) in files {
    assert_eq!(project.on_disk(path), contents);
  }
  assert_eq!(files.map(|(path, _)| state(path)), before);
  assert_eq!(project.names(), ["a.txt", "b.txt", "src"]);
  assert_eq!(fs::read_dir(project.path("src")).unwrap().count(), 1);
  assert_eq!(project.changes(), []);
  let log = project.log();
  assert!(log.len() == 4 && log[3].failed, "{log:#?}");
}

#[tokio::test]
async fn apply_patch_needs_every_file_to_be_read_and_unchanged() {
  let project = project(&[("a.txt", "one\n"), ("b.txt", "two\n")]).await;
  fs::write(project.path("new.txt"), "by a person\n").unwrap();
  for lines in [
    "*** Update File: new.txt\n-by a person\n+x",
    "*** Delete File: new.txt",
    "*** Add File: new.txt\n+x",
    "*** Update File: a.txt\n*** Move to: new.txt",
  ] {
    let lines = format!("*** Update File: b.txt\n-two\n+2\n{lines}");
    refused(patch(&project, &lines).await, "You have not read `new.txt`");
  }
  fs::write(project.path("a.txt"), "one\nby a person\n").unwrap();
  for lines in ["*** Update File: a.txt\n-one\n+1", "*** Delete File: a.txt"] {
    refused(patch(&project, lines).await, "`a.txt` has changed since you read it");
  }
  refused(
    patch(&project, "*** Delete File: none.txt").await,
    "There is no file `none.txt`",
  );
  refused(patch(&project, "*** Delete File: src").await, "`src` is a folder");
  assert_eq!(project.changes(), []);
  assert_eq!(project.on_disk("new.txt"), "by a person\n");
  assert_eq!(project.on_disk("b.txt"), "two\n");

  // Once it is read, a new file can take its place, as with Codex.
  succeeds(project.read("new.txt").await);
  let answer = succeeds(patch(&project, "*** Add File: new.txt\n+x").await);
  assert_eq!(answer, "Replaced `new.txt`.");
  succeeds(patch(&project, "*** Update File: b.txt\n*** Move to: new.txt").await);
  assert_eq!(project.on_disk("new.txt"), "two\n");
  assert!(!project.path("b.txt").exists());
}

#[tokio::test]
async fn apply_patch_refuses_a_file_that_is_named_twice() {
  let project = project(&[("a.txt", "one\n"), ("b.txt", "two\n")]).await;
  for lines in [
    "*** Update File: a.txt\n-one\n+1\n*** Update File: ./A.TXT\n-one\n+1",
    "*** Delete File: a.txt\n*** Add File: a.txt\n+1",
    "*** Update File: a.txt\n*** Move to: b.txt\n*** Delete File: b.txt",
    "*** Update File: a.txt\n*** Move to: A.txt",
  ] {
    let refusal = patch(&project, lines).await;
    assert!(refusal.text.contains("twice"), "{}", refusal.text);
    refused(refusal, "Nothing was changed");
  }
  refused(
    patch(&project, "*** Add File: new.txt\n+1\n*** Add File: New.txt\n+1").await,
    "names `New.txt` twice",
  );
  assert_eq!(project.names(), ["a.txt", "b.txt", "src"]);
  assert_eq!(project.changes(), []);
}

/// To delete a link would delete the file it leads to, and leave the link.
#[tokio::test]
async fn apply_patch_does_not_take_a_link_for_its_file() {
  let project = project(&[("AGENTS.md", "rules\n"), ("src/a.txt", "one\n"), ("src/b.txt", "two\n")]).await;
  // Windows lets every account make this kind of link, and it is told from a file in the same way.
  junction(&project.path("link"), &project.path("src"));
  let mut links = vec![("link", "src")];
  // Not every account may make this one.
  if symlink_file("AGENTS.md", project.path("CLAUDE.md")).is_ok() {
    links.push(("CLAUDE.md", "AGENTS.md"));
  }
  for (link, target) in links {
    for path in [link.to_owned(), format!("./{link}/"), format!("src/../{link}/x/..")] {
      for lines in [
        format!("*** Delete File: {path}"),
        format!("*** Update File: {path}\n*** Move to: new.txt"),
      ] {
        refused(
          patch(&project, &lines).await,
          &format!("is a link to `{target}`, which would be gone while the link stays"),
        );
      }
    }
    assert!(project.path(link).is_symlink());
  }
  assert_eq!(project.changes(), []);
  assert_eq!(project.on_disk("AGENTS.md"), "rules\n");

  // One further up is only a way to the file.
  let answer = patch(
    &project,
    "*** Delete File: link/a.txt\n*** Update File: link/b.txt\n*** Move to: b.txt",
  );
  succeeds(answer.await);
  assert_eq!(fs::read_dir(project.path("src")).unwrap().count(), 0);
  assert_eq!(project.on_disk("b.txt"), "two\n");
}

#[tokio::test]
async fn apply_patch_makes_no_name_that_windows_does_not_know() {
  let project = project(&[("a.txt", "one\n")]).await;
  for (name, because) in NOT_FOR_WINDOWS {
    for lines in [
      format!("*** Add File: {name}\n+x"),
      format!("*** Update File: a.txt\n*** Move to: {name}"),
    ] {
      refused(patch(&project, &lines).await, because);
    }
  }
  assert_eq!(project.names(), ["a.txt", "src"]);
  assert_eq!(project.on_disk("a.txt"), "one\n");
  assert!(fs::read(project.path("a.txt:stream")).is_err());
}

/// What a new file would not have by itself.
#[tokio::test]
async fn apply_patch_keeps_rights_attributes_and_streams_of_a_file_that_moves() {
  const HIDDEN: u32 = 2;
  let project = project(&[("a.txt", "one\n")]).await;
  let run = |program: &str, arguments: &[&str]| {
    let done = Command::new(program)
      .args(arguments)
      .current_dir(project.path("."))
      .output()
      .unwrap();
    assert!(done.status.success(), "{done:?}");
    String::from_utf8_lossy(&done.stdout).into_owned()
  };
  // Only for the group "Users", whatever the folder says.
  run("icacls", &["a.txt", "/inheritance:r", "/grant:r", "*S-1-5-32-545:(M)"]);
  fs::write(project.path("a.txt:Zone.Identifier"), "ZoneId=3").unwrap();
  run("attrib", &["+h", "a.txt"]);
  let rights = run("icacls", &["a.txt"]);

  let answer = patch(&project, "*** Update File: a.txt\n*** Move to: new/b.txt\n-one\n+1").await;
  succeeds(answer);
  assert_eq!(project.on_disk("new/b.txt"), "1\n");
  assert_eq!(project.on_disk("new/b.txt:Zone.Identifier"), "ZoneId=3");
  let attributes = fs::metadata(project.path("new/b.txt")).unwrap().file_attributes();
  assert_ne!(attributes & HIDDEN, 0);
  assert_eq!(run("icacls", &["new/b.txt"]).replace("new/b.txt", "a.txt"), rights);
  assert_eq!(project.names(), ["new", "src"]);
}

// --- Where a piece belongs ---

/// The cases of Codex's own tests, in `file_update_tests.rs`.
#[tokio::test]
async fn apply_patch_finds_the_pieces_like_codex() {
  becomes(
    "foo\nbar\nbaz\nqux\n",
    "@@\n foo\n-bar\n+BAR\n@@\n baz\n-qux\n+QUX",
    "foo\nBAR\nbaz\nQUX\n",
  )
  .await;
  becomes("foo\nbar\nbaz\n", "@@\n-foo\n+FOO\n bar", "FOO\nbar\nbaz\n").await;
  becomes("foo\nbar\nbaz\n", "@@\n foo\n bar\n-baz\n+BAZ", "foo\nbar\nBAZ\n").await;
  becomes("foo\nbar\n", "@@\n+quux\n*** End of File", "foo\nbar\nquux\n").await;
  becomes(
    "a\nb\nc\nd\ne\nf\n",
    "@@\n a\n-b\n+B\n@@\n d\n-e\n+E\n@@\n f\n+g\n*** End of File",
    "a\nB\nc\nd\nE\nf\ng\n",
  )
  .await;
}

#[tokio::test]
async fn apply_patch_refuses_a_piece_that_fits_nowhere_or_in_several_places() {
  let file = "fn a() {\n  one();\n}\nfn b() {\n  one();\n}\n";
  is_refused(
    file,
    "@@\n fn a() {\n@@\n   three();\n-  four();",
    "Piece 2 for `a.txt`, which begins with `three();`, is not in the file after the piece before it. Read the place \
     again",
  )
  .await;
  is_refused(
    file,
    "@@\n-  one();\n+  two();",
    "Piece 1 for `a.txt`, which begins with `one();`, fits in more than one place, on line 2 and on line 5.",
  )
  .await;
  // The two overlap.
  is_refused("}\n}\n}\n", "-}\n-}", "on line 1 and on line 2").await;
  is_refused(
    file,
    "@@ fn b() {\n-  one();\n@@ fn a() {\n-  one();",
    "Piece 2 for `a.txt`, which begins with `one();`, is to be below `fn a() {`, and that line is not in the file after \
     the piece before it.",
  )
  .await;
  is_refused(
    file,
    "@@\n fn b() {\n@@\n-fn a() {",
    "Piece 2 for `a.txt`, which begins with `fn a() {`, is in the file only above the piece before it.",
  )
  .await;
  is_refused(file, "@@ -1,3 +1,3 @@\n-  one();", "goes a whole line of the file").await;
  is_refused(file, "@@\n-fn a() {\n*** End of File", "is not at the end of the file").await;
  // A blank line alone is no place, if there is none.
  is_refused(
    "one\n",
    " \n+x",
    "Piece 1 for `a.txt`, which begins with `x`, is not in the file",
  )
  .await;
}

/// The line behind `@@`, the pieces before it and the end of the file tell places apart.
#[tokio::test]
async fn apply_patch_takes_the_place_that_the_patch_tells() {
  let file = "class A\n  fn a\n    one\n  fn b\n    one\nclass B\n  fn a\n    one\n";
  becomes(
    file,
    "@@   fn b\n-    one\n+    two",
    "class A\n  fn a\n    one\n  fn b\n    two\nclass B\n  fn a\n    one\n",
  )
  .await;
  is_refused(file, "@@   fn a\n-    one", "on line 3 and on line 8").await;
  becomes(
    file,
    "@@ class B\n@@   fn a\n-    one\n+    two",
    "class A\n  fn a\n    one\n  fn b\n    one\nclass B\n  fn a\n    two\n",
  )
  .await;
  // The line behind `@@` once more as the first one that stays.
  becomes(
    file,
    "@@ class B\n class B\n-  fn a\n+  fn c",
    "class A\n  fn a\n    one\n  fn b\n    one\nclass B\n  fn c\n    one\n",
  )
  .await;
  becomes(
    file,
    "@@\n class B\n@@\n-    one\n+    two",
    "class A\n  fn a\n    one\n  fn b\n    one\nclass B\n  fn a\n    two\n",
  )
  .await;
  becomes(
    file,
    "@@\n   fn a\n-    one\n+    two\n*** End of File",
    "class A\n  fn a\n    one\n  fn b\n    one\nclass B\n  fn a\n    two\n",
  )
  .await;
  // Two that lead to the same place are one.
  becomes("x\nx\none\n", "@@ x\n-one\n+1", "x\nx\n1\n").await;
}

#[tokio::test]
async fn apply_patch_puts_new_lines_alone_where_the_patch_tells() {
  becomes("a\nb\nc\n", "@@ a\n+new", "a\nnew\nb\nc\n").await;
  becomes("a\nb\nc\n", "+new\n+er", "a\nb\nc\nnew\ner\n").await;
  becomes("a\nb\nc\n", "@@\n+new\n@@\n-b\n+B", "a\nB\nc\nnew\n").await;
  becomes("", "+new", "new\n").await;
  is_refused(
    "a\nb\na\n",
    "@@ a\n+new",
    "fits in more than one place, on line 2 and on line 4",
  )
  .await;
}

/// What Codex forgives models too.
#[tokio::test]
async fn apply_patch_forgives_spaces_and_typographic_characters() {
  becomes("  one  \ntwo\n", " one\n-two\n+2", "  one  \n2\n").await;
  becomes("\tone\n\ttwo\n", "  one\n-  two\n+\t2", "\tone\n\t2\n").await;
  becomes(
    "say “hi” \u{2013} it\u{a0}is\u{2019}t\n",
    "-say \"hi\" - it is't\n+x",
    "x\n",
  )
  .await;
  // What is exactly there goes before what is nearly.
  becomes("  one\none\n", "-one\n+1", "  one\n1\n").await;
  // The end of the last line taken for a blank line.
  becomes("a\nb\n", " a\n-b\n+B\n ", "a\nB\n").await;
  becomes("a\nb\n", " a\n-b\n-\n+B\n+", "a\nB\n").await;
  becomes("a\nb\n", " b\n \n+c", "a\nb\n\nc\n").await;
}

/// Lines without any sign at the end of a piece only part it from what comes next in the patch.
#[tokio::test]
async fn apply_patch_does_not_take_a_gap_for_a_place() {
  let file = "if a:\n    return x\nreturn x\n\nb\n";
  let after = "if a:\n    return y\nreturn x\n\nb\n";
  becomes(file, "-    return x\n+    return y\n", after).await;
  becomes(file, "-    return x\n+    return y\n\n\n@@\n b\n", after).await;
  // With a space the model says that the line is there. It is not, where the others fit best.
  is_refused(file, "-    return x\n+    return y\n ", "on line 2 and on line 3").await;
  is_refused("a\none\nb\none\n\nc\n", "-one\n+1\n", "on line 2 and on line 4").await;
  becomes("a\none\nb\none\n\nc\n", "-one\n+1\n ", "a\none\nb\n1\n\nc\n").await;
  // The same if there are spaces in the blank line of the file.
  becomes("x\ny\nx\n  \n", "-x\n+1\n ", "x\ny\n1\n  \n").await;
  becomes("a\n\nb\n", "+new\n", "a\n\nb\nnew\n").await;

  let project = project(&[("a.txt", "a\none\nb\none\n\nc\n"), ("b.txt", "b\n")]).await;
  let answer = patch(&project, "*** Update File: a.txt\n-one\n+1\n\n*** Delete File: b.txt").await;
  refused(answer, "on line 2 and on line 4");
  // A move with nothing to change in the file.
  let answer = patch(
    &project,
    "*** Update File: b.txt\n*** Move to: c.txt\n\n*** Add File: d.txt\n+d",
  );
  succeeds(answer.await);
  assert_eq!(project.names(), ["a.txt", "c.txt", "d.txt", "src"]);
}

#[tokio::test]
async fn apply_patch_keeps_line_ends_and_byte_order_mark() {
  becomes(
    "\u{feff}one\r\ntwo\r\nthree\r\n",
    " one\n-two\n+2\n+2.5\n three",
    "\u{feff}one\r\n2\r\n2.5\r\nthree\r\n",
  )
  .await;
  becomes("\u{feff}one\r\n", "-one\r\n+1\r\n", "\u{feff}1\r\n").await;
  becomes(
    "one\r\ntwo\nthree\nfour\n",
    "-one\n-two\n+1\n+2\n+2.5\n three",
    "1\r\n2\n2.5\nthree\nfour\n",
  )
  .await;
  // A last line without an end.
  becomes("one\ntwo", " one\n-two\n+2", "one\n2").await;
  becomes("one\ntwo", " two\n+three\n+four", "one\ntwo\nthree\nfour").await;
  becomes("one\ntwo", "-one\n two", "two").await;
  becomes("one\ntwo", " one\n-two", "one\n").await;
  becomes("one\r\ntwo", "+three", "one\r\ntwo\r\nthree").await;
}

#[tokio::test]
async fn apply_patch_that_changes_nothing_says_so() {
  let project = project(&[("a.txt", "one\r\ntwo\r\n"), ("b.txt", "b\n")]).await;
  let answer = patch(
    &project,
    "*** Update File: a.txt\n one\n-two\n+two\n*** Add File: b.txt\n+b",
  )
  .await;
  assert_eq!(
    succeeds(answer),
    "`a.txt` already is as the patch wants it, and stays as it was.\n`b.txt` already is as the patch wants it, and \
     stays as it was."
  );
  assert_eq!(project.changes(), []);
}

// --- The format ---

#[tokio::test]
async fn apply_patch_forgives_the_form_like_codex() {
  let lines = "*** Begin Patch\n*** Update File: a.txt\n@@\n-one\n+1\n*** End Patch";
  let forms = [
    lines.replace('\n', "\r\n"),
    format!("\n\n{lines}\n\n"),
    format!("<<'EOF'\n{lines}\nEOF\n"),
    format!("<<EOF\n{lines}\nEOF"),
    lines
      .replace("*** Begin Patch", " *** Begin Patch ")
      .replace("*** End Patch", "  *** End Patch"),
    lines.replace("@@\n", ""),
    lines
      .replace("File: a.txt", "File:  a.txt  ")
      .replace("*** End Patch", "\n\n*** End Patch"),
    lines.replace("*** End Patch", "*** End of File\n\n*** End Patch"),
  ];
  for form in forms {
    let project = project(&[("a.txt", "zero\none\n")]).await;
    succeeds(whole(&project, &form).await);
    assert_eq!(project.on_disk("a.txt"), "zero\n1\n", "{form}");
  }
  // Blank lines between the parts, and one inside a piece whose space at the beginning is lost.
  let project = project(&[("a.txt", "one\n\ntwo\n"), ("b.txt", "b\n")]).await;
  let answer = patch(
    &project,
    "\n*** Add File: c.txt\n+c\n\n*** Update File: a.txt\n one\n\n-two\n+2\n\n*** Update File: b.txt\n+new\n\n*** Add \
     File: empty.txt",
  )
  .await;
  succeeds(answer);
  assert_eq!(project.on_disk("a.txt"), "one\n\n2\n");
  assert_eq!(project.on_disk("b.txt"), "b\nnew\n");
  assert_eq!(project.on_disk("c.txt"), "c\n");
  assert_eq!(project.on_disk("empty.txt"), "");
}

#[tokio::test]
async fn apply_patch_says_what_is_wrong_with_the_form() {
  let project = project(&[("a.txt", "one\n")]).await;
  for (text, because) in [
    ("", "has to begin with the line `*** Begin Patch`"),
    ("*** Update File: a.txt\n-one\n*** End Patch", "has to begin with"),
    // It may have been cut off.
    (
      "*** Begin Patch\n*** Update File: a.txt\n-one",
      "has to end with the line `*** End Patch`",
    ),
    ("*** Begin Patch", "has to end with"),
    ("*** Begin Patch\n*** End Patch", "names no file"),
  ] {
    refused(whole(&project, text).await, because);
  }
  let long = "x".repeat(100_000);
  for (lines, because) in [
    (
      "--- a.txt",
      "Line 2 of the patch, `--- a.txt`, is none of `*** Add File: <path>`",
    ),
    ("*** Add File: b.txt\n+one\n\ntwo", "Line 5 of the patch, `two`"),
    (
      "*** Update File:\n-one",
      "Line 2 of the patch, `*** Update File:`, names no file",
    ),
    (
      "*** Update File: a.txt\n*** Move to:\n-one",
      "Line 3 of the patch, `*** Move to:`, names no file",
    ),
    ("*** Update File: a.txt", "does not say what to change in `a.txt`"),
    (
      "*** Update File: a.txt\none",
      "Line 3 of the patch, `one`, begins neither with",
    ),
    ("*** Update File: a.txt\n@@\n@@", "Piece 1 for `a.txt` has no lines"),
    ("*** Update File: a.txt\n*** End of File", "comes behind no lines"),
    (
      "*** Update File: a.txt\n-one\n*** End of File\n+1",
      "comes behind `*** End of File`",
    ),
    (
      "*** End Patch\n*** Delete File: a.txt",
      "Line 2 of the patch, `*** End Patch`, ends the patch",
    ),
    (&long, "Line 2 of the patch, `xxx"),
  ] {
    let answer = patch(&project, lines).await;
    assert!(answer.text.len() < 600, "{}", answer.text);
    refused(answer, because);
  }
  refused(
    project.call("apply_patch", json!({"input": ""})).await,
    "unknown field `input`",
  );
  assert_eq!(project.changes(), []);
  assert_eq!(project.on_disk("a.txt"), "one\n");
}
