use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_core::work::room::OfSettings;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::settings::Change;
use tokio::time::sleep;

use super::near::{Near, near};
use super::screen::{Screen, is_a_sentence, soon};
#[cfg(windows)]
use crate::paths::raw_junction;
use crate::support::files::junction;
#[cfg(windows)]
use crate::support::share::Share;

struct Naming {
  screen: Screen,
  project: String,
}

impl Naming {
  async fn new(near: &Near, project: &str) -> Self {
    let screen = Screen::following(near).await;
    let project = screen.add_project(&near.folder.join(project)).await;
    Self { screen, project }
  }

  fn find(&self, letters: &str, changed: &[&str]) -> Ask {
    Ask::Find {
      project: self.project.clone(),
      letters: letters.into(),
      changed: changed.iter().map(|path| (*path).to_owned()).collect(),
      reads_again: true,
    }
  }

  async fn found(&self, letters: &str, changed: &[&str]) -> Vec<String> {
    let answer = async {
      loop {
        match self.screen.ask(self.find(letters, changed)).await {
          Ok(Reply::Found(found)) if found.is_reading => sleep(Duration::from_millis(10)).await,
          Ok(Reply::Found(found)) => return found.files,
          other => panic!("{other:?}"),
        }
      }
    };
    let shown = soon(answer).await.into_iter().map(|named| match named.is_folder {
      true => named.path + "/",
      false => named.path,
    });
    shown.collect()
  }

  async fn trust(&self, folder: &Path) {
    let trust = Change::Trust {
      project: self.project.clone(),
      folder: folder.to_str().unwrap().into(),
    };
    self.screen.change(trust).await;
  }
}

fn write(folder: &Path, files: &[&str]) {
  for file in files {
    let file = folder.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "").unwrap();
  }
}

fn whole(folder: &Path, path: &str) -> String {
  let folder = folder.canonicalize().unwrap();
  let folder = folder.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
  format!(r"{folder}\{path}")
}

#[test]
fn runner_finds_files_of_a_project_and_its_trusted_folders() {
  near(Arc::new(OfSettings), async |near| {
    let folder = &near.folder;
    write(
      folder,
      &[
        "app/src/import/csv.rs",
        "app/tests/csv_rows.rs",
        "app/tests/csv-samples/two words.csv",
        "app/target/csv.rs",
        "app/.git/csv.rs",
        "app/.env.csv",
        "app/README.md",
        "shared/2026/winter.csv",
        "shared/skipped/csv.rs",
        "gone/csv.rs",
      ],
    );
    fs::write(folder.join("app/.gitignore"), "target/\n").unwrap();
    fs::write(folder.join("shared/.gitignore"), "skipped/\n").unwrap();
    let naming = Naming::new(near, "app").await;
    let own = [
      "src/import/csv.rs",
      "tests/csv_rows.rs",
      "tests/csv-samples/",
      ".env.csv",
      "tests/csv-samples/two words.csv",
    ];
    assert_eq!(naming.found("CSV", &[]).await, own);
    assert_eq!(naming.found(r"import\cs", &[]).await, own[..1]);
    assert_eq!(naming.found("anna", &[]).await, [""; 0]);

    naming.trust(&folder.join("shared")).await;
    naming.trust(&folder.join("gone")).await;
    naming.trust(&folder.join("shared/2026")).await;
    fs::remove_dir_all(folder.join("gone")).unwrap();
    let winter = whole(folder, r"shared\2026\winter.csv");
    assert_eq!(
      naming.found("csv", &[]).await,
      [&own[..], std::slice::from_ref(&winter.as_str())].concat()
    );
    let shared = whole(folder, "shared/").replace('/', "") + "/";
    assert_eq!(naming.found("shared", &[]).await[0], shared);

    let changed = [&*winter, "tests/csv_rows.rs", "target/csv.rs"];
    let top = ["src/", "tests/", "README.md", ".env.csv", ".gitignore"];
    assert_eq!(naming.found("", &changed).await, [&changed[..2], &top].concat());
  });
}

#[test]
fn runner_finds_the_files_of_a_project_once_if_the_folder_around_it_is_trusted() {
  near(Arc::new(OfSettings), async |near| {
    // The data of the runner is in there as well.
    write(
      &near.folder,
      &["app/csv_rows.rs", "other/csv_rows.rs", "data/csv_rows.rs"],
    );
    let naming = Naming::new(near, "app").await;
    naming.trust(&near.folder).await;
    let other = whole(&near.folder, r"other\csv_rows.rs");
    // The folder has a name by chance, which can have the letters, but never the `_`.
    assert_eq!(naming.found("csv_", &[]).await, ["csv_rows.rs", &other]);
  });
}

#[test]
fn runner_finds_nothing_by_what_stands_above_a_trusted_folder() {
  near(Arc::new(OfSettings), async |near| {
    write(&near.folder, &["app/csv.rs", "csv/shared/notes/winter.txt"]);
    let naming = Naming::new(near, "app").await;
    naming.trust(&near.folder.join("csv/shared")).await;
    assert_eq!(naming.found("csv", &[]).await, ["csv.rs"]);
    let winter = whole(&near.folder, r"csv\shared\notes\winter.txt");
    for letters in ["winter", "shwin", r"csv\shared\notes\w"] {
      assert_eq!(naming.found(letters, &[]).await, [&*winter], "{letters}");
    }
  });
}

#[test]
fn runner_follows_no_link_when_it_finds_files() {
  near(Arc::new(OfSettings), async |near| {
    let app = near.folder.join("app");
    write(&near.folder, &["app/src/csv.rs", "outside/csv.rs"]);
    junction(&app.join("circle"), &app);
    junction(&app.join("out"), &near.folder.join("outside"));
    let away = app.join("away");
    #[cfg(not(windows))]
    junction(&away, &near.folder.join("gone"));
    #[cfg(windows)]
    let mut share = Share::open().await;
    #[cfg(windows)]
    raw_junction(away.to_str().unwrap(), &format!(r"\??\UNC\{}\git", &share.path[2..]));
    let naming = Naming::new(near, "app").await;
    assert_eq!(naming.found("csv", &[]).await, ["src/csv.rs"]);
    assert_eq!(naming.found("", &[]).await, ["away/", "circle/", "out/", "src/"]);
    #[cfg(windows)]
    assert_eq!(share.came(), [""; 0]);
  });
}

#[test]
fn runner_finds_files_beside_a_folder_that_may_not_be_read() {
  near(Arc::new(OfSettings), async |near| {
    write(&near.folder, &["app/src/csv.rs", "app/locked/csv.rs"]);
    let locked = near.folder.join("app/locked");
    let rights = |arguments: &[&str]| {
      let done = Command::new("icacls").arg(&locked).args(arguments).output().unwrap();
      assert!(done.status.success(), "{done:?}");
    };
    rights(&["/deny", "*S-1-1-0:(RD)"]);
    let naming = Naming::new(near, "app").await;
    let found = naming.found("csv", &[]).await;
    let top = naming.found("", &[]).await;
    rights(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(
      (found, top),
      (vec!["src/csv.rs".into()], vec!["locked/".into(), "src/".into()])
    );
  });
}

#[test]
fn runner_finds_files_only_of_projects_it_knows() {
  near(Arc::new(OfSettings), async |near| {
    write(&near.folder, &["app/csv.rs"]);
    let mut naming = Naming::new(near, "app").await;
    assert_eq!(naming.found("csv", &[]).await, ["csv.rs"]);
    naming
      .screen
      .change(Change::RemoveProject(naming.project.clone()))
      .await;
    for project in [naming.project.clone(), String::new(), "x".repeat(100_000)] {
      naming.project = project;
      let refusal = naming.screen.refused(naming.find("csv", &[])).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.starts_with("There is no project"), "{refusal:?}");
    }
  });
}
