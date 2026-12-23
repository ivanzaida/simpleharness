//! `list_files`.

use std::fs::{self, File};
use std::os::windows::fs::{symlink_dir, symlink_file};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use simpleharness_core::tools::list_files::ListFiles;
use simpleharness_core::tools::path::plain;
use simpleharness_core::tools::search::Search;
use simpleharness_core::tools::write_file::WriteFile;

use crate::paths::raw_junction;
use crate::support::project::{Project, junction, refused, succeeds};
use crate::support::share::Share;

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

/// Projects with Next.js or SvelteKit have such folders, and a model asks for them by their names.
#[tokio::test]
async fn list_files_finds_a_folder_with_brackets_or_braces_in_its_name() {
  let files = [
    "app/[...all]/page.tsx",
    "app/[slug]/page.tsx",
    "app/s/page.tsx",
    "app/{a}/page.tsx",
  ];
  let project = project(&files);
  for (pattern, expected) in [
    ("app/[slug]/page.tsx", &files[1..3]),
    ("app/[slug]/*", &files[1..3]),
    ("[slug]", &files[1..2]),
    ("app/[...all]/page.tsx", &files[..1]),
    ("app/{a}/*", &files[3..]),
    ("!app/[slug]/*", &[files[0], files[3]]),
  ] {
    assert_eq!(
      found(&project, json!({"pattern": pattern})).await,
      expected,
      "{pattern}"
    );
  }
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

/// Each file is compared with every rule, and a file with rules can come from anybody.
#[tokio::test]
async fn list_files_and_search_take_no_more_rules_than_a_project_has() {
  const MOST: usize = 160 * 1024;
  let project = Project::with_tools(vec![Arc::new(ListFiles), Arc::new(Search)]);
  let write = |path: &str, text: &str| {
    let path = project.folder.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  };
  let look = async |path: &str| {
    let files = json!({"path": path, "pattern": "*.txt"});
    let lines = json!({"path": path, "pattern": "one"});
    let searched = succeeds(project.call("search", lines).await);
    [list(&project, files).await, searched]
  };
  // Two rules, with a comment or empty lines between them. How lines end does not matter.
  let rules = |between: &str| format!("\u{feff}first.txt\r\n#{between}\nlast.txt\n");
  let length = |text: &str| text.lines().map(str::len).sum::<usize>();
  let bytes = |bytes: usize| rules(&"#".repeat(bytes - length(&rules(""))));
  let lines = |lines: usize| rules(&"\r\n".repeat(lines - 3));
  let note = |path: &str| {
    format!(
      "\n[There are too many rules in these files, so not all of them count, and some of what git ignores is not left \
       out: `{path}`.]\n"
    )
  };

  for path in ["app/first.txt", "app/last.txt", "app/src/last.txt"] {
    write(path, "one\n");
  }
  for file in [".gitignore", ".git/info/exclude"] {
    for (text, is_cut) in [
      (bytes(MOST), false),
      (bytes(MOST + 1), true),
      (lines(5000), false),
      (lines(5001), true),
    ] {
      write(&format!("app/{file}"), &text);
      for path in [".", "src"] {
        for answer in look(path).await {
          assert!(!answer.contains("first.txt"), "{file}: {answer}");
          assert_eq!(answer.contains("last.txt"), is_cut, "{file}: {answer}");
          assert_eq!(answer.ends_with(&note(file)), is_cut, "{file}: {answer}");
          assert_eq!(answer.contains("too many rules"), is_cut, "{file}: {answer}");
        }
      }
    }
    fs::remove_file(project.path(file)).unwrap();
  }
  let all = list(&project, json!({"pattern": "*.txt", "include_ignored": true})).await;
  assert_eq!(all.lines().count(), 3, "{all}");

  // The longest one that we know of, Joplin's, has 2,405 lines and 129,044 bytes, and on Windows git writes one more for
  // each line. The last one that fits counts most.
  let names = (0..2403).map(|number| format!("{number:0>47}.txt")).collect::<Vec<_>>();
  let mut joplin = format!("*.txt\n{}\n", names.join("\n"));
  joplin += &format!("!{:*>1$}\n", "last.txt", 129_044 - joplin.len() - 2);
  assert_eq!((joplin.lines().count(), joplin.len()), (2405, 129_044));
  for text in [&joplin, &joplin.replace('\n', "\r\n")] {
    write("app/.gitignore", text);
    assert_eq!(
      found(&project, json!({"pattern": "*"})).await,
      [".gitignore", "last.txt", "src/last.txt"]
    );
  }
  // As regular expressions these took more memory than there was for them, and so did what is compared with the others: 12,000
  // paths took 40 GB.
  let wide = (0..4999).map(|number| format!("*[a-z]*{}{number}\n", "?".repeat(10)));
  for text in ["*?".repeat(60_000) + "\n", wide.collect()] {
    write("app/.gitignore", &format!("{text}first.txt\n"));
    for answer in look(".").await {
      assert!(!answer.contains("first.txt"), "{answer}");
      assert!(
        answer.contains("last.txt") && !answer.contains("too many rules"),
        "{answer}"
      );
    }
  }

  // Together they have room for six such files. Outside the project each is named whole.
  for number in 0..10 {
    write(&format!("other/{number}/last.txt"), "one\n");
    write(&format!("other/{number}/.gitignore"), &bytes(MOST));
  }
  let other = plain(&project.folder.path().join("other").canonicalize().unwrap());
  for answer in look(&other).await {
    let shown = (0..10).filter(|number| answer.contains(&format!(r"{other}\{number}\last.txt")));
    let shown: Vec<_> = shown.map(|number| format!(r"{other}\{number}\.gitignore")).collect();
    assert_eq!(shown.len(), 4, "{answer}");
    assert!(answer.ends_with(&note(&shown.join("`, `"))), "{answer}");
  }
}

/// Everything that looks through a folder, at the top and further down.
async fn look_everywhere(project: &Project) -> Vec<Vec<String>> {
  let mut found = Vec::new();
  for path in [".", "src"] {
    let all = json!({"path": path, "pattern": "*"});
    found.push(self::found(project, all).await);
    let all = json!({"path": path, "pattern": "one", "output_mode": "files_with_matches"});
    let mut searched = succeeds(project.call("search", all).await);
    searched.truncate(searched.find("\n\n").unwrap_or(searched.len()));
    found.push(searched.lines().map(str::to_owned).collect());
    list(project, json!({"path": path})).await;
  }
  found
}

/// A project can come from anybody, and Windows sends the person's sign-in to a server as soon as a path on it is opened.
#[tokio::test]
async fn list_files_and_search_do_not_look_at_a_share_that_a_git_file_names() {
  let project = Project::with_tools(vec![Arc::new(ListFiles), Arc::new(Search)]);
  for path in ["a.rs", "src/b.rs", "vendor/thing/c.rs"] {
    fs::create_dir_all(project.path(path).parent().unwrap()).unwrap();
    fs::write(project.path(path), "one\n").unwrap();
  }
  let mut share = Share::open().await;

  let own = project.folder.path().join("own");
  fs::create_dir(&own).unwrap();
  let own = plain(&own);
  let theirs = format!(r"{}\git", share.path);
  let slashes = theirs.replace('\\', "/");
  for git in [".git", "src/.git", "vendor/thing/.git"] {
    for (named, common) in [
      (&theirs, ""),
      (&slashes, ""),
      (&theirs.replacen(r"\\", r"\\?\UNC\", 1), ""),
      (&own, &*theirs),
      (&own, &*slashes),
    ] {
      fs::write(project.path(git), format!("gitdir: {named}\n")).unwrap();
      fs::write(format!(r"{own}\commondir"), format!("{common}\n")).unwrap();
      let all = look_everywhere(&project).await;
      let files = ["a.rs", "src/b.rs", "vendor/thing/c.rs"];
      assert_eq!(all, [&files[..], &files, &files[1..2], &files[1..2]], "{git} {named}");
      assert_eq!(share.came(), [""; 0], "{git} {named} {common}");
    }
    fs::remove_file(project.path(git)).unwrap();
  }
}

/// A symbolic link can bring one there as well. A junction cannot: Windows 11 follows none to a share.
#[tokio::test]
async fn list_files_and_search_do_not_follow_what_git_reads_to_a_share() {
  let project = Project::with_tools(vec![Arc::new(ListFiles), Arc::new(Search)]);
  fs::write(project.path("src/b.rs"), "one\n").unwrap();
  let mut share = Share::open().await;
  for folder in ["", "src/"] {
    for (link, target) in [
      (".gitignore", "ignore"),
      (".git", "git"),
      (".git/commondir", r"git\commondir"),
      (".git/info/exclude", r"git\info\exclude"),
    ] {
      let link = project.path(&format!("{folder}{link}"));
      fs::create_dir_all(link.parent().unwrap()).unwrap();
      let is_file = target != "git";
      let target = format!(r"{}\{target}", share.path);
      match if is_file {
        symlink_file(&target, &link)
      } else {
        symlink_dir(&target, &link)
      } {
        // ERROR_PRIVILEGE_NOT_HELD: only for administrators, or in developer mode.
        Err(error) if error.raw_os_error() == Some(1314) => {
          eprintln!("skipped: Windows does not let this account make symbolic links");
          return;
        }
        made => made.unwrap(),
      }
      look_everywhere(&project).await;
      assert_eq!(share.came(), [""; 0], "{}", link.display());
      if is_file {
        fs::remove_file(link)
      } else {
        fs::remove_dir(link)
      }
      .unwrap();
    }
  }
}

/// The same for every account, also for one that may not make symbolic links. Whoever only looks where this link leads
/// finds nothing there. Then `sub` would be no repository of its own, and the rules around it would count.
#[tokio::test]
async fn list_files_does_not_look_where_a_git_link_leads() {
  let project = project(&[".git/HEAD", "a.log", "sub/a.log"]);
  fs::write(project.path(".gitignore"), "*.log\n").unwrap();
  let link = project.path(r"sub\.git");
  raw_junction(link.to_str().unwrap(), r"\??\UNC\server.invalid\share");
  for path in [".", "sub"] {
    let logs = found(&project, json!({"path": path, "pattern": "*.log"})).await;
    assert_eq!(logs, ["sub/a.log"], "{path}");
  }
}

/// What a repository keeps to itself is in its own folder, wherever `.git` says that this is.
#[tokio::test]
async fn list_files_knows_what_is_ignored_in_a_worktree_and_in_a_submodule() {
  let project = project(&["a.rs", "local/b.rs", "src/local/c.rs", "sub/local/d.rs"]);
  let all = ["a.rs", "local/b.rs", "src/local/c.rs", "sub/local/d.rs"];
  let write = |path: &str, text: &str| {
    let path = project.folder.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  };
  let without = async || {
    let found = found(&project, json!({"pattern": "*.rs"})).await;
    let left: Vec<_> = all
      .into_iter()
      .filter(|file| !found.iter().any(|it| it == file))
      .collect();
    left
  };
  // A worktree, as git writes it, also with `--relative-paths`.
  write("main/.git/info/exclude", "local/\n");
  write("main/.git/worktrees/app/commondir", "../..\n");
  // A submodule. Its folder is the repository's own.
  write("main/.git/modules/app/info/exclude", "local/\n");
  let main = plain(&project.folder.path().join("main").canonicalize().unwrap());
  let main = main.replace('\\', "/");
  let whole = format!("gitdir: {main}/.git/worktrees/app\n");
  for (git, counts) in [
    (&*whole, true),
    ("gitdir: ../main/.git/worktrees/app\r\n", true),
    ("gitdir: ../main/.git/modules/app", true),
    ("gitdir: ../main/.git", true),
    ("gitdir: ../none", false),
    ("gitdir: NUL", false),
    ("gitdir:", false),
    (&*format!("{main}/.git"), false),
    ("", false),
  ] {
    write("app/.git", git);
    let expected = if counts { &all[1..] } else { &[] };
    assert_eq!(without().await, expected, "{git:?}");
    // From further down it is the same repository.
    let below = found(&project, json!({"path": "src", "pattern": "*.rs"})).await;
    assert_eq!(
      below.is_empty() || below[0].starts_with("No file"),
      counts,
      "{git:?}: {below:?}"
    );
  }
  write("main/.git/worktrees/app/commondir", &format!("{main}/.git\n"));
  write("app/.git", &whole);
  assert_eq!(without().await, all[1..]);

  // Also in a repository further down, for what is in there.
  fs::remove_file(project.path(".git")).unwrap();
  write("app/sub/.git", "gitdir: ../../main/.git/worktrees/app");
  assert_eq!(without().await, all[3..]);
  fs::remove_file(project.path("sub/.git")).unwrap();
  junction(&project.path(r"sub\.git"), &project.folder.path().join(r"main\.git"));
  assert_eq!(without().await, all[3..]);
}

/// Each repository has a say only in what is its own.
#[tokio::test]
async fn list_files_leaves_a_repository_inside_another_one_to_itself() {
  let project = project(&[
    "a.log",
    "sub/a.log",
    "sub/b.log",
    "sub/deep/a.log",
    ".git/HEAD",
    "sub/.git/HEAD",
  ]);
  fs::write(project.path(".gitignore"), "*.log\n").unwrap();
  fs::write(project.path("sub/.gitignore"), "/b.log\n").unwrap();
  let logs = async |path: &str| found(&project, json!({"path": path, "pattern": "*.log"})).await;
  assert_eq!(logs(".").await, ["sub/a.log", "sub/deep/a.log"]);
  assert_eq!(logs("sub").await, ["sub/a.log", "sub/deep/a.log"]);
  assert_eq!(logs("sub/deep").await, ["sub/deep/a.log"]);
  fs::remove_dir_all(project.path("sub/.git")).unwrap();
  assert!(logs(".").await[0].starts_with("No file matches."));
  assert!(logs("sub/deep").await[0].starts_with("No file matches."));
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

/// Far below that, one such call ended the whole runner.
#[tokio::test]
async fn list_files_and_search_go_as_deep_as_a_path_can_lead() {
  let project = Project::with_tools(vec![Arc::new(ListFiles), Arc::new(Search), Arc::new(WriteFile)]);
  let root = project.path("").canonicalize().unwrap();
  // All but the drive and the root of it, and one level is for the file.
  let folder = vec!["d"; 999 - (root.components().count() - 2)].join("/");
  let last = format!("{folder}/b.txt");
  succeeds(
    project
      .call("write_file", json!({"path": last, "content": "hello\n"}))
      .await,
  );
  add(
    &project,
    &[&format!("{folder}/d/deeper.txt"), &format!("{folder}/d/d/deeper.txt")],
  );

  let note = "[Not looked into: folders 1000 levels below the drive.";
  for include_ignored in [false, true] {
    let arguments = json!({"pattern": "*.txt", "include_ignored": include_ignored});
    let files = list(&project, arguments).await;
    assert!(files.starts_with(&format!("{last}\n\n{note}")), "{files}");
    let arguments = json!({"pattern": "hello|^$", "include_ignored": include_ignored});
    let lines = succeeds(project.call("search", arguments).await);
    assert!(lines.starts_with(&format!("{last}\n1:hello\n\n{note}")), "{lines}");
  }
  // It names all that is asked for, so there is nothing to note.
  assert_eq!(list(&project, json!({"path": folder})).await, "d/\nb.txt\n");
  assert_eq!(list(&project, json!({})).await, "d/\nsrc/\n");
  let end = list(&project, json!({"path": format!("{folder}/d")})).await;
  assert!(end.contains(note), "{end}");
  let too_deep = format!("{folder}/d/d");
  refused(
    project.call("list_files", json!({"path": too_deep})).await,
    "leads too deep",
  );
  let arguments = json!({"path": too_deep, "pattern": "hello"});
  refused(project.call("search", arguments).await, "leads too deep");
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
