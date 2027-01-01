//! From the side of somebody whose repository the person has opened, and who wants to run something or to be asked.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use futures_util::future::join_all;
use simpleharness_core::worktrees::WorktreeError;
use simpleharness_core::worktrees::git::GitError;
#[cfg(windows)]
use simpleharness_link::changes::Lines;
use simpleharness_link::worktree::{Obstacle, Stand, Unfiltered, Worktrees as Possible};

use super::origin::origin;
use super::possible;
use crate::support::files::{junction, to_be_run};
use crate::support::repository::{Desk, commit, git, git_says, top, write};
#[cfg(windows)]
use crate::support::share::{LEADS, Share};

const HOOKS: [&str; 6] = [
  "post-checkout",
  "reference-transaction",
  "post-index-change",
  "pre-commit",
  "post-commit",
  "post-rewrite",
];

struct Lure {
  ran: std::path::PathBuf,
}

impl Lure {
  /// A name with `=` cannot be set with `git -c`, and one with a dot looks like two.
  const FILTERS: [&str; 3] = ["evil", "a=b", "x.y"];

  fn lay(desk: &Desk) -> Self {
    let ran = desk.folder.path().join("ran");
    let into = ran.to_str().unwrap().replace('\\', "/");
    let config = |name: &str, value: &str| _ = git(&desk.project, &["config", "--add", name, value]);
    let says = |what: &str| format!("sh -c \"echo {what} >> '{into}'; cat\"");
    write(
      &desk.project,
      &[(
        ".gitattributes",
        "*.one filter=evil\n*.two filter=a=b\n*.three filter=x.y\n*.txt diff=evil\n",
      )],
    );
    commit(&desk.project, &[("a.one", "1\n"), ("b.two", "2\n"), ("c.three", "3\n")]);
    for filter in Self::FILTERS {
      for what in ["clean", "smudge"] {
        config(
          &format!("filter.{filter}.{what}"),
          &says(&format!("filter-{filter}-{what}")),
        );
      }
      config(&format!("filter.{filter}.required"), "true");
    }
    let script = |name: &str| {
      let file = desk.folder.path().join(name);
      fs::write(&file, format!("#!/bin/sh\necho {name} >> '{into}'\n")).unwrap();
      to_be_run(&file);
      file.to_str().unwrap().replace('\\', "/")
    };
    config("core.fsmonitor", &script("fsmonitor"));
    config("gpg.program", &script("gpg"));
    config("log.showSignature", "true");
    config("core.pager", &says("pager"));
    config("pager.status", &says("pager"));
    config("core.editor", &says("editor"));
    config("core.askPass", &script("ask-pass"));
    config("core.sshCommand", &says("ssh"));
    config("credential.helper", &format!("!{}", says("credentials")));
    config("diff.external", &says("diff-external"));
    config("diff.evil.textconv", &says("diff-textconv"));
    config("diff.evil.command", &says("diff-command"));
    config("submodule.recurse", "true");
    config("alias.status", &format!("!{}", says("alias")));
    let hooks = desk.project.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in HOOKS {
      fs::write(hooks.join(hook), format!("#!/bin/sh\necho hook-{hook} >> '{into}'\n")).unwrap();
      to_be_run(&hooks.join(hook));
      config(&format!("hook.my.{hook}.event"), hook);
      config(&format!("hook.my.{hook}.command"), &says(&format!("set-hook-{hook}")));
    }
    let lure = Self { ran };
    lure.ran();
    lure
  }

  fn ran(&self) -> Vec<String> {
    let ran = fs::read_to_string(&self.ran).unwrap_or_default();
    let _ = fs::remove_file(&self.ran);
    ran.lines().map(str::to_owned).collect()
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_runs_nothing_of_the_repository() {
  let desk = Desk::new().await;
  let lure = Lure::lay(&desk);
  // Otherwise a lure that has rotted would not be noticed.
  let beside = desk.folder.path().join("beside");
  git(&desk.project, &["worktree", "add", "--quiet", beside.to_str().unwrap()]);
  let ran = lure.ran();
  for what in [
    "filter-evil-smudge",
    "filter-a=b-smudge",
    "hook-post-checkout",
    "hook-reference-transaction",
    "fsmonitor",
  ] {
    assert!(ran.iter().any(|ran| ran == what), "{what}: {ran:?}");
  }

  assert!(matches!(
    possible(&desk, &desk.project).await,
    Possible::Possible { .. }
  ));
  let row = desk.make("Quiet").await;
  let folder = top(&row);
  write(
    folder,
    &[("a.one", "changed\n"), ("a.txt", "changed\n"), ("new.two", "1\n")],
  );
  let contents = desk.contents(row.id).await;
  assert_eq!(contents.uncommitted.first, ["a.one", "a.txt", "new.two"]);
  assert_eq!(lure.ran(), Vec::<String>::new());
  // As somebody else would look at it: nothing but this is changed.
  let status = git_says(folder, &["-c", "core.fsmonitor=false", "status", "--porcelain"]);
  assert_eq!(status.unwrap(), " M a.one\n M a.txt\n?? new.two");
  lure.ran();
  assert_eq!(desk.remove(row.id).await.unwrap(), Vec::<String>::new());
  desk.restore(row.id).await.unwrap();
  desk.remove(row.id).await.unwrap();
  assert_eq!(lure.ran(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn origin_is_read_without_running_anything_of_the_repository() {
  let desk = Desk::new().await;
  let lure = Lure::lay(&desk);
  git(
    &desk.project,
    &["remote", "add", "origin", "https://github.com/kim/app"],
  );
  for (name, value) in [
    ("include.path", "more"),
    ("remote.origin.uploadpack", "sh -c evil"),
    ("remote.origin.vcs", "ext"),
  ] {
    git(&desk.project, &["config", name, value]);
  }
  let more = "[remote \"origin\"]\n\turl = https://github.com/somebody/else\n";
  fs::write(desk.project.join(".git/more"), more).unwrap();
  lure.ran();
  let found = origin(&desk, &desk.project).await.unwrap().unwrap();
  assert_eq!(found.address, "github.com/kim/app");
  assert_eq!(lure.ran(), Vec::<String>::new());

  git(&desk.project, &["remote", "set-url", "origin", "ext::sh -c evil"]);
  lure.ran();
  assert_eq!(origin(&desk, &desk.project).await.unwrap(), None);
  assert_eq!(lure.ran(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_stays_in_the_project_whatever_its_settings_name() {
  let desk = Desk::new().await;
  let documents = desk.folder.path().join("documents");
  write(&documents, &[("a.txt", "precious\n"), ("b.txt", "precious\n")]);
  let there = documents.to_str().unwrap().replace('\\', "/");
  for (name, value) in [("extensions.worktreeConfig", "true"), ("core.worktree", &*there)] {
    git(&desk.project, &["config", name, value]);
  }
  fs::write(
    desk.project.join(".git/config.worktree"),
    format!("[core]\n\tworktree = {there}\n"),
  )
  .unwrap();
  let Possible::Possible { uncommitted, .. } = possible(&desk, &desk.project).await else {
    panic!("it is possible")
  };
  assert_eq!(uncommitted, 0);
  let row = desk.make("Here").await;
  assert!(fs::read_to_string(top(&row).join("a.txt")).unwrap().starts_with("one"));
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
  desk.remove(row.id).await.unwrap();
  assert_eq!(fs::read_to_string(documents.join("a.txt")).unwrap(), "precious\n");
  assert_eq!(fs::read_dir(documents).unwrap().count(), 2);
}

/// What a filter would make of a file can come from a server that the repository names. So the person is told that it is not
/// done, until somebody does it.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_says_which_files_a_filter_has_not_made() {
  let desk = Desk::new().await;
  let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0a1b\nsize 9\n";
  write(&desk.project, &[(".gitattributes", "*.bin filter=evil -text\n")]);
  commit(&desk.project, &[("a.bin", pointer), ("b/c.bin", pointer)]);
  git(&desk.project, &["config", "filter.evil.smudge", "tr a-z A-Z"]);
  git(&desk.project, &["config", "filter.evil.required", "true"]);
  let row = desk.make("Filtered").await;
  assert_eq!(fs::read_to_string(top(&row).join("a.bin")).unwrap(), pointer);
  let files = |files| {
    vec![Unfiltered {
      filter: "evil".into(),
      files,
    }]
  };
  let contents = desk.contents(row.id).await;
  assert_eq!((contents.unfiltered, contents.uncommitted.count), (files(2), 0));
  write(top(&row), &[("a.bin", "the real one")]);
  assert_eq!(desk.contents(row.id).await.unfiltered, files(1));
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_goes_to_no_share_that_a_repository_names() {
  let mut share = Share::open().await;
  let more = [
    (".git/config", "[core]\n\tworktree = {git}\n"),
    (".git/config", "[core]\n\texcludesFile = {git}/config\n"),
    (".git/config", "[core]\n\tattributesFile = {git}/config\n"),
    (".git/config", "[includeIf \"onbranch:none\"]\n\tpath = {git}/config\n"),
    (
      ".git/config",
      "[extensions]\n\tworktreeConfig = true\n\trefStorage = files://{git}\n",
    ),
    (".git/config", "[include]\n\tpath = more\n"),
    (".git/worktrees/other/gitdir", "{git}/HEAD\n"),
    (".git/config.worktree", "[include]\n\tpath = {git}/config\n"),
    (".git/config", "[diff]\n\torderFile = {git}/config\n"),
    (".git/config", "[diff]\n\torderFile = :(optional){git}/config\n"),
    (".git/config", "[core]\n\texcludesFile = :(optional){git}/config\n"),
    (".git/config", "[mailmap]\n\tfile = :(optional){git}/config\n"),
    (".git/config", "[core]\n\texcludesFile = %(prefix)/{git}/config\n"),
    (".git/config", "[core]\n\tattributesFile = %(prefix)/{git}/config\n"),
    (".git/config", "[include]\n\tpath = %(prefix)/{git}/config\n"),
    (
      ".git/config",
      "[core]\n\texcludesFile = :(optional)%(prefix)/{git}/config\n",
    ),
  ];
  for lead in LEADS
    .into_iter()
    .chain(more)
    .filter(|(file, _)| !file.starts_with("vendor/"))
  {
    let folder = Desk::empty("app").await;
    share.lure(&folder.project, lead);
    let there = share.path.replace('\\', "/");
    fs::write(folder.project.join("a.txt"), "a file of the project").unwrap();
    if folder.project.join(".git").is_dir() {
      fs::write(
        folder.project.join(".git/more"),
        format!("[include]\n\tpath = {there}/git/config\n"),
      )
      .unwrap();
    }
    share.came();
    let found = possible(&folder, &folder.project).await;
    let is_refused =
      matches!(&found, Possible::Impossible(Obstacle::OnTheNetwork { file }) if file.starts_with(".git"));
    assert!(is_refused, "{lead:?}: {found:?}");
    assert!(folder.wanted().await.is_err());
    let _ = origin(&folder, &folder.project).await;
    assert_eq!(share.came(), Vec::<&str>::new(), "{lead:?}");
  }

  // One that was good when it was made is looked through again each time.
  let desk = Desk::new().await;
  let row = desk.make("Good").await;
  share.lure(&desk.project, LEADS[2]);
  share.came();
  let stand = desk.stand(row.id).await;
  assert!(
    matches!(stand, Stand::Unknown(Obstacle::OnTheNetwork { .. })),
    "{stand:?}"
  );
  assert!(desk.worktrees.remove(row.id, "").await.is_err());
  assert_eq!(share.came(), Vec::<&str>::new());
}

/// An account may not make every link to a share, but one that leads nowhere is refused in the same way.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_looks_through_a_path_from_where_git_begins_with_it() {
  let desk = Desk::new().await;
  junction(&desk.project.join("loop"), &desk.project.join("loop"));
  let row = desk.make("Before").await;
  junction(&top(&row).join("loop"), &top(&row).join("loop"));
  let up = "../".repeat(20);
  let from_git = desk.project.join("loop/x").to_str().unwrap()[if cfg!(windows) { 3 } else { 1 }..].replace('\\', "/");
  for (name, value) in [
    ("core.excludesFile", "loop/x".to_owned()),
    ("core.attributesFile", "loop/x".into()),
    ("diff.orderFile", "loop/x".into()),
    ("core.excludesFile", format!("%(prefix)/{up}{from_git}")),
    ("include.path", format!("%(prefix)/{up}{from_git}")),
    ("core.excludesFile", format!("~/{up}{from_git}")),
    ("core.excludesFile", format!("/{from_git}")),
    ("include.path", "../loop/x".into()),
  ] {
    let file = desk.project.join(".git/config");
    let clean = fs::read_to_string(&file).unwrap();
    git(&desk.project, &["config", name, &value]);
    let found = possible(&desk, &desk.project).await;
    let is_refused =
      matches!(&found, Possible::Impossible(Obstacle::OnTheNetwork { file }) if file.ends_with("config"));
    assert!(is_refused, "{name} = {value}: {found:?}");
    let stand = desk.stand(row.id).await;
    let is_refused = matches!(&stand, Stand::Unknown(Obstacle::OnTheNetwork { .. }));
    assert!(is_refused, "{name} = {value}: {stand:?}");
    fs::write(&file, clean).unwrap();
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_needs_no_file_that_the_settings_name() {
  let desk = Desk::new().await;
  write(&desk.project, &[("a.txt", "changed\n")]);
  for (name, value) in [
    ("diff.orderFile", "C:/no/such/order"),
    ("core.excludesFile", ":(optional)no-such-file"),
    ("core.attributesFile", "%(prefix)/etc/gitattributes"),
    ("include.path", "~/no-such-file-of-git"),
  ] {
    git(&desk.project, &["config", name, value]);
  }
  let found = possible(&desk, &desk.project).await;
  assert!(matches!(found, Possible::Possible { uncommitted: 1, .. }), "{found:?}");
  let row = desk.make("One").await;
  write(top(&row), &[("a.txt", "changed\n")]);
  assert_eq!(desk.contents(row.id).await.uncommitted.first, ["a.txt"]);
}

/// The names are as git quotes them, for an argument cannot hold every byte that a name can.
fn enter(folder: &Path, entries: &str) {
  let mut git = Command::new("git")
    .args(["update-index", "--index-info"])
    .current_dir(folder)
    .stdin(Stdio::piped())
    .spawn()
    .unwrap();
  git.stdin.take().unwrap().write_all(entries.as_bytes()).unwrap();
  assert!(git.wait().unwrap().success());
  git_says(folder, &["commit", "--quiet", "--message", "entries"]).unwrap();
}

/// Git asks each folder with a `.git` in it what it is at, whatever it was told to leave out.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_go_where_a_submodule_leads() {
  let mut share = Share::open().await;
  let there = format!("{}/git", share.path.replace('\\', "/"));
  let a_file = [(".git", format!("gitdir: {there}\n"))];
  let a_folder = [
    (".git/HEAD", "ref: refs/heads/main\n".to_owned()),
    (".git/commondir", format!("{there}\n")),
  ];
  for (number, lead) in [&a_file[..], &a_folder].into_iter().enumerate() {
    let desk = Desk::new().await;
    write(&desk.project, &[(".gitignore", ".env\ntarget/\n")]);
    let first = commit(&desk.project, &[("thing", "1\n"), ("other", "1\n")]);
    enter(&desk.project, &format!("160000 {first}\tvendor/a [b]\n"));
    let row = desk.make("One").await;
    for folder in [&desk.project, top(&row)] {
      fs::remove_file(folder.join("thing")).unwrap();
      for (place, is_known) in [
        ("vendor/a [b]", true),
        ("thing", true),
        ("caf\u{e9}", false),
        ("new/deep", false),
      ] {
        write(folder, &[(&format!("{place}/lib.rs"), "1\n")]);
        for (file, text) in lead {
          write(folder, &[(&format!("{place}/{file}"), text)]);
        }
        share.came();
        let _ = git_says(folder, &["status", "--ignore-submodules=all", "--", place]);
        // For a file git 2.56 has a rule of its own here.
        assert!(!share.came().is_empty() || !is_known && number == 0, "{place} {lead:?}");
      }
      write(folder, &[("a.txt", "changed\n"), ("target/debug/app.exe", "1\n")]);
    }
    share.came();

    let contents = desk.contents(row.id).await;
    let all = ["a.txt", "caf\u{e9}/", "new/deep/", "thing/", "vendor/a [b]/"];
    assert_eq!(contents.uncommitted.first, all, "{lead:?}");
    assert_eq!(contents.ignored.first, ["target/"]);
    assert_eq!(contents.lines, Some(Lines { added: 1, removed: 1 }));
    let found = possible(&desk, &desk.project).await;
    assert!(matches!(found, Possible::Possible { uncommitted: 4, .. }), "{found:?}");
    fs::remove_dir_all(desk.project.join(".git/worktrees/one")).unwrap();
    desk.restore(row.id).await.unwrap();
    assert_eq!(desk.contents(row.id).await.uncommitted.first, all);
    desk.remove(row.id).await.unwrap();
    assert_eq!(share.came(), Vec::<&str>::new(), "{lead:?}");
  }
}

/// Git looks into these whatever it was told to leave out, so nobody asks it.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_go_where_an_ignored_folder_leads() {
  let mut share = Share::open().await;
  let there = format!("{}/git", share.path.replace('\\', "/"));
  let desk = Desk::new().await;
  commit(&desk.project, &[(".gitignore", "deps/\n")]);
  let row = desk.make("One").await;
  for folder in [&desk.project, top(&row)] {
    write(folder, &[("deps/.git", &format!("gitdir: {there}\n"))]);
  }
  share.came();
  let is_named = |obstacle: &Obstacle| matches!(obstacle, Obstacle::OnTheNetwork { file } if file == r"deps\.git");
  let found = possible(&desk, &desk.project).await;
  assert!(
    matches!(&found, Possible::Impossible(obstacle) if is_named(obstacle)),
    "{found:?}"
  );
  let stand = desk.stand(row.id).await;
  assert!(
    matches!(&stand, Stand::Unknown(obstacle) if is_named(obstacle)),
    "{stand:?}"
  );
  assert!(desk.worktrees.remove(row.id, "").await.is_err());

  for folder in [&desk.project, top(&row)] {
    fs::remove_file(folder.join("deps/.git")).unwrap();
    write(
      folder,
      &[
        ("deps/.git/HEAD", "ref: refs/heads/main\n"),
        ("deps/.git/commondir", &there),
      ],
    );
  }
  let _ = git_says(&desk.project, &["status", "--ignored=matching"]);
  assert_ne!(share.came(), Vec::<&str>::new());
  assert!(matches!(
    possible(&desk, &desk.project).await,
    Possible::Possible { uncommitted: 0, .. }
  ));
  assert_eq!(desk.contents(row.id).await.ignored.first, ["deps/"]);
  desk.remove(row.id).await.unwrap();
  assert_eq!(share.came(), Vec::<&str>::new());
}

/// A junction that goes round stands for a link to a share, as above.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_go_where_a_link_leads() {
  let mut share = Share::open().await;
  let desk = Desk::new().await;
  commit(&desk.project, &[("vendor/deep/a.txt", "1\n")]);
  let row = desk.make("One").await;
  let elsewhere = desk.folder.path().join("elsewhere");
  let leads = format!("gitdir: {}/git\n", share.path.replace('\\', "/"));
  write(&elsewhere, &[("inner/.git", &leads), ("b.txt", "1\n")]);
  junction(&top(&row).join("link"), &elsewhere);
  junction(&top(&row).join("round"), &top(&row).join("round"));
  // Into a whole repository git goes no further, and it cannot lead anywhere from there.
  let clone = top(&row).join("clone");
  fs::create_dir(&clone).unwrap();
  git(&clone, &["init", "--quiet"]);
  write(&clone, &[("inner/.git", &leads)]);
  let contents = desk.contents(row.id).await;
  assert_eq!(
    contents.uncommitted.first,
    ["clone/", "link/b.txt", "link/inner/", "round/"]
  );

  // Git reads the attributes of a file that it knows also from behind a link.
  let vendor = top(&row).join("vendor");
  fs::remove_dir_all(vendor.join("deep")).unwrap();
  junction(&vendor.join("deep"), &vendor.join("deep"));
  let stand = desk.stand(row.id).await;
  assert!(
    matches!(&stand, Stand::Unknown(Obstacle::OnTheNetwork { file }) if file == "vendor/deep"),
    "{stand:?}"
  );
  assert_eq!(share.came(), Vec::<&str>::new());
}

/// What cannot be read here exactly, git still can.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_pass_over_what_it_cannot_read() {
  let mut share = Share::open().await;
  let there = share.path.replace('\\', "/");
  let name = there.rsplit('/').next().unwrap();
  let there = [there.as_bytes(), b"\xe9/../", name.as_bytes(), b"/git"].concat();
  for (file, begins) in [
    (".git", &b"gitdir: "[..]),
    (".git/commondir", b""),
    (".git/worktrees/other/gitdir", b""),
    (".git/objects/info/alternates", b""),
    (".git/config", b"[include]\n\tpath = "),
  ] {
    let desk = Desk::empty("app").await;
    if file != ".git" {
      git(&desk.project, &["init", "--quiet"]);
    }
    write(&desk.project, &[(file, "")]);
    fs::write(desk.project.join(file), [begins, &there, b"\n"].concat()).unwrap();
    let found = possible(&desk, &desk.project).await;
    assert!(
      matches!(
        found,
        Possible::Impossible(Obstacle::OnTheNetwork { .. } | Obstacle::Fault { .. })
      ),
      "{file}: {found:?}"
    );
    assert_eq!(share.came(), Vec::<&str>::new(), "{file}");
  }
}

/// The last of these is `报告书.txt` as GBK has it.
#[rustfmt::skip]
const IMPOSSIBLE_ANYWHERE: [&[u8]; 15] = [
  b"", b"/a.txt", b"//server/share/a.txt", b"a//b.txt", b"a/", b"./a.txt", b"../a.txt", b"a/../../b.txt", b".git/a.txt",
  b"a/.GIT", b".g\xe2\x80\x8cit/a.txt", b"GIT~1/a.txt", b"a\tb.txt", b"a\x01b.txt", b"\xb1\xa8\xb8\xe6\xca\xe9.txt",
];

const NOT_FOR_WINDOWS: [&[u8]; 14] = [
  br"\\server\share\a.txt",
  br"src\a.txt",
  b"C:/a.txt",
  b"C:a.txt",
  b".git./a.txt",
  b".git::$INDEX_ALLOCATION/a.txt",
  b"a:b.txt",
  b"a?.txt",
  b"\"a\".txt",
  b"a.txt ",
  b"a./b.txt",
  b"con",
  b"a/aux.c",
  b"Com1 .txt/a",
];

fn impossible_names() -> Vec<&'static [u8]> {
  let here = if cfg!(windows) { &NOT_FOR_WINDOWS[..] } else { &[] };
  [&IMPOSSIBLE_ANYWHERE[..], here].concat()
}

#[cfg(not(windows))]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_has_the_names_that_only_windows_does_not_know() {
  let desk = Desk::new().await;
  let mut names = ["a?.txt", "a:b.txt", "aux.c", r"src\a.txt", "\"a\".txt", "a.txt "];
  for name in names {
    fs::write(desk.project.join(name), "1\n").unwrap();
  }
  commit(&desk.project, &[]);
  let row = desk.make("One").await;
  for name in names {
    assert_eq!(fs::read_to_string(top(&row).join(name)).unwrap(), "1\n");
    fs::write(top(&row).join(name), "2\n").unwrap();
  }
  names.sort_unstable();
  let mut changed = desk.contents(row.id).await.uncommitted.first;
  changed.sort_unstable();
  assert_eq!(changed, names);
}

/// Git writes no such entry, but it reads one that somebody has written into the file.
fn forge(folder: &Path, name: &[u8]) {
  let blob = git(folder, &["rev-parse", "HEAD:a.txt"]);
  let known = "~".repeat(name.len().max(1));
  let entry = format!("100644,{blob},{known}");
  git(folder, &["update-index", "--add", "--cacheinfo", &entry]);
  let index = Path::new(&git(folder, &["rev-parse", "--absolute-git-dir"])).join("index");
  let mut bytes = fs::read(&index).unwrap();
  let with_length = |name: &[u8]| [&(name.len() as u16).to_be_bytes()[..], name].concat();
  let known = with_length(known.as_bytes());
  let at = bytes.windows(known.len()).position(|bytes| bytes == known).unwrap();
  let mut forged = with_length(name);
  forged.resize(known.len(), 0);
  bytes[at..][..known.len()].copy_from_slice(&forged);
  fs::write(index, bytes).unwrap();
}

fn impossible(name: &[u8]) -> Obstacle {
  let name = match name {
    // So git writes one that is empty.
    b"" => "./".into(),
    name => String::from_utf8_lossy(name).into_owned(),
  };
  Obstacle::ImpossibleName { name }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_is_not_made_where_git_has_a_name_that_no_file_can_have() {
  join_all(impossible_names().chunks(7).map(is_not_made_with)).await;
}

async fn is_not_made_with(names: &[&[u8]]) {
  let desk = Desk::new().await;
  let (id, chat) = desk.wanted().await.unwrap();
  let index = desk.project.join(".git/index");
  let clean = fs::read(&index).unwrap();
  for name in names {
    forge(&desk.project, name);
    let found = possible(&desk, &desk.project).await;
    assert_eq!(found, Possible::Impossible(impossible(name)));
    for refused in [
      desk.wanted().await.map(drop),
      desk.makes(id, "One", chat).await.map(drop),
    ] {
      let Err(WorktreeError::Git(error @ GitError::ImpossibleName { .. })) = refused else {
        panic!("{found:?}: {refused:?}")
      };
      assert_eq!(Obstacle::from(error), impossible(name));
    }
    desk.is_as_before();
    fs::write(&index, &clean).unwrap();
  }
  desk.makes(id, "One", chat).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_that_has_got_a_name_that_no_file_can_have_goes_unseen() {
  // One after the other they take a minute.
  join_all(impossible_names().chunks(7).map(goes_unseen_with)).await;
}

async fn goes_unseen_with(names: &[&[u8]]) {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let before = desk.contents(row.id).await;
  for name in names {
    forge(top(&row), name);
    let Stand::Unseen { why, unseen } = desk.stand(row.id).await else {
      panic!("{:?}", impossible(name))
    };
    assert_eq!(why, impossible(name));
    let refused = desk.worktrees.remove(row.id, &before.seen).await.unwrap_err();
    assert!(matches!(refused, WorktreeError::ChangedSince), "{why:?}: {refused:?}");
    assert!(top(&row).exists());
    let left = desk.worktrees.remove(row.id, &unseen).await.unwrap();
    assert_eq!(left, Vec::<String>::new(), "{why:?}");
    assert!(!top(&row).exists());
    desk.restore(row.id).await.unwrap();
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_loses_no_file_without_a_word_beside_one_in_an_old_encoding() {
  let desk = Desk::new().await;
  let row = desk.make("One").await;
  let made = commit(top(&row), &[("one.txt", "1\n")]);
  let before = desk.contents(row.id).await;
  git(top(&row), &["branch", "--move", "better"]);
  forge(top(&row), b"\xb1\xa8\xb8\xe6\xca\xe9.txt");
  write(top(&row), &[("报告.txt", "1\n")]);
  assert!(desk.worktrees.remove(row.id, &before.seen).await.is_err());
  assert!(top(&row).join("报告.txt").exists());

  // What git knows without the index is still told and kept.
  let Stand::Unseen { unseen, .. } = desk.stand(row.id).await else {
    panic!("somebody has looked at it")
  };
  assert_eq!(desk.row(row.id).await.branch, "better");
  assert_eq!(desk.worktrees.remove(row.id, &unseen).await.unwrap(), ["better"]);
  let again = desk.restore(row.id).await.unwrap();
  assert_eq!(git(top(&again), &["rev-parse", "HEAD"]), made);
}

/// A new worktree has the names of the commit in its index, whatever is in that of the project by now.
#[tokio::test(flavor = "multi_thread")]
async fn worktree_does_not_begin_at_a_commit_with_a_name_that_no_file_can_have() {
  for (quoted, name) in [
    #[cfg(windows)]
    (".git.", &b".git."[..]),
    #[cfg(windows)]
    ("src/aux.c", b"src/aux.c"),
    ("\"a\\tb.txt\"", &b"a\tb.txt"[..]),
    ("\"caf\\351/a\"", b"caf\xe9/a"),
  ] {
    let desk = Desk::new().await;
    git(&desk.project, &["config", "core.protectNTFS", "false"]);
    let row = desk.make("One").await;
    let blob = git(&desk.project, &["rev-parse", "HEAD:a.txt"]);
    // Without the second file both would be one commit, if they are made in the same second.
    for (folder, beside) in [(&*desk.project, "main.txt"), (top(&row), "one.txt")] {
      enter(folder, &format!("100644 {blob}\t{quoted}\n100644 {blob}\t{beside}\n"));
      git(folder, &["read-tree", "HEAD~1"]);
    }
    let found = possible(&desk, &desk.project).await;
    assert_eq!(found, Possible::Impossible(impossible(name)));
    assert!(desk.wanted().await.is_err());
    desk.wanted_from(desk.named(), Some("main~1")).await.unwrap();

    // It cannot be restored from there either, so nobody is told to do that first.
    let is_refused = |refused| matches!(refused, WorktreeError::Git(GitError::ImpossibleName { .. }));
    desk.contents(row.id).await;
    fs::remove_dir_all(desk.project.join(".git/worktrees/one")).unwrap();
    let Stand::Forgotten { unseen: Some(unseen) } = desk.stand(row.id).await else {
      panic!("{found:?}")
    };
    assert!(is_refused(desk.restore(row.id).await.unwrap_err()));
    assert_eq!(desk.worktrees.remove(row.id, &unseen).await.unwrap(), ["one"]);
    assert!(is_refused(desk.restore(row.id).await.unwrap_err()));
  }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_looks_for_no_file_that_the_index_has_elsewhere() {
  let mut share = Share::open().await;
  let there = format!("{}/git/HEAD", share.path.replace('\\', "/"));
  let desk = Desk::new().await;
  git(&desk.project, &["config", "filter.lfs.required", "true"]);
  let row = desk.make("One").await;
  for folder in [&*desk.project, top(&row)] {
    forge(folder, there.as_bytes());
    for looks in [&["status"][..], &["ls-files", "--", ":(attr:filter=lfs)"]] {
      share.came();
      let _ = git_says(folder, looks);
      assert_ne!(share.came(), Vec::<&str>::new(), "{looks:?}");
    }
  }
  let found = possible(&desk, &desk.project).await;
  assert_eq!(found, Possible::Impossible(impossible(there.as_bytes())));
  let Stand::Unseen { unseen, .. } = desk.stand(row.id).await else {
    panic!("somebody has looked at it")
  };
  desk.worktrees.remove(row.id, &unseen).await.unwrap();
  assert_eq!(share.came(), Vec::<&str>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_can_have_every_name_that_a_file_can() {
  let desk = Desk::new().await;
  let names = [
    " a b.txt",
    ".github/a.git",
    "$x/com10.txt",
    "[x]/{x}!.txt",
    "con artist.txt",
    "git~2/~1.txt",
    "nul-1/a.nul",
    "ä/é.txt",
    "новое/файл.txt",
    "報告書.txt",
    "🚢 ferry/🚢.txt",
  ];
  commit(&desk.project, &names.map(|name| (name, "1\n")));
  let row = desk.make("One").await;
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
  write(top(&row), &names.map(|name| (name, "2\n")));
  write(top(&row), &[("報告.txt", "1\n")]);
  let contents = desk.contents(row.id).await;
  let mut all = [&names[..], &["報告.txt"]].concat();
  all.sort_unstable();
  assert_eq!(contents.uncommitted.first, all);
  desk.remove(row.id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_can_have_two_names_that_are_one_file_on_windows() {
  let desk = Desk::new().await;
  let blob = git(&desk.project, &["rev-parse", "HEAD:a.txt"]);
  let entries = ["A.txt", "SRC/new.rs", "Deep/a.txt", "deep/b.txt"];
  let entries = entries.map(|name| format!("100644 {blob}\t{name}\n"));
  enter(&desk.project, &entries.concat());
  let row = desk.make("One").await;
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
  write(
    top(&row),
    &[
      ("a.txt", "changed\n"),
      ("deep/a.txt", "changed\n"),
      ("src/other.rs", ""),
    ],
  );
  let contents = desk.contents(row.id).await;
  assert_eq!(
    contents.uncommitted.first,
    ["A.txt", "Deep/a.txt", "SRC/other.rs", "a.txt"]
  );
  desk.remove(row.id).await.unwrap();
}

/// Git takes a folder in which `.git` is damaged for a repository itself, if it looks like one.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_takes_no_repository_that_it_has_not_looked_through() {
  let mut share = Share::open().await;
  let leads = format!("[include]\n\tpath = {}/git/config\n", share.path.replace('\\', "/"));
  for folders in [[".git", "objects", "refs"], [".git", ".git/objects", ".git/refs"]] {
    let desk = Desk::empty("app").await;
    for folder in folders {
      fs::create_dir_all(desk.project.join(folder)).unwrap();
    }
    write(
      &desk.project,
      &[
        (".git/config", "[extensions]\n\tworktreeConfig = true\n"),
        ("HEAD", "ref: refs/heads/main\n"),
        ("config", &leads),
        ("config.worktree", &leads),
      ],
    );
    let found = possible(&desk, &desk.project).await;
    assert_eq!(found, Possible::Impossible(Obstacle::NoRepository), "{folders:?}");
    assert_eq!(share.came(), Vec::<&str>::new(), "{folders:?}");
  }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn worktree_with_a_link_to_a_share_does_not_go_there() {
  let desk = Desk::new().await;
  let mut share = Share::open().await;
  let blob = |text: &str| {
    fs::write(desk.folder.path().join("target"), text).unwrap();
    let file = desk.folder.path().join("target");
    git(
      &desk.project,
      &["hash-object", "-w", "--no-filters", file.to_str().unwrap()],
    )
  };
  for (name, target) in [
    ("link", format!("{}/git", share.path.replace('\\', "/"))),
    ("other", format!(r"{}\git\HEAD", share.path)),
  ] {
    let about = format!("120000,{},{name}", blob(&target));
    git(&desk.project, &["update-index", "--add", "--cacheinfo", &about]);
  }
  git(&desk.project, &["commit", "--quiet", "--message", "links"]);
  git(&desk.project, &["config", "core.symlinks", "true"]);
  share.came();
  let row = desk.make("Links").await;
  desk.contents(row.id).await;
  assert_eq!(share.came(), Vec::<&str>::new());
  let link = fs::symlink_metadata(top(&row).join("link")).unwrap();
  assert!(link.is_file(), "{link:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_fetches_nothing() {
  let desk = Desk::new().await;
  let whole = desk.folder.path().join("whole");
  fs::create_dir_all(&whole).unwrap();
  git(&whole, &["init", "--quiet", "--initial-branch=main"]);
  git(&whole, &["config", "uploadpack.allowFilter", "true"]);
  commit(&whole, &[("a.txt", "1\n"), ("b.txt", "2\n")]);
  let from = format!("file:///{}", whole.to_str().unwrap().replace('\\', "/"));
  let part = desk.folder.path().join("part");
  let clone = [
    "clone",
    "--quiet",
    "--no-checkout",
    "--filter=blob:none",
    &from,
    part.to_str().unwrap(),
  ];
  git(desk.folder.path(), &clone);
  let ran = desk.folder.path().join("ran");
  let command = format!("sh -c \"echo ran >> '{}'\"", ran.to_str().unwrap().replace('\\', "/"));
  git(&part, &["config", "remote.origin.uploadpack", &command]);
  let (id, chat) = desk.wanted_from(part.to_str().unwrap(), None).await.unwrap();
  let refused = desk.makes(id, "A part", chat).await.unwrap_err();
  assert!(refused.told().key == "worktree.not_all_here", "{refused:?}");
  assert!(!ran.exists());
  assert_eq!(
    git(&part, &["for-each-ref", "--format=%(refname)", "refs/heads"]),
    "refs/heads/main"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn worktree_ignores_where_git_is_told_to_look_from_outside() {
  // An environment belongs to a whole process, so this goes on in one of its own.
  const ELSEWHERE: &str = "WORKTREE_ELSEWHERE";
  if std::env::var_os(ELSEWHERE).is_none() {
    let elsewhere = tempfile::tempdir().unwrap();
    git(elsewhere.path(), &["init", "--quiet"]);
    let ran = Command::new(std::env::current_exe().unwrap())
      .args([
        "--exact",
        "worktrees::outside::worktree_ignores_where_git_is_told_to_look_from_outside",
      ])
      .env(ELSEWHERE, "1")
      .env("GIT_DIR", elsewhere.path().join(".git"))
      .env("GIT_EXTERNAL_DIFF", "false")
      .env("GIT_INDEX_FILE", elsewhere.path().join("index"))
      .output()
      .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    return;
  }
  let desk = Desk::empty("app").await;
  let inside = |arguments: &[&str]| {
    let mut git = Command::new("git");
    for name in ["GIT_DIR", "GIT_INDEX_FILE", "GIT_EXTERNAL_DIFF"] {
      git.env_remove(name);
    }
    let identity = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
    let ran = git.args(identity).args(arguments).current_dir(&desk.project).status();
    assert!(ran.unwrap().success());
  };
  inside(&["init", "--quiet", "--initial-branch=main"]);
  fs::write(desk.project.join("a.txt"), "1\n").unwrap();
  inside(&["add", "a.txt"]);
  inside(&["commit", "--quiet", "--message", "one"]);
  let row = desk.make("Here").await;
  assert!(Path::new(&row.top).join("a.txt").exists());
  assert_eq!(desk.contents(row.id).await.uncommitted.count, 0);
}
