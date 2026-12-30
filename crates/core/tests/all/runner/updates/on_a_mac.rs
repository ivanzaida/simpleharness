use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::thread;
use std::time::Instant;

use super::*;

const OURS: &str = "dev.lurq.simpleharness.test";
const PATIENCE: Duration = Duration::from_secs(20);

/// It writes down that it was opened, or waits for the end of its input if it is told to.
const PROGRAM: &str = r#"
#include <stdio.h>
int main(int count, char **said) {
  if (count > 1) return getchar();
  FILE *file = fopen(OPENED, "a");
  return fputs(VERSION "\n", file) < 0;
}
"#;

fn runs(command: &mut Command) {
  let ran = command.output().unwrap();
  assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
}

struct Place {
  folder: tempfile::TempDir,
}

impl Place {
  fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("apps")).unwrap();
    Self { folder }
  }

  fn installed(&self) -> PathBuf {
    self
      .folder
      .path()
      .canonicalize()
      .unwrap()
      .join("apps/simpleharness.app")
  }

  /// Signed by nobody, so what an update has to meet is said here. For ours Apple's names stand there.
  fn makes(&self, app: &Path, version: &str, identifier: &str, oldest: &str) {
    let programs = app.join("Contents/MacOS");
    fs::create_dir_all(&programs).unwrap();
    let about = format!(
      r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>simpleharness</string>
        <key>CFBundleIdentifier</key><string>{identifier}</string>
        <key>CFBundlePackageType</key><string>APPL</string>
        <key>CFBundleShortVersionString</key><string>{version}</string>
        <key>LSMinimumSystemVersion</key><string>{oldest}</string>
        <key>LSUIElement</key><true/>
      </dict></plist>"#
    );
    fs::write(app.join("Contents/Info.plist"), about).unwrap();
    let source = self.folder.path().join("program.c");
    fs::write(&source, PROGRAM).unwrap();
    runs(
      Command::new("cc")
        .arg(format!("-DOPENED={:?}", self.folder.path().join("opened")))
        .arg(format!("-DVERSION={version:?}"))
        .arg(source)
        .arg("-o")
        .arg(programs.join("simpleharness")),
    );
    runs(
      Command::new("codesign")
        .args(["--sign", "-", "--force"])
        .arg(format!("-r=designated => identifier \"{identifier}\""))
        .arg(app),
    );
  }

  fn packed(&self, app: &Path) -> Vec<u8> {
    let package = self.folder.path().join("package.zip");
    runs(
      Command::new("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(app)
        .arg(&package),
    );
    fs::read(package).unwrap()
  }

  fn opened(&self) -> String {
    fs::read_to_string(self.folder.path().join("opened")).unwrap_or_default()
  }

  fn until_opened(&self, version: &str) {
    let begun = Instant::now();
    while self.opened() != format!("{version}\n") {
      assert!(
        begun.elapsed() < PATIENCE,
        "{version} is not opened: {:?}",
        self.opened()
      );
      thread::sleep(Duration::from_millis(20));
    }
  }

  fn version(&self) -> String {
    let about = fs::read_to_string(self.installed().join("Contents/Info.plist")).unwrap();
    let version = ["1.0.0", "1.0.2"].into_iter().find(|version| about.contains(version));
    version.unwrap().into()
  }

  fn has_only_the_app(&self) -> bool {
    let there = fs::read_dir(self.installed().parent().unwrap()).unwrap();
    there.count() == 1
  }

  fn hands_over(&self, package: Vec<u8>) -> HandedOver {
    let world = World::with(Some("1.0.2"));
    world.shipmap.becomes(|shelf| shelf.package = Some(package));
    hands_over_to(world, &self.installed())
  }
}

fn begins(handed_over: HandedOver) -> (World, Child) {
  let HandedOver {
    world,
    courier,
    mut runner,
    ..
  } = handed_over;
  drop(runner.stdin.take());
  runner.wait().unwrap();
  (world, courier)
}

#[test]
fn update_takes_the_place_of_an_app_that_has_ended_and_opens() {
  let place = Place::new();
  place.makes(&place.installed(), "1.0.0", OURS, "14.4");
  let new = place.folder.path().join("new/simpleharness.app");
  place.makes(&new, "1.0.2", OURS, "14.4");
  let mut still_runs = Command::new(place.installed().join("Contents/MacOS/simpleharness"))
    .arg("waits")
    .stdin(Stdio::piped())
    .spawn()
    .unwrap();
  let handed_over = place.hands_over(place.packed(&new));
  // Left by an update during which the Mac was switched off.
  fs::create_dir_all(place.installed().with_file_name(".simpleharness-update/old.app")).unwrap();

  let (_world, mut courier) = begins(handed_over);
  thread::sleep(Duration::from_secs(1));
  assert_eq!((&*place.version(), &*place.opened()), ("1.0.0", ""));
  assert!(courier.try_wait().unwrap().is_none());
  drop(still_runs.stdin.take());
  still_runs.wait().unwrap();
  assert!(courier.wait().unwrap().success());
  place.until_opened("1.0.2");
  assert_eq!(place.version(), "1.0.2");
  assert!(place.has_only_the_app());
}

#[test]
fn update_that_cannot_take_the_place_of_an_app_opens_the_old_one_and_says_why() {
  let refuses = |says: &str| {
    let place = Place::new();
    place.makes(&place.installed(), "1.0.0", OURS, "14.4");
    let new = place.folder.path().join("new/simpleharness.app");
    let (identifier, oldest) = match says {
      "update.signed_by_another" => ("com.example.other", "14.4"),
      "update.does_not_open" => (OURS, "99.0"),
      _ => (OURS, "14.4"),
    };
    place.makes(&new, "1.0.2", identifier, oldest);
    let package = match says {
      "update.no_app" => place.packed(&new.join("Contents")),
      "update.not_unpacked" => b"no zip at all".to_vec(),
      _ => place.packed(&new),
    };
    let handed_over = place.hands_over(package);
    let apps = place.installed().parent().unwrap().to_owned();
    match says {
      "update.damaged" => fs::write(&handed_over.package, "damaged since").unwrap(),
      "update.folder_is_closed" => fs::set_permissions(&apps, fs::Permissions::from_mode(0o500)).unwrap(),
      _ => {}
    }
    let (world, mut courier) = begins(handed_over);
    assert!(courier.wait().unwrap().success(), "{says}");
    let going = fs::read(world.folder.path().join("updates/going.json")).unwrap();
    let record: Value = serde_json::from_slice(&going).unwrap();
    assert_eq!(record["why"]["key"], says);
    place.until_opened("1.0.0");
    assert_eq!(place.version(), "1.0.0", "{says}");
    assert!(place.has_only_the_app(), "{says}");
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o700)).unwrap();
  };
  thread::scope(|scope| {
    for says in [
      "update.signed_by_another",
      "update.does_not_open",
      "update.no_app",
      "update.not_unpacked",
      "update.damaged",
      "update.folder_is_closed",
    ] {
      scope.spawn(move || refuses(says));
    }
  });
}

#[test]
fn update_is_refused_if_a_file_of_the_app_is_not_the_one_that_was_signed() {
  let place = Place::new();
  place.makes(&place.installed(), "1.0.0", OURS, "14.4");
  let new = place.folder.path().join("new/simpleharness.app");
  place.makes(&new, "1.0.2", OURS, "14.4");
  let about = new.join("Contents/Info.plist");
  let changed = fs::read_to_string(&about).unwrap().replace("<true/>", "<false/>");
  fs::write(about, changed).unwrap();
  let (world, mut courier) = begins(place.hands_over(place.packed(&new)));
  courier.wait().unwrap();
  let going = fs::read_to_string(world.folder.path().join("updates/going.json")).unwrap();
  assert!(going.contains("update.signed_by_another"), "{going}");
  place.until_opened("1.0.0");
}
