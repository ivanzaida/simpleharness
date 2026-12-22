//! One browser without a window, for everything that reads the web: the Edge that comes with Windows, or Chrome.
//!
//! It says what it is, and takes nothing of the person's along: its profile is new and empty, and by itself it reaches
//! nothing at all. Only a [`Page`] has a way out, through a gate of its own.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;
use tokio::sync::{Notify, Semaphore};
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, sleep, sleep_until};
use tokio_util::sync::{CancellationToken, DropGuard};
use url::Url;

use crate::process::{Launch, Running};

mod devtools;
mod gate;
mod page;

use devtools::{CallError, Devtools};
pub use page::{Arrived, File as WebFile, Page, PageError, Snapshot};

/// More would only slow each other down.
const PAGES_AT_ONCE: usize = 4;
/// From the first byte that goes out until the page is taken as it is.
const LOADING: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(5 * 60);
const STARTING: Duration = Duration::from_secs(20);
const PROFILE: &str = "simpleharness-browser-";
/// A profile that nobody uses is left over from a runner that crashed, once it is this old.
const LEFT_OVER: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
  #[error(
    "There is no browser to read the web with. Tell the user to install Microsoft Edge or Google Chrome, and work \
     without the web until then."
  )]
  NotInstalled,
  #[error("The browser did not start: {0}. Tell the user; until it does, there is no web.")]
  Start(String),
  #[error("The browser ended in the middle of it. Call the tool again; it is then started anew.")]
  Gone,
  #[error("The browser did not do what was asked of it: {0}. Tell the user.")]
  Refused(String),
  #[error("There is no way out for the browser: {0}. Tell the user.")]
  Gate(io::Error),
}

impl From<CallError> for BrowserError {
  fn from(error: CallError) -> Self {
    match error {
      CallError::Gone => Self::Gone,
      refused => Self::Refused(refused.to_string()),
    }
  }
}

/// How the browser runs.
pub struct Options {
  /// Which one. `None` for the one that is installed.
  pub program: Option<PathBuf>,
  /// How long a page may take. Then it is read as it is by that time.
  pub loading: Duration,
  /// It ends when no page was open for this long.
  pub idle: Duration,
  /// Where its profile is made.
  pub profiles: PathBuf,
}

impl Default for Options {
  fn default() -> Self {
    Self {
      program: None,
      loading: LOADING,
      idle: IDLE,
      profiles: std::env::temp_dir(),
    }
  }
}

/// The browser of the whole runner. It is started with the first page, and again with the next one after it has ended.
///
/// Dropping it ends the browser. [`Browser::close`] waits until it is gone.
pub struct Browser {
  options: Options,
  live: tokio::sync::Mutex<Option<(Arc<Live>, JoinHandle<()>)>>,
  places: Arc<Semaphore>,
  /// When the last search was over. Held while one is made: there is only one at a time.
  pub(crate) searched: tokio::sync::Mutex<Option<Instant>>,
  over: CancellationToken,
  _over: DropGuard,
}

/// A browser that runs.
struct Live {
  devtools: Arc<Devtools>,
  port: u16,
  used: Mutex<Used>,
  changed: Notify,
}

#[derive(Default)]
struct Used {
  pages: usize,
  /// Nobody gets it any more.
  ending: bool,
}

impl Live {
  fn used(&self) -> MutexGuard<'_, Used> {
    self.used.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Keeps the browser running.
struct Lease(Arc<Live>);

impl Lease {
  fn of(live: &Arc<Live>) -> Option<Self> {
    let mut used = live.used();
    if used.ending {
      return None;
    }
    used.pages += 1;
    live.changed.notify_one();
    Some(Self(live.clone()))
  }

  fn devtools(&self) -> &Arc<Devtools> {
    &self.0.devtools
  }

  fn port(&self) -> u16 {
    self.0.port
  }
}

impl Drop for Lease {
  fn drop(&mut self) {
    self.0.used().pages -= 1;
    self.0.changed.notify_one();
  }
}

impl Browser {
  pub fn new() -> Arc<Self> {
    Self::with(Options::default())
  }

  pub fn with(options: Options) -> Arc<Self> {
    let over = CancellationToken::new();
    Arc::new(Self {
      options,
      live: tokio::sync::Mutex::default(),
      places: Arc::new(Semaphore::new(PAGES_AT_ONCE)),
      searched: tokio::sync::Mutex::default(),
      over: over.clone(),
      _over: over.drop_guard(),
    })
  }

  /// Ends the browser with everything it started, and removes its profile. Nothing starts it again after that.
  pub async fn close(&self) {
    self.over.cancel();
    if let Some((_, minding)) = self.live.lock().await.take() {
      let _ = minding.await;
    }
  }

  /// Opens an address in a page of its own and waits until it is there and quiet. The page can go to other addresses of
  /// its host, but not away from it, unless to `also`.
  pub async fn open(&self, address: &Url, also: Option<&str>) -> Result<(Page, Arrived), PageError> {
    let zone = page::zone(address).await?;
    let mut again = false;
    loop {
      let place = self.places.clone().acquire_owned().await;
      let place = place.expect("nobody closes the places");
      let page = Page::open(self.lease().await?, place, address, zone, also, self.options.loading).await;
      match page {
        // It died while nobody looked. The next one is started now.
        Err(PageError::Browser(BrowserError::Gone)) if !again => again = true,
        page => {
          let page = page?;
          let arrived = page.go().await?;
          return Ok((page, arrived));
        }
      }
    }
  }

  async fn lease(&self) -> Result<Lease, BrowserError> {
    let mut live = self.live.lock().await;
    if let Some(lease) = live.as_ref().and_then(|(live, _)| Lease::of(live)) {
      return Ok(lease);
    }
    if self.over.is_cancelled() {
      return Err(BrowserError::Gone);
    }
    let (running, profile, devtools, port) = self.start().await?;
    let new = Arc::new(Live {
      devtools: Arc::new(devtools),
      port,
      used: Mutex::default(),
      changed: Notify::new(),
    });
    let lease = Lease::of(&new).expect("it has just begun");
    let minding = mind(new.clone(), running, profile, self.options.idle, self.over.clone());
    *live = Some((new, tokio::spawn(minding)));
    Ok(lease)
  }

  async fn start(&self) -> Result<(Running, Profile, Devtools, u16), BrowserError> {
    let fault = |error: &dyn std::fmt::Display| BrowserError::Start(error.to_string());
    let program = self.options.program.clone().or_else(installed);
    let program = program.filter(|program| program.is_file());
    let program = program.ok_or(BrowserError::NotInstalled)?;
    let profiles = self.options.profiles.clone();
    let profile = spawn_blocking(move || {
      remove_left_over(&profiles);
      Profile::new(&profiles)
    });
    let profile = profile.await.map_err(|error| fault(&error))?;
    let profile = profile.map_err(|error| fault(&error))?;
    let launch = Launch::new(program.clone(), program.parent().unwrap_or(&program));
    let mut running = launch
      .args(arguments(&profile.path))
      .start()
      .map_err(|error| fault(&error))?;

    // It chooses a port itself, and writes it down together with an address that nobody can guess.
    let written = profile.path.join("DevToolsActivePort");
    let deadline = Instant::now() + STARTING;
    let mut why = "it did not say how to reach it".to_owned();
    loop {
      if let Ok(written) = fs::read_to_string(&written)
        && let Some((port, path)) = written.trim_end().split_once('\n')
        && let Ok(port) = port.trim().parse()
      {
        match Devtools::connect(port, path.trim()).await {
          Ok(devtools) => return Ok((running, profile, devtools, port)),
          Err(error) => why = error,
        }
      }
      tokio::select! {
        line = running.next_line() => if !matches!(line, Ok(Some(_))) {
          let exit = running.finish().await;
          return Err(BrowserError::Start(match exit.code {
            Some(code) => format!("it ended with code {code}. {}", exit.errors),
            None => exit.errors,
          }));
        },
        () = sleep(Duration::from_millis(50)) => {}
        () = sleep_until(deadline) => return Err(BrowserError::Start(why)),
      }
    }
  }
}

/// Keeps a browser until nobody has needed it for a while, it dies, or the runner ends. Then nothing of it is left.
async fn mind(live: Arc<Live>, mut running: Running, profile: Profile, idle: Duration, over: CancellationToken) {
  loop {
    let unused = live.used().pages == 0;
    tokio::select! {
      () = over.cancelled() => break,
      () = live.devtools.gone() => break,
      // It says nothing that is for us, but somebody has to read it.
      line = running.next_line() => if !matches!(line, Ok(Some(_))) { break },
      () = live.changed.notified() => {}
      () = sleep(idle), if unused => {
        let mut used = live.used();
        if used.pages == 0 {
          used.ending = true;
          break;
        }
      }
    }
  }
  live.used().ending = true;
  drop(live.devtools.call(None, "Browser.close", json!({})));
  running.finish().await;
  profile.remove().await;
}

fn arguments(profile: &Path) -> Vec<String> {
  let arguments = [
    "--headless=new",
    "--remote-debugging-port=0",
    // It says that it is driven, also to the page.
    "--enable-automation",
    "--no-first-run",
    "--no-default-browser-check",
    "--mute-audio",
    "--deny-permission-prompts",
    "--window-size=1280,1024",
    // The language of Windows would tell something about the person.
    "--lang=en-US",
    // By itself it reaches nothing and looks up no name: no updates, no reports, no check of addresses with its maker.
    // Port 9 throws everything away, and here usually nobody listens at it. A page gets another proxy.
    "--proxy-server=socks5://127.0.0.1:9",
    "--proxy-bypass-list=<-loopback>",
    "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
    "--disable-background-networking",
    "--disable-breakpad",
    "--disable-quic",
    // Calls between browsers would go around the proxy.
    "--webrtc-ip-handling-policy=disable_non_proxied_udp",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    // To no server with the person's Windows sign-in.
    "--auth-server-allowlist=_",
    // Started by an administrator it would start itself again without those rights, and outside of our reach.
    "--do-not-de-elevate",
  ];
  let mut arguments: Vec<_> = arguments.map(Into::into).into();
  arguments.push(format!("--user-data-dir={}", profile.display()));
  arguments
}

/// Edge first: it comes with Windows.
fn installed() -> Option<PathBuf> {
  const PLACES: [(&str, &str); 6] = [
    ("ProgramFiles(x86)", r"Microsoft\Edge\Application\msedge.exe"),
    ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
    ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
    ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
    ("LOCALAPPDATA", r"Google\Chrome\Application\chrome.exe"),
    ("LOCALAPPDATA", r"Microsoft\Edge\Application\msedge.exe"),
  ];
  let places = PLACES
    .iter()
    .filter_map(|(folder, program)| Some(PathBuf::from(std::env::var_os(folder)?).join(program)));
  places
    .filter(|program| program.is_absolute())
    .find(|program| program.is_file())
}

/// The browser's folder, new and empty.
struct Profile {
  path: PathBuf,
  _folder: TempDir,
  /// Open for as long as the folder is used, so that nobody takes it for a left over one.
  held: File,
}

impl Profile {
  fn new(place: &Path) -> io::Result<Self> {
    let folder = tempfile::Builder::new().prefix(PROFILE).tempdir_in(place)?;
    let path = folder.path().to_owned();
    Ok(Self {
      held: File::create(path.join("held"))?,
      _folder: folder,
      path,
    })
  }

  /// What the browser had open is let go a moment after it has ended.
  async fn remove(self) {
    drop(self.held);
    for _ in 0..40 {
      let path = self.path.clone();
      let gone = spawn_blocking(move || fs::remove_dir_all(&path).is_ok() || !path.exists());
      if gone.await.unwrap_or(false) {
        return;
      }
      sleep(Duration::from_millis(100)).await;
    }
    tracing::warn!(path = %self.path.display(), "the browser's folder is still there");
  }
}

fn remove_left_over(place: &Path) {
  let Ok(entries) = fs::read_dir(place) else { return };
  for entry in entries.flatten() {
    let name = entry.file_name();
    let old = || entry.metadata().and_then(|found| found.modified()).ok()?.elapsed().ok();
    if name.to_string_lossy().starts_with(PROFILE) && old().is_some_and(|old| old > LEFT_OVER) {
      // Windows moves no folder in which a file is open, so this only takes one that nobody uses.
      let aside = entry.path().with_extension("old");
      if fs::rename(entry.path(), &aside).is_ok() {
        let _ = fs::remove_dir_all(&aside);
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use std::time::SystemTime;

  use super::*;

  #[test]
  fn web_browser_removes_only_profiles_that_nobody_uses() {
    let place = tempfile::tempdir().unwrap();
    let make = |name: &str, old: bool| {
      let folder = place.path().join(name);
      fs::create_dir(&folder).unwrap();
      let file = File::create(folder.join("held")).unwrap();
      if old {
        // A folder is opened for its time to be changed, which needs a flag of its own on Windows.
        use std::os::windows::fs::OpenOptionsExt;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let open = File::options()
          .write(true)
          .custom_flags(BACKUP_SEMANTICS)
          .open(&folder)
          .unwrap();
        open.set_modified(SystemTime::now() - 2 * LEFT_OVER).unwrap();
      }
      file
    };
    let used = make("simpleharness-browser-used", true);
    drop(make("simpleharness-browser-left", true));
    drop(make("simpleharness-browser-new", false));
    drop(make("something-else", true));
    remove_left_over(place.path());
    let mut names: Vec<_> = fs::read_dir(place.path())
      .unwrap()
      .map(|entry| entry.unwrap().file_name().into_string().unwrap())
      .collect();
    names.sort();
    assert_eq!(
      names,
      [
        "simpleharness-browser-new",
        "simpleharness-browser-used",
        "something-else"
      ]
    );
    drop(used);
  }
}
