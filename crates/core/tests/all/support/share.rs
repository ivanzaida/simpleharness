//! A place on the network that nobody may look at.

use std::fs;
use std::iter;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// How a project can send whoever works in it to another computer: a file of it, and what stands there with the place for
/// `{git}`.
pub const LEADS: [(&str, &str); 5] = [
  (".git", "gitdir: {git}\n"),
  ("vendor/thing/.git", "gitdir: {git}\n"),
  (".git/config", "[include]\n\tpath = {git}\n"),
  (".git/commondir", "{git}\n"),
  (".git/objects/info/alternates", "{git}/objects\n"),
];

/// Makes the folder a repository with nothing in it.
pub fn git_init(folder: &Path) {
  let git = Command::new("git")
    .args(["init", "--quiet", "--initial-branch=name-of-the-branch"])
    .current_dir(folder)
    .status();
  assert!(git.unwrap().success());
}

/// A share on this computer: a pipe is reached over the network like a file, and knows whether anybody came.
pub struct Share {
  pub path: String,
  came: UnboundedReceiver<&'static str>,
  _files: JoinSet<()>,
}

impl Share {
  /// Nobody notices a look at anything else on it. So each file or folder that a test leads to has to be here, and what
  /// git would open from there: a look at a folder is enough for Windows to send the sign-in. The last one is the share
  /// itself, where git begins when it goes along a path.
  ///
  /// A folder comes after those in it: Windows takes no new pipe whose name goes on from that of another one.
  const FILES: [&str; 6] = [
    r"git\info\exclude",
    r"git\info\alternates",
    r"git\commondir",
    "git",
    "ignore",
    "",
  ];

  pub async fn open() -> Self {
    // A name that nobody else has.
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_str().unwrap();
    let path = format!(r"\\localhost\pipe\{name}");
    let (tell, mut came) = unbounded_channel();
    let mut files = JoinSet::new();
    for file in Self::FILES {
      let pipe = format!(r"\\.\pipe\{name}\{file}").trim_end_matches('\\').to_owned();
      let listen = move || {
        let mut server = ServerOptions::new();
        server.reject_remote_clients(false).create(&pipe).unwrap()
      };
      let mut server = listen();
      let tell = tell.clone();
      files.spawn(async move {
        loop {
          let _ = server.connect().await;
          let _ = tell.send(file);
          // Whoever has come reads nothing and is let go.
          server = listen();
        }
      });
      // This is what nobody may do. It opens nothing to read it, and is noticed all the same.
      let _ = tokio::fs::metadata(format!(r"{path}\{file}").trim_end_matches('\\')).await;
      let noticed = timeout(Duration::from_secs(10), came.recv()).await;
      assert_eq!(
        noticed,
        Ok(Some(file)),
        "this computer has no shares, and nothing would be found here"
      );
    }
    Self {
      path,
      came,
      _files: files,
    }
  }

  /// Makes this project send people here, in one of the ways of [`LEADS`].
  pub fn lure(&self, project: &Path, (file, text): (&str, &str)) {
    if file.starts_with(".git/") {
      git_init(project);
    }
    let there = format!("{}/git", self.path.replace('\\', "/"));
    let file = project.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text.replace("{git}", &there)).unwrap();
  }

  /// For which files somebody has come since this was asked before.
  pub fn came(&mut self) -> Vec<&'static str> {
    iter::from_fn(|| self.came.try_recv().ok()).collect()
  }

  /// Waits for the next one.
  pub async fn comes(&mut self) -> &'static str {
    let next = timeout(Duration::from_secs(30), self.came.recv()).await;
    next.expect("somebody in time").expect("it listens until it is dropped")
  }
}
