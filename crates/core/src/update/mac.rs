use std::env;
use std::ffi::{CString, OsStr, c_int};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use security_framework::os::macos::code_signing::{Flags, SecCode, SecRequirement};
use shipmap_sdk::{MacAppBundleAdapter, VerifiedArtifact};
use shipmap_updater::macos::{Invocation, designated_requirement, staged_bundle};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::Installer;
use super::record::Ended;

pub const PLATFORM: &str = "macos";
pub const PACKAGE: &str = "zip";
pub const PACKAGE_ENDS: &str = match cfg!(target_arch = "aarch64") {
  true => "-arm64.zip",
  false => "-x86_64.zip",
};

/// The name of the app, a "Developer ID" of Apple's, and whose it is. An update has to meet the same, and only ours do.
const IS_PUBLISHED: &str = r#"identifier "dev.lurq.simpleharness" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "VP2ABUDBC7""#;
const PROGRAMS: &str = "Contents/MacOS";
const COURIER: &str = "simpleharness-courier";
/// Nobody has a window of it that could be closed. The next window starts it again.
const REMOTE: &str = "simpleharness-remote";
const ASIDE: &str = ".simpleharness-update";
const OPEN: &str = "/usr/bin/open";
const PATIENCE: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(100);
/// It takes less than a second, but nobody promises that.
const MACOS_LOOKS: Duration = Duration::from_secs(10);

pub fn installer() -> Option<Arc<dyn Installer>> {
  let app = app_of(&env::current_exe().ok()?.canonicalize().ok()?)?;
  // The app was opened a moment ago, so macOS may still look at it. Whether it can be replaced is asked again before it is.
  let is_open = may_be_replaced(&app).map_or_else(|error| macos_looks(&error), |()| true);
  let is_ours = !is_a_build(&app) && is_open && is_published();
  is_ours.then(|| Arc::new(App { app }) as Arc<dyn Installer>)
}

fn app_of(program: &Path) -> Option<PathBuf> {
  let app = program.ancestors().nth(3)?;
  let is_app = app.extension() == Some(OsStr::new("app")) && program.parent()? == app.join(PROGRAMS);
  is_app.then(|| app.to_owned())
}

/// It is signed like any other. By this file cargo locks the folder that it builds into.
fn is_a_build(app: &Path) -> bool {
  app.with_file_name(".cargo-lock").exists()
}

/// macOS runs an app that was only just downloaded from a read-only place of its own, so that one fails here too.
fn may_be_replaced(app: &Path) -> io::Result<()> {
  for folder in [app.parent().ok_or(io::ErrorKind::NotFound)?, app] {
    let folder = c_path(folder)?;
    // SAFETY: the path ends with a zero and lives until the call is over.
    if unsafe { libc::access(folder.as_ptr(), libc::W_OK) } != 0 {
      return Err(io::Error::last_os_error());
    }
  }
  Ok(())
}

/// For a moment after a program of an app has started, macOS lets nobody change the app, not even its developer. What is closed for
/// another reason fails in another way.
fn macos_looks(error: &io::Error) -> bool {
  error.raw_os_error() == Some(libc::EPERM)
}

fn once_macos_has_looked<T>(does: impl Fn() -> io::Result<T>) -> io::Result<T> {
  let begun = Instant::now();
  loop {
    match does() {
      Err(error) if macos_looks(&error) && begun.elapsed() < MACOS_LOOKS => thread::sleep(PAUSE),
      done => return done,
    }
  }
}

fn is_published() -> bool {
  let checks = || {
    let requirement: SecRequirement = IS_PUBLISHED.parse()?;
    SecCode::for_self(Flags::NONE)?.check_validity(Flags::NONE, &requirement)
  };
  checks().is_ok()
}

struct App {
  app: PathBuf,
}

impl Installer for App {
  fn program(&self) -> io::Result<PathBuf> {
    env::current_exe()
  }

  fn program_beside(&self, folder: &Path) -> io::Result<PathBuf> {
    let program = folder.join(COURIER);
    // Not `fs::copy`: that takes along the mark of a download, and macOS would ask about this file as if it were new.
    let mut copy = OpenOptions::new()
      .write(true)
      .create_new(true)
      .mode(0o700)
      .open(&program)?;
    io::copy(&mut File::open(env::current_exe()?)?, &mut copy)?;
    Ok(program)
  }

  fn prepares(&self) -> Result<(), Told> {
    once_macos_has_looked(|| may_be_replaced(&self.app)).map_err(|error| is_closed(&self.app, &error))
  }

  fn lets_go(&self) -> Result<(), Told> {
    ends_the_remote(&self.app);
    have_ended(&self.app, PATIENCE)
  }

  fn window(&self) -> PathBuf {
    self.app.clone()
  }

  fn opens_window(&self) -> io::Result<()> {
    opens(&self.app)
  }
}

pub fn shows_no_window(_: &mut Command) {}

pub struct Running(libc::pid_t);

pub fn running(number: u32) -> io::Result<Running> {
  libc::pid_t::try_from(number).map(Running).map_err(io::Error::other)
}

impl Running {
  pub fn ends_within(&self, patience: Duration) -> bool {
    let begun = Instant::now();
    loop {
      // SAFETY: it takes two numbers, and zero sends nothing.
      let is_there = unsafe { libc::kill(self.0, 0) } == 0;
      if !is_there && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        return true;
      }
      if begun.elapsed() > patience {
        return false;
      }
      thread::sleep(PAUSE);
    }
  }
}

pub fn installs(package: &VerifiedArtifact, _: &Path, app: &Path) -> Ended {
  match replaces(package, app) {
    Ok(()) => Ended::Well,
    Err(why) => Ended::NotBegun(why),
  }
}

/// Not the `install` of the SDK: that leaves the exchange to a script and never hears how it ended.
fn replaces(package: &VerifiedArtifact, app: &Path) -> Result<(), Told> {
  package.reverify().map_err(|_| told!("update.damaged"))?;
  once_macos_has_looked(|| may_be_replaced(app)).map_err(|error| is_closed(app, &error))?;
  let signed = runs(MacAppBundleAdapter::requirement_command(app)).map_err(not_replaced)?;
  let required = designated_requirement(&signed).ok_or_else(|| told!("update.signed_by_another"))?;
  let aside = Aside::of(app).map_err(not_replaced)?;
  let new = unpacked(package, &aside.0)?;
  runs(MacAppBundleAdapter::verify_command(&new, &required)).map_err(|_| told!("update.signed_by_another"))?;
  // Somebody can have opened it since the runner has ended.
  have_ended(app, PATIENCE)?;
  exchange(&new, app).map_err(not_replaced)?;
  // What was there before now lies aside, until the new one is open.
  opens(app).or_else(|error| {
    exchange(&new, app).map_err(not_replaced)?;
    Err(told!("update.does_not_open", why = &error))
  })
}

fn is_closed(app: &Path, why: &io::Error) -> Told {
  let folder = app.parent().unwrap_or(app).display().to_string();
  told!("update.folder_is_closed", folder, why)
}

fn not_replaced(why: io::Error) -> Told {
  told!("update.not_replaced", why = &why)
}

/// On the same volume, and always of the same name: what was left there when a Mac was switched off goes with the next update.
struct Aside(PathBuf);

impl Aside {
  fn of(app: &Path) -> io::Result<Self> {
    let aside = Self(app.with_file_name(ASIDE));
    aside.clear()?;
    fs::DirBuilder::new().mode(0o700).create(&aside.0)?;
    Ok(aside)
  }

  fn clear(&self) -> io::Result<()> {
    once_macos_has_looked(|| match fs::remove_dir_all(&self.0) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
      done => done,
    })
  }
}

impl Drop for Aside {
  fn drop(&mut self) {
    let _ = self.clear();
  }
}

fn unpacked(package: &VerifiedArtifact, folder: &Path) -> Result<PathBuf, Told> {
  let unpacks = MacAppBundleAdapter::extract_command(package.package_type(), package.path(), folder);
  let unpacks = unpacks.ok_or_else(|| told!("update.no_app"))?;
  runs(unpacks).map_err(|why| told!("update.not_unpacked", why = &why))?;
  staged_bundle(folder).map_err(|_| told!("update.no_app"))
}

/// Both at once: at no moment is there none, or some of each.
fn exchange(one: &Path, other: &Path) -> io::Result<()> {
  let (one, other) = (c_path(one)?, c_path(other)?);
  // SAFETY: both paths end with a zero and live until the call is over.
  once_macos_has_looked(
    || match unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) } {
      0 => Ok(()),
      _ => Err(io::Error::last_os_error()),
    },
  )
}

/// By the system, so that it is an app of its own, with its own permissions, and not a program of ours.
pub fn opens(app: &Path) -> io::Result<()> {
  // `-n`: another copy of it may be open, and would come to the front instead.
  runs((OPEN.into(), vec!["-n".into(), app.into()])).map(drop)
}

fn runs((program, arguments): Invocation) -> io::Result<String> {
  let ran = Command::new(program).args(arguments).stdin(Stdio::null()).output()?;
  let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8_lossy(&said).into_owned());
  match ran.status.success() {
    true => Ok(said.join("\n")),
    false => Err(io::Error::other(said.join(" ").trim().to_owned())),
  }
}

fn ends_the_remote(app: &Path) {
  let program = app.join(PROGRAMS).join(REMOTE);
  for number in processes() {
    if file_of(number).as_ref() == Some(&program) {
      // SAFETY: it takes two numbers.
      unsafe { libc::kill(number, libc::SIGTERM) };
    }
  }
}

fn have_ended(app: &Path, patience: Duration) -> Result<(), Told> {
  let begun = Instant::now();
  loop {
    let there = programs_in(app);
    if there.is_empty() {
      return Ok(());
    }
    if begun.elapsed() > patience {
      return Err(told!("update.still_runs", programs = there.join(", ")));
    }
    thread::sleep(PAUSE);
  }
}

/// Without this one. The system says nothing of what belongs to another person.
fn programs_in(app: &Path) -> Vec<String> {
  let (own, programs) = (std::process::id(), app.join(PROGRAMS));
  let others = processes()
    .into_iter()
    .filter(|number| u32::try_from(*number) != Ok(own));
  let files = others.filter_map(file_of);
  let there = files.filter(|file| file.starts_with(&programs));
  there
    .filter_map(|file| Some(file.file_name()?.to_string_lossy().into_owned()))
    .collect()
}

fn processes() -> Vec<c_int> {
  // More can begin between the two calls.
  const MORE: usize = 256;
  // SAFETY: without a buffer it only says how many there are.
  let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
  let mut all = vec![0; usize::try_from(count).unwrap_or_default() + MORE];
  let bytes = c_int::try_from(size_of_val(&*all)).unwrap_or(c_int::MAX);
  // SAFETY: the buffer is as long as is said.
  let count = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), bytes) };
  all.truncate(usize::try_from(count).unwrap_or_default());
  all
}

fn file_of(process: c_int) -> Option<PathBuf> {
  let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
  // SAFETY: the buffer is as long as is said.
  let bytes = unsafe { libc::proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
  let bytes = usize::try_from(bytes).ok().filter(|bytes| *bytes > 0)?;
  Some(OsStr::from_bytes(&path[..bytes]).into())
}

fn c_path(path: &Path) -> io::Result<CString> {
  CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
  use std::cell::Cell;
  use std::os::unix::fs::{PermissionsExt, symlink};

  use super::*;

  #[test]
  fn update_is_for_an_app_that_a_person_has_put_where_it_can_be_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().join("simpleharness.app");
    fs::create_dir_all(app.join(PROGRAMS)).unwrap();
    assert_eq!(
      app_of(&app.join(PROGRAMS).join("simpleharness-runner")),
      Some(app.clone())
    );
    for other in [
      "target/release/simpleharness-runner",
      "simpleharness.app/Contents/Resources/simpleharness-runner",
      "simpleharness/Contents/MacOS/simpleharness-runner",
    ] {
      assert_eq!(app_of(&folder.path().join(other)), None, "{other}");
    }

    assert!(may_be_replaced(&app).is_ok() && !is_a_build(&app));
    for closed in [folder.path(), &app] {
      fs::set_permissions(closed, fs::Permissions::from_mode(0o500)).unwrap();
      assert!(may_be_replaced(&app).is_err(), "{}", closed.display());
      fs::set_permissions(closed, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(folder.path().join(".cargo-lock"), "").unwrap();
    assert!(is_a_build(&app));
  }

  #[test]
  fn update_is_for_no_program_that_our_developer_has_not_signed() {
    let requirement: Result<SecRequirement, _> = IS_PUBLISHED.parse();
    assert!(requirement.is_ok(), "macOS reads it");
    assert!(!is_published());
    assert!(installer().is_none());
  }

  #[test]
  fn update_waits_only_while_macos_looks_at_the_app() {
    let tries = Cell::new(0);
    let fails_twice = |number: i32| {
      tries.set(tries.get() + 1);
      match tries.get() {
        ..=2 => Err(io::Error::from_raw_os_error(number)),
        _ => Ok(()),
      }
    };
    assert!(once_macos_has_looked(|| fails_twice(libc::EPERM)).is_ok());
    tries.set(0);
    let closed = once_macos_has_looked(|| fails_twice(libc::EACCES));
    assert_eq!(
      (closed.unwrap_err().raw_os_error(), tries.get()),
      (Some(libc::EACCES), 1)
    );
  }

  #[test]
  fn update_brings_a_courier_without_the_mark_of_a_download() {
    let folder = tempfile::tempdir().unwrap();
    let courier = App { app: PathBuf::new() }.program_beside(folder.path()).unwrap();
    let itself = env::current_exe().unwrap();
    assert_eq!(
      fs::metadata(&courier).unwrap().len(),
      fs::metadata(itself).unwrap().len()
    );
    let marks = Command::new("/usr/bin/xattr").arg(&courier).output().unwrap();
    assert!(!String::from_utf8_lossy(&marks.stdout).contains("com.apple.quarantine"));
    assert!(Command::new(courier).arg("--list").output().unwrap().status.success());
  }

  #[test]
  fn update_knows_each_program_of_its_app() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let (app, other) = (folder.join("one.app"), folder.join("one.app.old"));
    let mut running = Vec::new();
    for app in [&app, &other] {
      let program = app.join(PROGRAMS).join("simpleharness-hands");
      fs::create_dir_all(app.join(PROGRAMS)).unwrap();
      fs::copy(env::current_exe().unwrap(), &program).unwrap();
      let mut helper = Command::new(program);
      helper.args([
        "--exact",
        "update::system::tests::update_helper_that_waits",
        "--ignored",
      ]);
      running.push(helper.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap());
    }
    assert_eq!(programs_in(&app), ["simpleharness-hands"]);
    assert!(have_ended(&app, Duration::ZERO).is_err());
    running.remove(0).wait_with_output().unwrap();
    assert!(have_ended(&app, PATIENCE).is_ok());
    running.remove(0).wait_with_output().unwrap();
  }

  #[test]
  #[ignore = "started by another test"]
  fn update_helper_that_waits() {
    let _ = io::stdin().read_line(&mut String::new());
  }

  #[test]
  fn update_leaves_what_a_link_in_its_place_leads_to() {
    let folder = tempfile::tempdir().unwrap();
    let others = folder.path().join("others");
    fs::create_dir(&others).unwrap();
    fs::write(others.join("a"), "").unwrap();
    symlink(&others, folder.path().join(ASIDE)).unwrap();
    let aside = Aside::of(&folder.path().join("simpleharness.app"));
    assert!(others.join("a").exists());
    assert!(aside.is_ok_and(|aside| fs::read_dir(&aside.0).unwrap().count() == 0));
    assert!(!folder.path().join(ASIDE).exists());
  }
}
