//! With the engine of Edge that this PC has, a folder of the test's own and pages of a server that the test runs. Its window
//! stands past every screen.

use std::env;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::MouseButton;
use simpleharness::web::Page;
use simpleharness::web::pages::OfChat;
use simpleharness::web::system::Browser;
use simpleharness_ui::screen::until_within;
use tempfile::TempDir;
use url::Url;

use super::site::Site;
use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::words;

const PATIENCE: Duration = Duration::from_secs(40);
const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);

/// Each takes as many programs as a browser does.
fn one_at_a_time() -> MutexGuard<'static, ()> {
  static ONE: Mutex<()> = Mutex::new(());
  static STAYS_HERE: Once = Once::new();
  STAYS_HERE.call_once(|| {
    // SAFETY: Windows keeps the variables itself, and has a lock for them.
    unsafe {
      env::set_var(
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "--host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost\"",
      );
    }
  });
  ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Folder(Option<TempDir>);

impl Folder {
  fn new() -> Self {
    Self(Some(tempfile::tempdir().unwrap()))
  }

  fn path(&self) -> &Path {
    self.0.as_ref().unwrap().path()
  }

  fn browser(&self, stage: &Stage) -> Arc<Browser> {
    browser_in(&self.path().join("web"), stage)
  }
}

impl Drop for Folder {
  /// What still runs holds on to its files.
  fn drop(&mut self) {
    let folder = self.0.take().unwrap().keep();
    let began = Instant::now();
    while std::fs::remove_dir_all(&folder).is_err() && folder.exists() {
      if began.elapsed() > PATIENCE {
        assert!(thread::panicking(), "a browser still runs in {}", folder.display());
        return;
      }
      thread::sleep(Duration::from_millis(50));
    }
  }
}

fn browser_in(folder: &Path, stage: &Stage) -> Arc<Browser> {
  Arc::new(Browser::new(
    folder.to_owned(),
    stage.clock.clone(),
    words().clone(),
    stage.runtime(),
  ))
}

struct Window<'s> {
  screen: Screen<'s>,
}

impl<'s> Window<'s> {
  fn on(stage: &'s Stage, browser: &Arc<Browser>) -> Self {
    let mut screen = Screen::browsing(stage, browser.clone());
    screen.open(CSV);
    screen.click("open-browser");
    Self { screen }
  }

  #[track_caller]
  fn until(&mut self, what: &str, holds: impl FnMut(&mut Screen<'s>) -> bool) {
    until_within(&mut self.screen, PATIENCE, what, holds);
  }

  #[track_caller]
  fn goes_to(&mut self, address: &str, title: &str) {
    self.screen.click("browser-address");
    self.screen.key("Ctrl+A");
    self.screen.write(address);
    self.screen.key("Enter");
    self.is_called(title);
  }

  #[track_caller]
  fn is_called(&mut self, title: &str) {
    self.until(&format!("the page is called {title}"), |screen| {
      self::title(screen) == title
    });
  }

  /// A page that was only just drawn takes a moment to be led the pointer.
  #[track_caller]
  fn presses_until(&mut self, (x, y): (f32, f32), what: &str, mut holds: impl FnMut(&mut Screen<'s>) -> bool) {
    let began = Instant::now();
    loop {
      let page = self.screen.bounds("browser-page");
      self.screen.click_at(page.x + x, page.y + y, MouseButton::Left, 1);
      for _ in 0..25 {
        self.screen.turn();
        if holds(&mut self.screen) {
          return;
        }
        thread::sleep(Duration::from_millis(20));
      }
      assert!(
        began.elapsed() < PATIENCE,
        "still not: {what}\n{}",
        self.screen.outline()
      );
    }
  }

  fn tabs(&self) -> usize {
    of_chat(&self.screen).tabs().get_untracked().len()
  }

  fn has_picture(&mut self, name: &str) {
    if env::var_os("SIMPLEHARNESS_PICTURES").is_some() {
      self.rests();
      self.screen.picture(name);
    }
  }

  /// The browser draws and opens what it likes when it likes, and tells nobody.
  fn rests(&mut self) {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(1) {
      self.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
  }

  fn ends(mut self) {
    self.screen.desk.pages.end();
    self.screen.settle();
    let desk = self.screen.desk.clone();
    drop(self.screen);
    desk.pages.end_the_browser();
  }
}

fn title(screen: &Screen<'_>) -> String {
  let page = front(screen);
  page.map(|page| page.title().get_untracked()).unwrap_or_default()
}

fn front(screen: &Screen<'_>) -> Option<Arc<dyn Page>> {
  let of = of_chat(screen);
  let front = of.front().get_untracked();
  let tabs = of.tabs().get_untracked();
  tabs.iter().find(|tab| tab.number == front)?.page.clone()
}

fn of_chat(screen: &Screen<'_>) -> Arc<OfChat> {
  let chat = screen.desk.known.shown().get_untracked();
  screen.desk.pages.of(&chat)
}

fn processes_in(folder: &Path) -> usize {
  let asks = "(Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\").CommandLine";
  let said = Command::new("powershell")
    .args(["-NoProfile", "-NonInteractive", "-Command", asks])
    .output()
    .unwrap();
  let folder = folder.file_name().unwrap().to_str().unwrap().to_owned();
  let said = String::from_utf8_lossy(&said.stdout);
  said.lines().filter(|line| line.contains(&folder)).count()
}

#[track_caller]
fn has_ended(folder: &Path) {
  let began = Instant::now();
  while processes_in(folder) > 0 {
    assert!(began.elapsed() < PATIENCE, "the browser still runs");
  }
}

#[test]
fn browser_real_pages_go_where_a_person_leads_them() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&site.address(), "Ferry times");
  assert_eq!(window.screen.value("browser-address"), site.address());
  window.screen.key("k");
  window.is_called("k");
  window.has_picture("browser-real");
  window.presses_until((50.0, 50.0), "the link is followed", |screen| title(screen) == "Fares");
  assert_eq!(
    window.screen.value("browser-address"),
    format!("{}/fares", site.address())
  );
  window.screen.click("browser-back");
  window.is_called("Ferry times");
  window.screen.click("browser-forward");
  window.is_called("Fares");
  assert!(processes_in(folder.path()) > 0);
  window.ends();
  assert!(!browser.is_running());
  has_ended(folder.path());
}

#[test]
fn browser_real_page_comes_once_its_server_runs() {
  let _one = one_at_a_time();
  let (stage, folder) = (super::stage(), Folder::new());
  let site = Site::new();
  let (home, address) = (site.page("/"), site.address());
  drop(site);
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.screen.write(&address);
  window.screen.key("Enter");
  window.until("it is said that nobody answers", |screen| {
    screen.shows(&format!("{address} does not answer")) && screen.is_there("browser-reload")
  });
  window.screen.picture("browser-real-no-answer");
  for _ in 0..3 {
    window.screen.wait(super::TRIES_AGAIN);
    assert!(window.screen.shows("does not answer") && !window.screen.is_there("browser-stop"));
    thread::sleep(Duration::from_millis(500));
  }
  let site = Site::at(&address);
  let began = Instant::now();
  while title(&window.screen) != "Ferry times" {
    assert!(began.elapsed() < PATIENCE, "{}", window.screen.texts());
    window.screen.wait(super::TRIES_AGAIN);
    thread::sleep(Duration::from_millis(200));
  }
  window.until("the page is shown", |screen| !screen.is_there("browser-instead"));
  let page = front(&window.screen).unwrap();
  assert_eq!(page.address().get_untracked(), home);
  assert!(
    !page.can_go_back().get_untracked(),
    "it is one page, however often it was looked for"
  );

  window.goes_to(&format!("{address}/sign-in"), "Sign in");
  drop(site);
  window.presses_until((50.0, 50.0), "the form goes nowhere", |screen| {
    screen.shows("does not answer")
  });
  let site = Site::at(&address);
  window.screen.click("browser-load-again");
  window.until("it is loaded", |screen| !screen.is_there("browser-instead"));
  thread::sleep(Duration::from_millis(500));
  assert_eq!(
    site.asked().iter().filter(|asked| asked.starts_with("POST")).count(),
    0,
    "{:?}",
    site.asked()
  );

  window.goes_to(&format!("{address}/fares"), "Fares");
  window.screen.click("browser-address");
  let gone = Site::new().address();
  window.screen.write(&format!("{address}/moved?{gone}"));
  window.screen.key("Enter");
  window.until("it is where it was sent that nobody answers", |screen| {
    screen.shows(&format!("{gone} does not answer")) && screen.is_there("browser-reload")
  });
  window.screen.click("browser-back");
  window.is_called("Fares");
  assert!(!window.screen.is_there("browser-instead"));
  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/fails"));
  window.screen.key("Enter");
  window.until("it is no page", |screen| screen.shows("The page could not be loaded"));
  window.goes_to(&format!("{address}/fares"), "Fares");
  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/never"));
  window.screen.key("Enter");
  window.until("it loads", |screen| screen.is_there("browser-stop"));
  window.screen.click("browser-stop");
  window.until("it is stopped", |screen| screen.is_there("browser-reload"));
  assert_eq!(
    window.screen.value("browser-address"),
    format!("{address}/fares"),
    "the page is where it was, and that is said"
  );
  for path in ["never", "never?again", "file"] {
    window.screen.click("browser-address");
    window.screen.write(&format!("{address}/{path}"));
    window.screen.key("Enter");
  }
  window.until("it is a file", |screen| screen.shows("timetable-2027.pdf"));
  window.screen.key("Esc");
  window.until("it is said where the page is", |screen| {
    screen.value("browser-address") == format!("{address}/fares")
  });
  window.screen.click("browser-address");
  window.screen.write("nowhere.example/a");
  window.screen.key("Enter");
  window.until("there is no such site", |screen| {
    screen.shows("nowhere.example does not exist")
  });
  window.ends();
}

#[test]
fn browser_real_page_goes_on_until_its_tab_is_closed() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/ticks", site.address()), "Ticks");
  let ticks = || site.asked().iter().filter(|asked| asked.contains("/tick?")).count();
  window.screen.click("add-browser");
  window.screen.settle();
  window.goes_to(&format!("{}/fares", site.address()), "Fares");
  window.screen.click("close-browser");
  let before = ticks();
  window.until("it goes on, while nobody sees it", |_| ticks() > before + 1);

  window.screen.click("open-browser");
  window.screen.settle();
  let first = window.screen.ids("browser-close-").remove(0);
  window.screen.click(&first);
  window.rests();
  let last = ticks();
  for _ in 0..3 {
    window.rests();
  }
  assert_eq!((ticks(), window.tabs()), (last, 1));
  assert_eq!(title(&window.screen), "Fares");
  window.ends();
}

#[test]
fn browser_real_signs_in_and_out() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  let berths = format!("{}/berths", site.address());
  window.goes_to(&berths, "Nobody is signed in");
  window.goes_to(&format!("{}/sign-in", site.address()), "Sign in");
  window.presses_until((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Signed in as Kim"
  });

  let beside = folder.browser(&stage);
  let mut other = Window::on(&stage, &beside);
  other.goes_to(&berths, "Signed in as Kim");
  other.ends();
  window.ends();

  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&berths, "Signed in as Kim");
  // Another site, to the browser and to the person.
  let elsewhere = berths.replace("127.0.0.1", "localhost");
  window.goes_to(&elsewhere.replace("berths", "sign-in"), "Sign in");
  window.presses_until((50.0, 50.0), "one is signed in there", |screen| {
    title(screen) == "Signed in as Kim"
  });
  window.goes_to(&berths, "Signed in as Kim");
  window.screen.click("browser-more");
  window.screen.settle();
  window.screen.click("browser-sign-out");
  window.is_called("Nobody is signed in");
  window.goes_to(&elsewhere, "Signed in as Kim");
  window.ends();
}

#[test]
fn browser_real_window_is_opened_by_a_person_alone() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  // Not typed: with the focus lurq_browser asks a page for its caret, and to the engine that is as good as a press.
  window
    .screen
    .desk
    .show_beside(&Url::parse(&site.page("/windows")).unwrap());
  window.is_called("Windows");
  window.rests();
  assert_eq!(window.tabs(), 1, "nobody has pressed anything");
  window.presses_until((50.0, 50.0), "a window is opened", |screen| title(screen) == "Opened");
  window.rests();
  let opened = site.asked().iter().filter(|asked| asked.contains("/opened")).count();
  assert_eq!((window.tabs(), opened), (2, 1), "one press opens one window");
  window.presses_until((50.0, 50.0), "it closes itself", |screen| title(screen) == "Windows");
  assert_eq!(window.tabs(), 1);
  window.ends();
}

#[test]
fn browser_real_page_fills_the_pane_and_never_more() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/full", site.address()), "Small");
  window.presses_until((50.0, 50.0), "it is full", |screen| title(screen) == "Full");
  window.has_picture("browser-real-full");
  window.screen.key("Esc");
  window.is_called("Small again");
  window.ends();
}

#[test]
fn browser_real_page_asks_in_our_words() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/asks", site.address()), "Import");
  window.rests();
  for (name, (x, y), says) in [
    ("alert", (100.0, 96.0), "127.0.0.1 says"),
    ("confirm", (100.0, 146.0), "Import 128 rows?"),
    ("prompt", (100.0, 196.0), "What is it called?"),
    ("list", (100.0, 246.0), "Dagebüll"),
    ("date", (230.0, 296.0), "December"),
    ("time", (230.0, 346.0), "Clear"),
    ("color", (100.0, 396.0), "#4D6BFE"),
    ("download", (100.0, 496.0), "timetable-2027.pdf"),
  ] {
    window.presses_until((x, y), name, |screen| screen.outline().contains(says));
    window.has_picture(&format!("browser-real-{name}"));
    if name == "time" {
      // In that of lurq nothing has the focus, and so the key is not for it.
      window.presses_until((x, y), "it is closed", |screen| !screen.shows(says));
      continue;
    }
    window.screen.key("Esc");
    window.until(&format!("{name} is closed"), |screen| !screen.outline().contains(says));
  }

  let where_am_i = (100.0, 446.0);
  let asks = "To know where you are";
  window.presses_until(where_am_i, "it asks", |screen| screen.shows(asks));
  window.has_picture("browser-real-permission");
  window.screen.key("Enter");
  window.is_called("Refused 1");
  window.presses_until(where_am_i, "it asks again", |screen| screen.shows(asks));
  for key in ["Shift+Tab", "Space", "Tab", "Enter"] {
    window.screen.key(key);
  }
  window.is_called("Refused 2");
  window.presses_until(where_am_i, "it is refused at once", |screen| {
    title(screen) == "Refused 3"
  });
  assert!(!window.screen.shows(asks));

  window.screen.click("browser-address");
  window.screen.write(&format!("{}/staff", site.address()));
  window.screen.key("Enter");
  window.until("it asks who one is", |screen| screen.shows("Sign in to 127.0.0.1"));
  assert!(!window.screen.is_there("browser-instead"));
  window.has_picture("browser-real-sign-in");
  window.screen.key("Esc");
  window.is_called("Not for you");
  assert!(!window.screen.is_there("browser-instead"));
  window.screen.click("browser-reload");
  window.until("it asks again", |screen| screen.shows("Sign in to 127.0.0.1"));
  window.screen.write("kim");
  window.screen.key("Tab");
  window.screen.write("ferry");
  window.screen.key("Enter");
  window.is_called("Staff");
  window.ends();
}

#[test]
fn browser_real_says_when_it_cannot_start() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let file = folder.path().join("file");
  std::fs::write(&file, "").unwrap();
  let browser = browser_in(&file, &stage);
  let mut window = Window::on(&stage, &browser);
  window.screen.write(&site.address());
  window.screen.key("Enter");
  window.until("it says so", |screen| screen.shows("The browser did not start."));
  window.has_picture("browser-real-not-started");
  window.ends();
}

#[test]
fn browser_real_ends_a_while_after_its_last_page() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  assert!(!browser.is_running(), "nobody has opened a page");
  window.goes_to(&site.address(), "Ferry times");
  window.screen.wait(WITHOUT_PAGES * 2);
  assert!(browser.is_running());
  let closes = |window: &mut Window<'_>| {
    window.screen.click("browser-more");
    window.screen.settle();
    window.screen.click("browser-close-page");
    window.screen.settle();
  };
  closes(&mut window);
  window.screen.wait(WITHOUT_PAGES / 2);
  window.screen.click("open-browser");
  window.goes_to(&site.address(), "Ferry times");
  window.screen.wait(WITHOUT_PAGES);
  assert!(browser.is_running(), "there was a page again");
  closes(&mut window);
  window.screen.wait(WITHOUT_PAGES / 2);
  assert!(browser.is_running());
  window.screen.wait(WITHOUT_PAGES);
  window.until("it has ended", |_| !browser.is_running());
  has_ended(folder.path());

  window.screen.click("open-browser");
  window.goes_to(&site.address(), "Ferry times");
  window.ends();
}
