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

use super::site::Site;
use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::words;

const PATIENCE: Duration = Duration::from_secs(40);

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
    self.until(&format!("the page is called {title}"), |screen| self::title(screen) == title);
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
      assert!(began.elapsed() < PATIENCE, "still not: {what}\n{}", self.screen.outline());
    }
  }

  /// The browser draws when it likes, and tells nobody.
  fn has_picture(&mut self, name: &str) {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(1) {
      self.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
    self.screen.picture(name);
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
  assert_eq!(window.screen.value("browser-address"), format!("{}/fares", site.address()));
  window.screen.click("browser-back");
  window.is_called("Ferry times");
  window.screen.click("browser-forward");
  window.is_called("Fares");
  assert!(processes_in(folder.path()) > 0);
  window.ends();
  assert!(!browser.is_running());
  let began = Instant::now();
  while processes_in(folder.path()) > 0 {
    assert!(began.elapsed() < PATIENCE, "the browser still runs");
  }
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
    screen.shows(&format!("{address} does not answer"))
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
  assert!(!page.can_go_back().get_untracked(), "it is one page, however often it was looked for");

  window.goes_to(&format!("{address}/sign-in"), "Sign in");
  drop(site);
  window.presses_until((50.0, 50.0), "the form goes nowhere", |screen| {
    screen.shows("does not answer")
  });
  let site = Site::at(&address);
  window.screen.click("browser-load-again");
  window.until("it is loaded", |screen| !screen.is_there("browser-instead"));
  thread::sleep(Duration::from_millis(500));
  assert_eq!(site.asked().iter().filter(|asked| asked.starts_with("POST")).count(), 0, "{:?}", site.asked());

  window.screen.click("browser-address");
  window.screen.write("nowhere.example/a");
  window.screen.key("Enter");
  window.until("there is no such site", |screen| screen.shows("nowhere.example does not exist"));
  window.screen.click("browser-back");
  window.until("it is back", |screen| !screen.is_there("browser-instead"));
  window.goes_to(&format!("{address}/fares"), "Fares");
  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/fails"));
  window.screen.key("Enter");
  window.until("it is no page", |screen| screen.shows("The page could not be loaded"));
  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/never"));
  window.screen.key("Enter");
  window.until("it loads", |screen| screen.is_there("browser-stop"));
  window.screen.click("browser-stop");
  window.until("it is stopped", |screen| screen.is_there("browser-reload"));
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
  window.presses_until((50.0, 50.0), "one is signed in", |screen| title(screen) == "Signed in as Kim");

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
  window.goes_to(&format!("{}/windows", site.address()), "Windows");
  thread::sleep(Duration::from_secs(1));
  assert_eq!(of_chat(&window.screen).tabs().get_untracked().len(), 1);
  window.presses_until((50.0, 50.0), "a window is opened", |screen| title(screen) == "Opened");
  thread::sleep(Duration::from_secs(1));
  window.screen.settle();
  println!("tabs {} asked {:?}", of_chat(&window.screen).tabs().get_untracked().len(), site.asked());
  window.presses_until((50.0, 50.0), "it closes itself", |screen| title(screen) == "Windows");
  println!("tabs {}", of_chat(&window.screen).tabs().get_untracked().len());

  window.goes_to(&format!("{}/full", site.address()), "Small");
  window.presses_until((50.0, 50.0), "it is full", |screen| title(screen) == "Full");
  window.has_picture("browser-real-full");
  window.screen.key("Esc");
  for _ in 0..50 {
    window.screen.turn();
    thread::sleep(Duration::from_millis(20));
  }
  println!("after esc: {}", title(&window.screen));
  window.ends();
}

#[test]
fn browser_real_page_asks_in_our_words() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/asks", site.address()), "Import");
  let host = "127.0.0.1";
  for (y, says, name) in [
    (96.0, format!("{host} says"), "alert"),
    (146.0, "Import 128 rows?".to_owned(), "confirm"),
    (196.0, "What is it called?".to_owned(), "prompt"),
    (246.0, "Dagebüll".to_owned(), "list"),
    (296.0, "December".to_owned(), "date"),
    (346.0, "Clear".to_owned(), "time"),
    (396.0, "Hex".to_owned(), "color"),
    (446.0, "To know where you are".to_owned(), "permission"),
    (496.0, "timetable-2027.pdf".to_owned(), "download"),
  ] {
    let at = if ["date", "time"].contains(&name) { 230.0 } else { 100.0 };
    window.presses_until((at, y), name, |screen| screen.shows(&says));
    window.has_picture(&format!("browser-real-{name}"));
    println!("{name}: {}", window.screen.focus().unwrap_or_default());
    window.screen.key("Esc");
    thread::sleep(Duration::from_millis(500));
    window.screen.settle();
    if window.screen.shows(&says) {
      let texts = window.screen.texts();
      println!("STILL {name} {:?}", texts.match_indices(&says).map(|(at, _)| texts[at.saturating_sub(60)..].chars().take(140).collect::<String>()).collect::<Vec<_>>());
      window.has_picture(&format!("browser-real-{name}-still"));
    }
  }
  window.screen.click("browser-address");
  window.screen.write(&format!("{}/staff", site.address()));
  window.screen.key("Enter");
  window.until("it asks who one is", |screen| screen.shows(&format!("Sign in to {host}")));
  window.has_picture("browser-real-sign-in");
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
