use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;
use tokio::sync::{Notify, Semaphore, watch};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::TaskTracker;
use url::Url;

use crate::process::{Launch, Running};
use crate::tools::replacement::{is_held, open_alone};

mod clock;
mod context;
mod devtools;
pub(crate) mod gate;
mod page;
mod pipe;
mod script;
mod silence;
mod tab;

pub use clock::Clock;
use devtools::{CallError, Devtools};
use gate::Gate;
pub use gate::{Net, says_it_is_here};
pub use page::{Arrived, File as WebFile, Page, PageError, Snapshot};
pub use script::{NewProblem, Said, Script, Wrong};
pub use tab::{Button, Choice, Click, Fault, Held, Host, OfTheBrowser, Picture, Pressed, Source, Tab, Target};

const PAGES_AT_ONCE: usize = 4;
const LOADING: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(5 * 60);
const STARTING: Duration = Duration::from_secs(20);
const PROFILE: &str = "simpleharness-browser-";
const TEMP: &str = "temp";
const LEFT_OVER: Duration = Duration::from_secs(10 * 60);
const LETTING_GO: Duration = Duration::from_secs(2 * 60);
/// Whoever closes the runner waits for it.
const LETTING_GO_AT_THE_END: Duration = Duration::from_secs(4);
/// For each page and for each part of the browser. A page that wants more breaks, and nothing else does.
const MEMORY_OF_EACH: usize = 2 << 30;

#[derive(Clone, Debug, thiserror::Error)]
pub enum BrowserError {
  #[error(
    "There is no browser to read the web with. Tell the user to install Microsoft Edge or Google Chrome, or use web_fetch for a plain page."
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

#[derive(Clone)]
pub struct Options {
  pub program: Option<PathBuf>,
  /// It counts for each new page too: a browser that needs longer to have one ready is ended.
  pub starting: Duration,
  pub loading: Duration,
  pub idle: Duration,
  pub profiles: PathBuf,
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

/// As far as one yes goes: also from `http` to `https`.
pub fn is_same_site(one: &Url, other: &Url) -> bool {
  page::Site { asked: one.clone() }.holds(other)
}

pub struct Browser {
  options: Options,
  started: Mutex<Option<Started>>,
  minding: TaskTracker,
  places: Arc<Semaphore>,
  over: CancellationToken,
  _over: DropGuard,
}

struct Live {
  devtools: Arc<Devtools>,
  nowhere: Gate,
  used: Mutex<Used>,
  changed: Notify,
}

type Started = watch::Receiver<Option<Result<Arc<Live>, BrowserError>>>;

#[derive(Default)]
struct Used {
  pages: usize,
  ending: bool,
}

impl Live {
  fn used(&self) -> MutexGuard<'_, Used> {
    self.used.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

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

  pub(crate) fn net(&self) -> Option<&dyn Net> {
    self.options.net.as_deref()
  }

  pub fn with(options: Options) -> Arc<Self> {
    let over = CancellationToken::new();
    Arc::new(Self {
      options,
      started: Mutex::default(),
      minding: TaskTracker::new(),
      places: Arc::new(Semaphore::new(PAGES_AT_ONCE)),
      over: over.clone(),
      _over: over.drop_guard(),
    })
  }

  pub async fn close(&self) {
    {
      // With the lock held, a start is either under way by now, and waited for below, or never comes.
      let _started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
      self.over.cancel();
    }
    self.minding.close();
    self.minding.wait().await;
  }

  pub(crate) async fn without_browser(&self, address: &Url) -> Result<Option<Vec<std::net::SocketAddr>>, PageError> {
    if self
      .options
      .program
      .clone()
      .or_else(installed)
      .is_some_and(|program| program.is_file())
    {
      return Ok(None);
    }
    let net = self.options.net.as_deref();
    let (_, addresses) = page::route(address, net).await?;
    let port = address.port_or_known_default().unwrap_or(80);
    let sockets = addresses.into_iter().map(|ip| {
      let socket = std::net::SocketAddr::new(ip, port);
      let mut target = net.map_or(socket, |net| net.reach(socket));
      if target.port() == port {
        target.set_port(0);
      }
      target
    });
    Ok(Some(sockets.collect()))
  }

  /// The page may go to other addresses of its host, and to no other host.
  pub async fn open(&self, address: &Url) -> Result<(Page, Arrived), PageError> {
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
      let page = Page::open(lease, place, gate, address, self.options.loading);
      match self.answers(&devtools, page).await {
        Err(PageError::Browser(BrowserError::Gone)) if !again => again = true,
        page => {
          let page = page?;
          let arrived = page.go().await?;
          return Ok((page, arrived));
        }
      }
    }
  }

  /// One that runs and does not answer is ended. Every other call would wait for it too.
  async fn answers<T, E: From<BrowserError>>(
    &self,
    devtools: &Devtools,
    call: impl Future<Output = Result<T, E>>,
  ) -> Result<T, E> {
    timeout(self.options.starting, call).await.unwrap_or_else(|_| {
      devtools.end();
      Err(BrowserError::Gone.into())
    })
  }

  /// The start is a task of its own: whoever stops waiting for it leaves nothing half done behind.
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

  fn forget(&self, ended: &Started) {
    let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
    if started.as_ref().is_some_and(|started| started.same_channel(ended)) {
      *started = None;
    }
  }
}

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
        nowhere,
        used: Mutex::default(),
        changed: Notify::new(),
      });
      tell.send_replace(Some(Ok(live.clone())));
      mind(&live, running, idle, &over).await;
    }
    Err(error) => drop(tell.send_replace(Some(Err(error)))),
  }
  profile.remove(&over).await;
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
    .memory_of_each(MEMORY_OF_EACH)
    .args(arguments(profile, nowhere.port()));
  let running = theirs.start(launch).map_err(|error| fault(&error))?;
  let mut running = running.map_err(|error| fault(&error))?;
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

async fn mind(live: &Live, mut running: Running, idle: Duration, over: &CancellationToken) {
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
    // WebRTC would go around the proxy.
    "--webrtc-ip-handling-policy=disable_non_proxied_udp",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    // `_` is no server, so none gets the person's Windows sign-in.
    "--auth-server-allowlist=_",
    // Edge 159 would ask its maker about pages, look for screens in the house and leave values in the registry with
    // each start. Its setting against the first is not heeded in a new profile.
    "--disable-features=msSmartScreenProtection,MediaRouter,msEdgeEnclavePrefsBasic",
    // Otherwise Windows gets a list for the taskbar for each new profile, and keeps it for good.
    "--test-type=webdriver",
    // On a Mac it would ask the person for the key to the passwords that they have saved.
    "--use-mock-keychain",
    // Started by an administrator it would start itself again without those rights, and outside of our reach.
    "--do-not-de-elevate",
  ];
  let mut arguments: Vec<_> = arguments.map(Into::into).into();
  arguments.push(format!("--user-data-dir={}", profile.display()));
  // Updates and reports of its own end at this gate, which lets nothing through. Each page gets another one.
  arguments.push(format!("--proxy-server=socks5://127.0.0.1:{nowhere}"));
  arguments
}

#[cfg(target_os = "macos")]
fn installed() -> Option<PathBuf> {
  const PROGRAMS: [&str; 2] = [
    "Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  ];
  let folders = [Some(PathBuf::from("/")), std::env::home_dir()];
  let mut places = PROGRAMS
    .iter()
    .flat_map(|program| folders.iter().flatten().map(move |folder| folder.join(program)));
  places.find(|program| program.is_file())
}

#[cfg(windows)]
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

struct Profile {
  path: PathBuf,
  _folder: TempDir,
  /// Open for as long as the folder is used: otherwise another runner takes it for a left over one and removes it.
  held: File,
}

impl Profile {
  fn new(place: &Path) -> io::Result<Self> {
    let folder = tempfile::Builder::new().prefix(PROFILE).tempdir_in(place)?;
    let path = folder.path().to_owned();
    fs::create_dir(path.join(TEMP))?;
    Ok(Self {
      held: hold(&path)?,
      _folder: folder,
      path,
    })
  }

  /// What the browser had open is let go a moment after it has ended, and on a busy computer that is a long one.
  async fn remove(self, over: &CancellationToken) {
    drop(self.held);
    let goes = async {
      let mut pause = Duration::from_millis(100);
      loop {
        let path = self.path.clone();
        let gone = spawn_blocking(move || fs::remove_dir_all(&path).is_ok() || !path.exists());
        if gone.await.unwrap_or(false) {
          return;
        }
        sleep(pause).await;
        pause = (pause * 11 / 10).min(Duration::from_secs(1));
      }
    };
    let at_the_end = async {
      over.cancelled().await;
      sleep(LETTING_GO_AT_THE_END).await;
    };
    tokio::select! {
      () = goes => return,
      () = at_the_end => {}
      () = sleep(LETTING_GO) => {}
    }
    tracing::warn!(path = %self.path.display(), "the browser's folder is still there");
  }
}

fn hold(profile: &Path) -> io::Result<File> {
  open_alone(
    &profile.join("held"),
    File::options().write(true).create(true).truncate(false),
  )
}

fn remove_left_over(place: &Path) {
  let Ok(entries) = fs::read_dir(place) else { return };
  for entry in entries.flatten() {
    let name = entry.file_name();
    let old = || entry.metadata().and_then(|found| found.modified()).ok()?.elapsed().ok();
    if name.to_string_lossy().starts_with(PROFILE) && old().is_some_and(|old| old > LEFT_OVER) {
      // Windows moves no folder in which a file is open, but a Mac does.
      if hold(&entry.path()).is_err_and(|error| is_held(&error)) {
        continue;
      }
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

  use serde_json::Value;
  use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

  use super::*;
  use crate::test_files::nobody_changes;

  #[test]
  fn web_browser_removes_only_profiles_that_nobody_uses() {
    let place = tempfile::tempdir().unwrap();
    let make = |name: &str, old: bool| {
      let folder = place.path().join(name);
      fs::create_dir(&folder).unwrap();
      let file = hold(&folder).unwrap();
      if old {
        open_folder(&folder)
          .set_modified(SystemTime::now() - 2 * LEFT_OVER)
          .unwrap();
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

  #[cfg(windows)]
  fn open_folder(folder: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let mut open = File::options();
    open.write(true).custom_flags(BACKUP_SEMANTICS).open(folder).unwrap()
  }

  #[cfg(not(windows))]
  fn open_folder(folder: &Path) -> File {
    File::open(folder).unwrap()
  }

  #[tokio::test]
  async fn web_browser_removes_its_folder_also_if_that_is_let_go_late() {
    const LATER_THAN_AT_THE_END: Duration = Duration::from_secs(5);
    let place = tempfile::tempdir().unwrap();
    let profile = || {
      let profile = Profile::new(place.path()).unwrap();
      let cookies = profile.path.join("cookies");
      fs::write(&cookies, "").unwrap();
      (profile.path.clone(), profile, nobody_changes(&cookies))
    };
    let (its_path, late, let_go_late) = profile();
    let runs = CancellationToken::new();
    let lets_go = async {
      sleep(LATER_THAN_AT_THE_END).await;
      drop(let_go_late);
    };
    let (path_at_the_end, never, _never_let_go) = profile();
    let ends = CancellationToken::new();
    ends.cancel();
    let removed = async { tokio::join!(late.remove(&runs), lets_go, never.remove(&ends)) };
    timeout(Duration::from_secs(60), removed)
      .await
      .expect("nobody waits for ever");
    assert!(!its_path.exists() && path_at_the_end.exists());
  }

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
    let browser = Browser::with(Options {
      profiles: place.path().join("missing"),
      ..options.clone()
    });
    let error = browser.lease().await.err().unwrap();
    assert!(matches!(error, BrowserError::Start(_)), "{error}");
    browser.close().await;
    let error = browser.lease().await.err().unwrap();
    assert!(matches!(error, BrowserError::Gone), "{error}");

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

  async fn live_on(to: DuplexStream, from: DuplexStream) -> Arc<Live> {
    Arc::new(Live {
      devtools: Arc::new(Devtools::on(to, from)),
      nowhere: Gate::open(None, None).await.unwrap(),
      used: Mutex::default(),
      changed: Notify::new(),
    })
  }

  #[tokio::test]
  async fn web_browser_that_falls_silent_is_ended_and_blocks_nobody() {
    let place = tempfile::tempdir().unwrap();
    let browser = Browser::with(Options {
      starting: Duration::from_millis(50),
      ..with_nothing_to_start(place.path())
    });
    let ((to, _hears), (_says, from)) = (tokio::io::duplex(1024), tokio::io::duplex(1024));
    let live = live_on(to, from).await;
    let (_tell, started) = watch::channel(Some(Ok(live.clone())));
    *browser.started.lock().unwrap() = Some(started);

    let address = Url::parse("http://127.0.0.1:1/").unwrap();
    let calls = (0..=PAGES_AT_ONCE).map(|_| browser.open(&address));
    let answers = timeout(Duration::from_secs(20), futures_util::future::join_all(calls)).await;
    for answer in answers.expect("nobody waits for ever") {
      let error = answer.err().unwrap();
      assert!(matches!(error, PageError::Browser(BrowserError::Start(_))), "{error}");
    }
    assert!(live.devtools.is_gone());
    assert_eq!(live.used().pages, 0);
    assert_eq!(browser.places.available_permits(), PAGES_AT_ONCE);
  }

  #[tokio::test]
  async fn web_browser_that_falls_silent_before_a_script_begins_is_ended() {
    let place = tempfile::tempdir().unwrap();
    let browser = Browser::with(Options {
      starting: Duration::from_millis(500),
      ..with_nothing_to_start(place.path())
    });
    let ((to, hears), (mut says, from)) = (tokio::io::duplex(1024), tokio::io::duplex(1024));
    let live = live_on(to, from).await;
    let (_tell, started) = watch::channel(Some(Ok(live.clone())));
    *browser.started.lock().unwrap() = Some(started);
    let answering = tokio::spawn(async move {
      let mut hears = BufReader::new(hears);
      let mut call = Vec::new();
      while let Ok(1..) = hears.read_until(0, &mut call).await {
        let said: Value = serde_json::from_slice(call.strip_suffix(&[0]).unwrap()).unwrap();
        if said["method"] != "Runtime.callFunctionOn" {
          let answer = json!({"id": said["id"], "result": {}}).to_string() + "\0";
          says.write_all(answer.as_bytes()).await.unwrap();
        }
        call.clear();
      }
    });
    let script = Script::open(&browser).await.unwrap();
    let started = timeout(Duration::from_secs(20), script.start(&browser, "show(1);", &[1])).await;
    let started = started.expect("nobody waits for ever");
    assert_eq!(started, Err(Wrong::Browser(BrowserError::Gone.to_string())));
    assert!(live.devtools.is_gone());
    answering.await.unwrap();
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
    crash(&browser.lease().await.unwrap()).await;

    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = Url::parse(&format!("http://{}/", silent.local_addr().unwrap())).unwrap();
    let asked = async {
      let asked = silent.accept().await.unwrap();
      crash(&browser.lease().await.unwrap()).await;
      asked
    };
    let (opened, _asked) = tokio::join!(browser.open(&address), asked);
    let error = opened.err().unwrap().to_string();
    assert!(error.contains("Call the tool again"), "{error}");
    browser.lease().await.unwrap();
    browser.close().await;
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
  }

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
    let long = evaluate("'ж'.repeat(3_000_000)").await.unwrap();
    assert_eq!(long["result"]["value"].as_str().unwrap().len(), 6_000_000);
    let error = evaluate("'ж'.repeat(6_000_000)").await.unwrap_err();
    assert!(matches!(error, CallError::TooLong { .. }), "{error}");
    assert_eq!(evaluate("1 + 1").await.unwrap()["result"]["value"], 2);
  }

  fn passes_with<'a>(test: &str, variables: impl IntoIterator<Item = (&'a str, &'a Path)>) {
    let itself = std::process::Command::new(std::env::current_exe().unwrap())
      .args(["--ignored", "--exact", &format!("browser::tests::{test}")])
      .envs(variables)
      .output()
      .unwrap();
    let said = String::from_utf8_lossy(&itself.stdout);
    assert!(itself.status.success() && said.contains("1 passed"), "{said}");
  }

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
    // Edge makes this folder when all else that belongs to a start is done.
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
    tokio::select! {
      _ = browser.lease() => panic!("so quick"),
      () = begun() => {}
    }
    browser.close().await;
    assert_eq!(left(), 0);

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
