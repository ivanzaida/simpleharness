//! `search`.

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use serde_json::{Value, json};
use simpleharness_core::tools::search::Search;
use simpleharness_core::tools::{EditFile, ReadFile};

use crate::support::project::{Project, junction, refused, succeeds};

fn project(files: &[(&str, &str)]) -> Project {
  let project = Project::with_tools(vec![Arc::new(Search), Arc::new(ReadFile), Arc::new(EditFile)]);
  for (path, contents) in files {
    let path = project.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
  }
  project
}

async fn search(project: &Project, arguments: Value) -> String {
  succeeds(project.call("search", arguments).await)
}

#[tokio::test]
async fn search_shows_lines_files_or_counts() {
  let project = project(&[
    ("b.rs", "fn one() {\n  two();\n}\n\nfn three() {}\n"),
    ("src/a.rs", "// Fn\nfn one() {}\n"),
    ("src/a.txt", "fn\n"),
    ("none.rs", "nothing\n"),
  ]);
  let functions = r"^fn (\w+)";
  assert_eq!(
    search(&project, json!({"pattern": functions})).await,
    "b.rs\n1:fn one() {\n5:fn three() {}\n\nsrc/a.rs\n2:fn one() {}\n"
  );
  assert_eq!(
    search(
      &project,
      json!({"pattern": functions, "output_mode": "files_with_matches"})
    )
    .await,
    "b.rs\nsrc/a.rs\n"
  );
  assert_eq!(
    search(&project, json!({"pattern": "fn", "output_mode": "count"})).await,
    "b.rs:2\nsrc/a.rs:1\nsrc/a.txt:1\n\n[4 matching lines in 3 files.]\n"
  );

  let narrower = json!({"pattern": "FN", "ignore_case": true, "path": "src", "glob": "*.rs"});
  assert_eq!(search(&project, narrower).await, "src/a.rs\n1:// Fn\n2:fn one() {}\n");
  assert_eq!(
    search(&project, json!({"pattern": "fn", "path": "src/a.txt", "glob": "*.rs"})).await,
    "src/a.txt\n1:fn\n"
  );
  let none = search(&project, json!({"pattern": "four"})).await;
  assert!(none.starts_with("Nothing in `.` matches."), "{none}");
}

/// Projects with Next.js or SvelteKit have such folders.
#[tokio::test]
async fn search_looks_into_a_folder_with_brackets_or_braces_in_its_name() {
  let files = [
    "app/[...all]/page.tsx",
    "app/[slug]/page.tsx",
    "app/s/page.tsx",
    "app/{a}/page.tsx",
  ];
  let project = project(&files.map(|path| (path, "one\n")));
  for (glob, expected) in [
    ("app/[slug]/page.tsx", &files[1..3]),
    ("[slug]", &files[1..2]),
    ("app/[...all]/*", &files[..1]),
    ("**/{a}/**", &files[3..]),
    ("!app/[slug]/*", &[files[0], files[3]]),
  ] {
    let arguments = json!({"pattern": "one", "glob": glob, "output_mode": "files_with_matches"});
    let found = search(&project, arguments).await;
    assert_eq!(found.lines().collect::<Vec<_>>(), expected, "{glob}");
  }
}

#[tokio::test]
async fn search_shows_the_lines_around() {
  let project = project(&[("a.txt", "1\n2\nx\n4\n5\n6\n7\nx\n9\n")]);
  assert_eq!(
    search(&project, json!({"pattern": "x", "context": 1})).await,
    "a.txt\n2-2\n3:x\n4-4\n--\n7-7\n8:x\n9-9\n"
  );
  assert_eq!(
    search(&project, json!({"pattern": "x", "before": 2, "after": 0, "context": 9})).await,
    "a.txt\n1-1\n2-2\n3:x\n--\n6-6\n7-7\n8:x\n"
  );
}

#[tokio::test]
async fn search_goes_over_lines_when_asked() {
  let project = project(&[
    ("unix.rs", "fn a(\n  b: u8,\n) {}\nfn c() {}\n"),
    ("windows.rs", "fn a(\r\n  b: u8,\r\n) {}\r\nfn c() {}\r\n"),
  ]);
  let utf16: Vec<u8> = "\u{feff}fn a(\r\n  b: u8,\r\n) {}\r\nfn c() {}\r\n"
    .encode_utf16()
    .flat_map(u16::to_le_bytes)
    .collect();
  fs::write(project.path("utf16.rs"), utf16).unwrap();
  let shown = "1:fn a(\n2:  b: u8,\n3:) {}\n";
  assert_eq!(
    search(&project, json!({"pattern": r"a\(\n.*?\) \{", "multiline": true})).await,
    format!("unix.rs\n{shown}\nutf16.rs\n{shown}\nwindows.rs\n{shown}")
  );
  let without = project.call("search", json!({"pattern": r"a\(\n"})).await;
  refused(without, "unless `multiline` is true");
}

#[tokio::test]
async fn search_knows_the_ends_of_lines_and_the_marks_of_windows() {
  let project = project(&[("a.cs", "\u{feff}using A;\r\nusing B;\r\n")]);
  let utf16: Vec<u8> = "\u{feff}using Ä;\r\n"
    .encode_utf16()
    .flat_map(u16::to_le_bytes)
    .collect();
  fs::write(project.path("b.cs"), utf16).unwrap();
  fs::write(project.path("latin.cs"), b"using \xc4;\r\n").unwrap();
  assert_eq!(
    search(&project, json!({"pattern": "^using .;$"})).await,
    "a.cs\n1:using A;\n2:using B;\n\nb.cs\n1:using Ä;\n"
  );
  assert_eq!(
    search(&project, json!({"pattern": "^using", "path": "latin.cs"})).await,
    "latin.cs\n1:using \u{fffd};\n"
  );
}

#[tokio::test]
async fn search_leaves_out_what_is_not_meant() {
  let project = project(&[
    (".gitignore", "target/\n"),
    (".github/a.yml", "x\n"),
    (".git/config", "x\n"),
    ("target/a.rs", "x\n"),
    ("early.bin", "\0x\n"),
    ("late.bin", &format!("x\n{}\0", "a\n".repeat(100_000))),
  ]);
  let outside = project.folder.path().join("outside");
  fs::create_dir(&outside).unwrap();
  fs::write(outside.join("a.txt"), "x\n").unwrap();
  junction(&project.path("out"), &outside);

  assert_eq!(search(&project, json!({"pattern": "x"})).await, ".github/a.yml\n1:x\n");
  assert_eq!(
    search(&project, json!({"pattern": "x", "multiline": true})).await,
    ".github/a.yml\n1:x\n"
  );
  assert_eq!(
    search(&project, json!({"pattern": "x", "include_ignored": true})).await,
    ".github/a.yml\n1:x\n\ntarget/a.rs\n1:x\n"
  );
  let binary = search(&project, json!({"pattern": "x", "path": "early.bin"})).await;
  assert!(binary.ends_with("\n[Not searched: 1 binary file.]\n"), "{binary}");
}

#[tokio::test]
async fn search_over_lines_skips_a_large_binary_file() {
  let project = project(&[
    ("late.bin", &"x\n".repeat(50_000)),
    ("large.txt", &"x\n".repeat(17 << 20)),
  ]);
  // What is added to a file like this is zeros.
  for path in ["zeros.bin", "late.bin"] {
    let file = File::options()
      .create(true)
      .truncate(false)
      .write(true)
      .open(project.path(path))
      .unwrap();
    file.set_len(40 << 20).unwrap();
  }
  let found = search(&project, json!({"pattern": "x", "multiline": true})).await;
  assert!(found.contains("[Not searched: 2 binary files.]\n"), "{found}");
  assert!(
    found.ends_with("[Could not be searched: `large.txt` (it has more than 32 MB, too much for `multiline`).]\n"),
    "{found}"
  );
}

#[tokio::test]
async fn search_never_shows_keys() {
  let project = project(&[
    (".env", "KEY=secret\n"),
    ("web/.env.local", "KEY=secret\n"),
    ("web/server.pem", "KEY=secret\n"),
    (".env.example", "KEY=\n"),
  ]);
  let note = "[Not searched, for they are likely to hold keys; `read_file` shows one if the user allows it: `.env`, \
              `web/.env.local`, `web/server.pem`.]\n";
  assert_eq!(
    search(&project, json!({"pattern": "KEY"})).await,
    format!(".env.example\n1:KEY=\n\n{note}")
  );
  for mode in ["content", "files_with_matches", "count"] {
    let none = search(&project, json!({"pattern": "secret", "output_mode": mode})).await;
    assert!(none.starts_with("Nothing in `.` matches."), "{none}");
    assert!(none.ends_with(note), "{none}");
  }
  let one = project
    .call("search", json!({"pattern": "KEY", "path": "web/.ENV.local"}))
    .await;
  refused(one, "`web/.env.local` is likely to hold keys");
}

#[tokio::test]
async fn search_does_not_count_as_reading() {
  let project = project(&[("a.txt", "one\n")]);
  search(&project, json!({"pattern": "one"})).await;
  refused(project.edit("a.txt", "one", "two").await, "You have not read `a.txt`");
}

#[tokio::test]
async fn search_cuts_long_lines_and_long_answers() {
  let long = format!("{}needle{}", "ä".repeat(300_000), "z".repeat(400_000));
  let project = project(&[
    ("long.js", &format!("{long}\n")),
    ("many/a.txt", &"many of them\n".repeat(5000)),
    ("many/b.txt", "many of them\n"),
  ]);
  let line = search(&project, json!({"pattern": "needle"})).await;
  assert!(line.starts_with("long.js\n1:...ä"), "{line}");
  assert!(line.contains("äneedlez"), "{line}");
  assert!(line.ends_with("z... [cut: this line has 1000006 bytes]\n"), "{line}");
  assert!(line.len() < 600, "{}", line.len());

  let lines = search(&project, json!({"pattern": "many"})).await;
  assert!(lines.starts_with("many/a.txt\n1:many of them\n2:"), "{lines}");
  assert!(
    lines.contains("many of them\n\n[Cut here: there are 5001 matching lines in 2 files. Narrow it with"),
    "{lines}"
  );
  assert!((20_000..21_000).contains(&lines.len()), "{}", lines.len());
  assert_eq!(
    search(&project, json!({"pattern": "many", "output_mode": "count"})).await,
    "many/a.txt:5000\nmany/b.txt:1\n\n[5001 matching lines in 2 files.]\n"
  );
}

#[tokio::test]
async fn search_gives_the_first_files_however_many_there_are() {
  let project = project(&[]);
  for number in 0..1000 {
    fs::write(project.path(&format!("src/{number:04}-{}", "x".repeat(40))), "x\n").unwrap();
  }
  let files = search(&project, json!({"pattern": "x", "output_mode": "files_with_matches"})).await;
  let (shown, note) = files.split_once("\n\n").unwrap();
  let shown: Vec<_> = shown.lines().collect();
  assert!((300..500).contains(&shown.len()), "{}", shown.len());
  for (number, path) in shown.iter().enumerate() {
    assert!(path.starts_with(&format!("src/{number:04}-")), "{number}: {path}");
  }
  assert!(
    note.starts_with("[Cut here: there are 1000 files with a match."),
    "{note}"
  );
}

#[tokio::test]
async fn search_goes_on_while_others_work_with_the_files() {
  let project = project(&[("a.txt", "x\n"), ("locked.txt", "x\n")]);
  let locked = File::options()
    .read(true)
    .share_mode(0)
    .open(project.path("locked.txt"))
    .unwrap();
  let found = search(&project, json!({"pattern": "x"})).await;
  assert!(
    found.starts_with("a.txt\n1:x\n\n[Could not be searched: `locked.txt` ("),
    "{found}"
  );
  drop(locked);

  let over = Arc::new(AtomicBool::new(false));
  let busy = {
    let (over, folder) = (over.clone(), project.path("src/busy"));
    thread::spawn(move || {
      while !over.load(Ordering::SeqCst) {
        // While the search has one of them open, Windows may refuse any of this. The next round tries again.
        let _ = fs::create_dir(&folder);
        for number in 0..20 {
          let _ = fs::write(folder.join(number.to_string()), "x\n");
        }
        let _ = fs::remove_dir_all(&folder);
      }
    })
  };
  for _ in 0..30 {
    let found = search(&project, json!({"pattern": "x"})).await;
    assert!(found.starts_with("a.txt\n1:x\n\nlocked.txt\n1:x\n"), "{found}");
  }
  over.store(true, Ordering::SeqCst);
  busy.join().unwrap();
}

#[tokio::test]
async fn search_refuses_what_it_cannot_search() {
  let project = project(&[("a.txt", "x\n"), (".git/config", "x\n")]);
  let call = |arguments: Value| project.call("search", arguments);
  refused(call(json!({"pattern": "a("})).await, "unclosed group");
  refused(call(json!({"pattern": "(?=a)"})).await, "look-around");
  let long = call(json!({"pattern": format!("{}(", "a".repeat(5000))})).await;
  assert!(long.text.len() < 1000, "{}", long.text);
  refused(long, "unclosed group");
  refused(
    call(json!({"pattern": r"(\w{1000}){1000}"})).await,
    "exceeds size limit",
  );
  // As long as this one was, it took all the memory of a computer before anybody could refuse it.
  let longest = call(json!({"pattern": r"\w".repeat(4000)})).await;
  refused(longest, "exceeds size limit");
  for (argument, long) in [("pattern", r"\w".repeat(1 << 20)), ("glob", "a".repeat(8001))] {
    let mut arguments = json!({"pattern": "a"});
    arguments[argument] = long.into();
    let long = call(arguments).await;
    assert!(long.text.len() < 250, "{}", long.text);
    refused(long, "at most 8000 are possible");
  }
  refused(
    call(json!({"pattern": "a", "path": "none"})).await,
    "There is no `none`",
  );
  refused(
    call(json!({"pattern": "a", "path": ".git/config"})).await,
    "belongs to git",
  );
  refused(
    call(json!({"pattern": "a", "glob": "C:/a/*"})).await,
    "Give the folder as `path`",
  );
  refused(
    call(json!({"pattern": "a", "output_mode": "lines"})).await,
    "`output_mode` has to be one of `content`, `files_with_matches`, `count`.",
  );
  refused(
    call(json!({"pattern": "a", "head_limit": 5})).await,
    "unknown field `head_limit`",
  );
  refused(call(json!({"path": "a.txt"})).await, "missing field `pattern`");
}
