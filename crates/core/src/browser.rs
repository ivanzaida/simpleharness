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
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::TaskTracker;
use url::Url;

use crate::process::{Launch, Running};

mod devtools;
mod gate;
mod page;
mod pipe;

use devtools::{CallError, Devtools};
use gate::Gate;
pub use gate::Net;
pub use page::{Arrived, File as WebFile, Page, PageError, Snapshot};

/// More would only slow each other down.
const PAGES_AT_ONCE: usize = 4;
/// From the first byte that goes out until the page is taken as it is.
const LOADING: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(5 * 60);
const STARTING: Duration = Duration::from_secs(20);
const PROFILE: &str = "simpleharness-browser-";
/// What the browser takes for the folder of temporary files, in its profile.
const TEMP: &str = "temp";
/// A profile that nobody uses is left over from a runner that crashed, once it is this old.
const LEFT_OVER: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, thiserror::Error)]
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
  Gate(String),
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
#[derive(Clone)]
pub struct Options {
  /// Which one. `None` for the one that is installed.
  pub program: Option<PathBuf>,
  /// How long it may take until it can be used, and later until it has a new page ready. Then it is ended.
  pub starting: Duration,
  /// How long a page may take. Then it is read as it is by that time.
  pub loading: Duration,
  /// It ends when no page was open for this long.
  pub idle: Duration,
  /// Where its profile is made.
  pub profiles: PathBuf,
  /// Only for tests: a net of their own, in front of the real one.
  pub net: Option<Arc<dyn Net>>,
}

impl Default for Options {
  fn default() -> Self {
    Self {
      program: None,
      starting: STARTING,
      loading: LOADING,
      idle: IDLE,
      profiles: std::env::temp_dir(),
      net: None,
    }
  }
}

/// The browser of the whole runner. It is started with the first page, and again with the next one after it has ended.
///
/// Dropping it ends the browser. [`Browser::close`] waits until it is gone.
pub struct Browser {
  options: Options,
  started: Mutex<Option<Started>>,
  /// Each cares for one browser, from its start until nothing is left of it.
  minding: TaskTracker,
  places: Arc<Semaphore>,
  /// When the last search was over. Held while one is made: there is only one at a time.
  pub(crate) searched: tokio::sync::Mutex<Option<Instant>>,
  over: CancellationToken,
  _over: DropGuard,
}

/// A browser that runs.
struct Live {
  devtools: Arc<Devtools>,
  /// What the browser has instead of a way out of its own.
  _nowhere: Gate,
  used: Mutex<Used>,
  changed: Notify,
}

/// What is known of a browser that was started: nothing yet, that it runs, or why it does not.
type Started = watch::Receiver<Option<Result<Arc<Live>, BrowserError>>>;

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
    if used.ending || live.devtools.is_gone() {
      return None;
    }
    used.pages += 1;
    live.changed.notify_one();
    Some(Self(live.clone()))
  }

  fn devtools(&self) -> &Arc<Devtools> {
    &self.0.devtools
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
      started: Mutex::default(),
      minding: TaskTracker::new(),
      places: Arc::new(Semaphore::new(PAGES_AT_ONCE)),
      searched: tokio::sync::Mutex::default(),
      over: over.clone(),
      _over: over.drop_guard(),
    })
  }

  /// Ends the browser with everything it started, and removes its profile. Nothing starts it again after that.
  pub async fn close(&self) {
    {
      // A start is under way by now, and waited for below, or there is none.
      let _started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
      self.over.cancel();
    }
    self.minding.close();
    self.minding.wait().await;
  }

  /// Opens an address in a page of its own and waits until it is there and quiet. The page can go to other addresses of
  /// its host, but not away from it, unless to `also`.
  pub async fn open(&self, address: &Url, also: Option<&str>) -> Result<(Page, Arrived), PageError> {
    let net = &self.options.net;
    let way = page::way(address, net.as_deref()).await?;
    let mut again = false;
    loop {
      let place = self.places.clone().acquire_owned().await;
      let place = place.expect("nobody closes the places");
      let lease = self.lease().await?;
      let gate = Gate::open(Some(way.clone()), net.clone()).await;
      let gate = gate.map_err(|error| BrowserError::Gate(error.to_string()))?;
      let devtools = lease.devtools().clone();
      let page = Page::open(lease, place, gate, address, also, self.options.loading);
      let page = timeout(self.options.starting, page).await.unwrap_or_else(|_| {
        // It runs and does not answer. Every other call would wait for it too.
        devtools.end();
        Err(BrowserError::Gone.into())
      });
      match page {
        // It died, perhaps while nobody looked. The next one is started now.
        Err(PageError::Browser(BrowserError::Gone)) if !again => again = true,
        page => {
          let page = page?;
          let arrived = page.go().await?;
          return Ok((page, arrived));
        }
      }
    }
  }

  /// The browser that runs, or a new one. It is started by a task of its own: whoever stops waiting for it leaves nothing
  /// half done behind, and the next one gets it.
  async fn lease(&self) -> Result<Lease, BrowserError> {
    loop {
      let mut started = self.started()?;
      let ready = started.wait_for(Option::is_some).await.map(|ready| ready.clone());
      match ready.ok().flatten().unwrap_or(Err(BrowserError::Gone)) {
        Ok(live) => {
          if let Some(lease) = Lease::of(&live) {
            return Ok(lease);
          }
        }
        Err(error) => {
          self.forget(&started);
          return Err(error);
        }
      }
      // It is about to end.
      self.forget(&started);
    }
  }

  fn started(&self) -> Result<Started, BrowserError> {
    let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
    if self.over.is_cancelled() {
      return Err(BrowserError::Gone);
    }
    let started = started.get_or_insert_with(|| {
      let (tell, started) = watch::channel(None);
      self.minding.spawn(run(self.options.clone(), self.over.clone(), tell));
      started
    });
    Ok(started.clone())
  }

  /// The next call starts another one.
  fn forget(&self, ended: &Started) {
    let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
    if started.as_ref().is_some_and(|started| started.same_channel(ended)) {
      *started = None;
    }
  }
}

/// One browser from its start to its end, and then its folder.
async fn run(options: Options, over: CancellationToken, tell: watch::Sender<Option<Result<Arc<Live>, BrowserError>>>) {
  let fault = |error: &dyn std::fmt::Display| BrowserError::Start(error.to_string());
  let Options {
    starting,
    idle,
    profiles,
    net,
    ..
  } = options;
  let program = options.program.or_else(installed).filter(|program| program.is_file());
  let Some(program) = program else {
    tell.send_replace(Some(Err(BrowserError::NotInstalled)));
    return;
  };
  let profile = spawn_blocking(move || {
    remove_left_over(&profiles);
    Profile::new(&profiles)
  });
  let profile = match profile.await.map_err(io::Error::other).flatten() {
    Ok(profile) => profile,
    Err(error) => {
      tell.send_replace(Some(Err(fault(&error))));
      return;
    }
  };
  let started = tokio::select! {
    biased;
    () = over.cancelled() => Err(BrowserError::Gone),
    started = start(program, &profile.path, starting, net) => started,
  };
  match started {
    Ok((running, devtools, nowhere)) => {
      let live = Arc::new(Live {
        devtools: Arc::new(devtools),
        _nowhere: nowhere,
        used: Mutex::default(),
        changed: Notify::new(),
      });
      tell.send_replace(Some(Ok(live.clone())));
      mind(&live, running, idle, over).await;
    }
    Err(error) => drop(tell.send_replace(Some(Err(error)))),
  }
  profile.remove().await;
}

async fn start(
  program: PathBuf,
  profile: &Path,
  starting: Duration,
  net: Option<Arc<dyn Net>>,
) -> Result<(Running, Devtools, Gate), BrowserError> {
  let fault = |error: &dyn std::fmt::Display| BrowserError::Start(error.to_string());
  let nowhere = Gate::open(None, net).await.map_err(|error| fault(&error))?;
  let (ours, theirs) = pipe::pipes().await.map_err(|error| fault(&error))?;
  let temp = profile.join(TEMP);
  let launch = Launch::new(program.clone(), program.parent().unwrap_or(&program))
    // Edge 159 leaves an empty folder `Importer_0_4` among the temporary files each time.
    .env("TEMP", &temp)
    .env("TMP", &temp)
    // Windows sets it for some programs. Edge then starts itself a second time without it, and that one has no pipes.
    .hide_env("__COMPAT_LAYER")
    .args(theirs.arguments())
    .args(arguments(profile, nowhere.port()));
  let running = theirs.lend(|| launch.start()).map_err(|error| fault(&error))?;
  let running = running.map_err(|error| fault(&error))?;
  let devtools = Devtools::on(ours.to, ours.from);

  let ready = timeout(starting, devtools.call(None, "Browser.getVersion", json!({}))).await;
  let why = match ready {
    Ok(Ok(_)) => return Ok((running, devtools, nowhere)),
    Ok(Err(CallError::Gone)) => {
      let exit = running.finish().await;
      match exit.code {
        Some(code) => format!("it ended with code {code}. {}", exit.errors),
        None => exit.errors,
      }
    }
    Ok(Err(refused)) => refused.to_string(),
    Err(_) => format!("it did not answer within {} seconds", starting.as_secs()),
  };
  Err(BrowserError::Start(why))
}

/// Keeps a browser until nobody has needed it for a while, it dies, or the runner ends.
async fn mind(live: &Live, mut running: Running, idle: Duration, over: CancellationToken) {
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
  live.devtools.end();
}

fn arguments(profile: &Path, nowhere: u16) -> Vec<String> {
  let arguments = [
    "--headless=new",
    // It says that it is driven, also to the page.
    "--enable-automation",
    "--no-first-run",
    "--no-default-browser-check",
    "--mute-audio",
    "--deny-permission-prompts",
    "--window-size=1280,1024",
    // The language of Windows would tell something about the person.
    "--lang=en-US",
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
    // Edge would ask its maker about pages, and look for screens in the house. Its settings for the first are not heeded
    // when they stand in a new profile. Seen with Edge 159 on 2026-12-22, like all that `docs/tools/web.md` says of it.
    //
    // The last one would leave a value or two in the registry with each start, below `Edge\PrefsEnclave`. What Edge still
    // writes there only takes the place of what it, or the person's own Edge, wrote the last time: the hashes below
    // `Edge\PreferenceMACs\Default`, and in `EdgeUpdate\ClientState` when it ran and a random number of its own.
    "--disable-features=msSmartScreenProtection,MediaRouter,msEdgeEnclavePrefsBasic",
    // As programs for testing pages have it. Otherwise Windows gets a list for the taskbar for each new profile, and keeps
    // it for good in `Recent\CustomDestinations`.
    "--test-type=webdriver",
    // Started by an administrator it would start itself again without those rights, and outside of our reach.
    "--do-not-de-elevate",
  ];
  let mut arguments: Vec<_> = arguments.map(Into::into).into();
  arguments.push(format!("--user-data-dir={}", profile.display()));
  // What it asks for by itself, updates and reports, ends at a gate that lets nothing through. A page gets another one.
  arguments.push(format!("--proxy-server=socks5://127.0.0.1:{nowhere}"));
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

/// The browser's folder, new and with nothing in it that the browser would read.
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
    fs::create_dir(path.join(TEMP))?;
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
  /// Options with a program that is there and cannot be started, which gives another error than being over.
  fn with_nothing_to_start(place: &Path) -> Options {
    let program = place.join("browser.exe");
    fs::write(&program, "no program").unwrap();
    Options {
      program: Some(program),
      profiles: place.into(),
      ..Options::default()
    }
  }

  #[tokio::test]
  async fn web_browser_is_not_started_once_it_was_closed() {
    let place = tempfile::tempdir().unwrap();
    let options = with_nothing_to_start(place.path());
    // Without a place for its folder already the first step of a start fails.
    let browser = Browser::with(Options {
      profiles: place.path().join("missing"),
      ..options.clone()
    });
    let error = browser.lease().await.err().unwrap();
    assert!(matches!(error, BrowserError::Start(_)), "{error}");
    browser.close().await;
    let error = browser.lease().await.err().unwrap();
    assert!(matches!(error, BrowserError::Gone), "{error}");

    // Nor if that comes while the start is prepared, however often it is tried.
    let over = CancellationToken::new();
    over.cancel();
    for _ in 0..40 {
      let (tell, started) = watch::channel(None);
      run(options.clone(), over.clone(), tell).await;
      let told = started.borrow().clone().unwrap().err();
      assert!(matches!(told, Some(BrowserError::Gone)), "{told:?}");
    }
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 1);
  }

  #[tokio::test]
  async fn web_browser_that_falls_silent_is_ended_and_blocks_nobody() {
    let place = tempfile::tempdir().unwrap();
    let browser = Browser::with(Options {
      starting: Duration::from_millis(50),
      ..with_nothing_to_start(place.path())
    });
    let ((to, _hears), (_says, from)) = (tokio::io::duplex(1024), tokio::io::duplex(1024));
    let live = Arc::new(Live {
      devtools: Arc::new(Devtools::on(to, from)),
      _nowhere: Gate::open(None, None).await.unwrap(),
      used: Mutex::default(),
      changed: Notify::new(),
    });
    let (_tell, started) = watch::channel(Some(Ok(live.clone())));
    *browser.started.lock().unwrap() = Some(started);

    let address = Url::parse("http://127.0.0.1:1/").unwrap();
    // More than there are places.
    let calls = (0..=PAGES_AT_ONCE).map(|_| browser.open(&address, None));
    let answers = timeout(Duration::from_secs(20), futures_util::future::join_all(calls)).await;
    for answer in answers.expect("nobody waits for ever") {
      // The next one was tried at once.
      let error = answer.err().unwrap();
      assert!(matches!(error, PageError::Browser(BrowserError::Start(_))), "{error}");
    }
    assert!(live.devtools.is_gone());
    assert_eq!(live.used().pages, 0);
    assert_eq!(browser.places.available_permits(), PAGES_AT_ONCE);
  }

  fn browser_in(profiles: &Path) -> Arc<Browser> {
    Browser::with(Options {
      profiles: profiles.into(),
      ..Options::default()
    })
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_browser_that_died_is_started_again() {
    let place = tempfile::tempdir().unwrap();
    let browser = browser_in(place.path());
    let crash = async |lease: &Lease| {
      let crash = lease.devtools().call(None, "Browser.crash", json!({}));
      assert!(matches!(crash.await, Err(CallError::Gone)));
    };
    // While nobody looks.
    crash(&browser.lease().await.unwrap()).await;

    // And in the middle of a page that never answers.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = Url::parse(&format!("http://{}/", silent.local_addr().unwrap())).unwrap();
    let asked = async {
      let asked = silent.accept().await.unwrap();
      crash(&browser.lease().await.unwrap()).await;
      asked
    };
    let (opened, _asked) = tokio::join!(browser.open(&address, None), asked);
    let error = opened.err().unwrap().to_string();
    assert!(error.contains("Call the tool again"), "{error}");
    browser.lease().await.unwrap();
    browser.close().await;
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
  }

  /// Which rests on where the browser writes the number of an answer.
  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_browser_says_which_answer_was_too_long() {
    let place = tempfile::tempdir().unwrap();
    let browser = browser_in(place.path());
    let lease = browser.lease().await.unwrap();
    let devtools = lease.devtools();
    let target = devtools.call(None, "Target.createTarget", json!({"url": "about:blank"}));
    let target = target.await.unwrap()["targetId"].take();
    let attach = json!({"targetId": target, "flatten": true});
    let attached = devtools.call(None, "Target.attachToTarget", attach).await.unwrap();
    let evaluate = async |script: &str| {
      let script = json!({"expression": script});
      let ran = devtools.call(attached["sessionId"].as_str(), "Runtime.evaluate", script);
      timeout(Duration::from_secs(20), ran).await.expect("an answer")
    };
    // As long as the longest page that is read, and then too long.
    let long = evaluate("'ж'.repeat(3_000_000)").await.unwrap();
    assert_eq!(long["result"]["value"].as_str().unwrap().len(), 6_000_000);
    let error = evaluate("'ж'.repeat(6_000_000)").await.unwrap_err();
    assert!(matches!(error, CallError::TooLong { .. }), "{error}");
    assert_eq!(evaluate("1 + 1").await.unwrap()["result"]["value"], 2);
  }

  /// One of these tests in a program of its own, which has these variables.
  fn passes_with<'a>(test: &str, variables: impl IntoIterator<Item = (&'a str, &'a Path)>) {
    let itself = std::process::Command::new(std::env::current_exe().unwrap())
      .args(["--ignored", "--exact", &format!("browser::tests::{test}")])
      .envs(variables)
      .output()
      .unwrap();
    let said = String::from_utf8_lossy(&itself.stdout);
    assert!(itself.status.success() && said.contains("1 passed"), "{said}");
  }

  /// Edge starts itself anew when Windows has set this, and the second one would have no pipes.
  #[test]
  #[ignore = "needs a browser"]
  fn live_web_browser_starts_under_a_compatibility_layer() {
    let layer = ("__COMPAT_LAYER", "DetectorsAppHealth".as_ref());
    passes_with("live_web_browser_that_died_is_started_again", [layer]);
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_browser_that_has_started_leaves_nothing_behind() {
    let place = tempfile::tempdir().unwrap();
    let began = SystemTime::now();
    let browser = browser_in(place.path());
    browser.lease().await.unwrap();
    let profile = fs::read_dir(place.path()).unwrap().next().unwrap().unwrap();
    // It has done all that belongs to a start when it makes the folder that it leaves behind.
    let has_folder = || {
      let mut temporary = fs::read_dir(profile.path().join(TEMP)).unwrap().flatten();
      temporary.any(|entry| entry.path().is_dir())
    };
    let made = async {
      while !has_folder() {
        sleep(Duration::from_millis(50)).await;
      }
    };
    timeout(Duration::from_secs(20), made)
      .await
      .expect("a folder of Edge's");
    browser.close().await;
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);

    // Nor does Windows keep a list for the taskbar with this profile in it.
    let lists =
      PathBuf::from(std::env::var_os("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent\CustomDestinations");
    let name = profile.file_name().into_string().unwrap();
    let name: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for list in fs::read_dir(lists).unwrap().flatten() {
      if list
        .metadata()
        .and_then(|list| list.modified())
        .is_ok_and(|written| written >= began)
      {
        let list = fs::read(list.path()).unwrap_or_default();
        assert!(!list.windows(name.len()).any(|part| part == name));
      }
    }
  }

  #[test]
  #[ignore = "needs a browser"]
  fn live_web_browser_leaves_nothing_among_the_temporary_files() {
    let temp = tempfile::tempdir().unwrap();
    let variables = ["TEMP", "TMP"].map(|name| (name, temp.path()));
    passes_with("live_web_browser_that_has_started_leaves_nothing_behind", variables);
    let left: Vec<_> = fs::read_dir(temp.path()).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_browser_that_nobody_waits_for_leaves_nothing_behind() {
    let place = tempfile::tempdir().unwrap();
    let left = || fs::read_dir(place.path()).unwrap().count();
    // The browser has written something beside our own file and folder, and still holds it.
    let begun = async || {
      let files = |profile: fs::DirEntry| fs::read_dir(profile.path()).map_or(0, Iterator::count);
      while !fs::read_dir(place.path())
        .unwrap()
        .flatten()
        .any(|profile| files(profile) > 2)
      {
        tokio::task::yield_now().await;
      }
    };
    let browser = browser_in(place.path());
    // Stopped in the middle of the start, and the runner ends.
    tokio::select! {
      _ = browser.lease() => panic!("so quick"),
      () = begun() => {}
    }
    browser.close().await;
    assert_eq!(left(), 0);

    // Stopped, and the next one gets what was begun.
    let browser = browser_in(place.path());
    tokio::select! {
      _ = browser.lease() => panic!("so quick"),
      () = begun() => {}
    }
    browser.lease().await.unwrap();
    assert_eq!(left(), 1);
    browser.close().await;
    assert_eq!(left(), 0);
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_browser_that_does_not_answer_leaves_nothing_behind() {
    let place = tempfile::tempdir().unwrap();
    let browser = Browser::with(Options {
      starting: Duration::from_millis(100),
      profiles: place.path().into(),
      ..Options::default()
    });
    for _ in 0..2 {
      let error = browser.lease().await.err().unwrap().to_string();
      assert!(error.contains("it did not answer within"), "{error}");
    }
    browser.close().await;
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
  }
}
