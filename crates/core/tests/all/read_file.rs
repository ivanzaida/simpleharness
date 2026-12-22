//! `read_file`: what the model reads.

use std::fs::{self, File};

use serde_json::json;

use crate::support::project::{Project, refused, succeeds};

mod made;
mod notebooks;
mod pdfs;
pub mod pictures;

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
async fn read_shows_utf_16_and_says_that_it_cannot_be_changed() {
  let project = Project::new();
  let text = "Größe: 5 €\r\n😀\r\n";
  let units = || "\u{feff}".encode_utf16().chain(text.encode_utf16());
  fs::write(
    project.path("little.txt"),
    units().flat_map(u16::to_le_bytes).collect::<Vec<_>>(),
  )
  .unwrap();
  fs::write(
    project.path("big.txt"),
    units().flat_map(u16::to_be_bytes).collect::<Vec<_>>(),
  )
  .unwrap();
  for path in ["little.txt", "big.txt"] {
    let said = succeeds(project.read(path).await);
    assert!(
      said.starts_with("1\tGröße: 5 €\n2\t😀\n\n[This file is UTF-16."),
      "{said}"
    );
    let line = project
      .call("read_file", json!({"path": path, "offset": 2, "limit": 1}))
      .await;
    assert!(succeeds(line).starts_with("2\t😀\n\n["));
    refused(
      project.edit(path, "5", "6").await,
      "is UTF-16. The file tools can show it but not change it.",
    );
  }

  // Half a character, and what is no text at all.
  fs::write(project.path("odd.txt"), b"\xff\xfea").unwrap();
  fs::write(project.path("half.txt"), b"\xff\xfe\x00\xd8a\0").unwrap();
  fs::write(project.path("data.bin"), b"\xfe\xff\0\0\0\0").unwrap();
  for path in ["odd.txt", "half.txt", "data.bin"] {
    refused(project.read(path).await, "is a binary file");
  }
}

#[tokio::test]
async fn read_refuses_pages_of_a_text() {
  let project = Project::with(&[("a.txt", "one\n")]);
  let pages = |path: &str, pages: &str| project.call("read_file", json!({"path": path, "pages": pages}));
  refused(pages("a.txt", "1").await, "`a.txt` has no pages");
  refused(pages("none.pdf", "1").await, "There is no file `none.pdf`");
  for wrong in ["", "0", "3-1", "1,2", "-3", "one", "1-2-3"] {
    refused(pages("a.txt", wrong).await, "such as `3`, `10-20` or `10-`");
  }
  let both = project
    .call("read_file", json!({"path": "a.txt", "pages": "1", "offset": 1}))
    .await;
  refused(both, "Give only what fits");
  refused(project.edit("a.txt", "one", "two").await, "You have not read `a.txt`");
}
