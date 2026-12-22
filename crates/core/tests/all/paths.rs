//! Which file a path means, and which ones are outside the workspace.

use std::fs;
use std::os::windows::fs::{symlink_dir, symlink_file};
use std::path::Path;
use std::process::Command;

use simpleharness_core::tools::path::Workspace;

use crate::support::project::{Project, junction, refused, succeeds};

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
  assert!(log.iter().all(|record| record.failed && record.changes.is_empty()));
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
  let open = |workspace: &Path| Workspace::open(workspace, &[]);
  assert!(open(&file).is_err());
  assert!(open(&folder.path().join("none")).is_err());
  assert!(open(folder.path()).is_ok());
}
