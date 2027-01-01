mod agents;
mod keyboard;
mod moves;
mod profiles;
#[cfg(windows)]
mod still;
#[cfg_attr(windows, path = "real/windows.rs")]
#[cfg_attr(target_os = "macos", path = "real/mac.rs")]
mod system;

use std::env;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::MouseButton;
use simpleharness::web::pages::OfChat;
use simpleharness::web::profiles::THIS_COMPUTER;
use simpleharness::web::system::Browser;
use simpleharness::web::{Page, Web};
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::screen::until_within;
use tempfile::TempDir;
use url::Url;

use super::site::Site;
use super::{adds_a_page, presses_the_cross_of_the_page};
use crate::support::scene::CSV;
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::words;

const PATIENCE: Duration = Duration::from_secs(40);
const WITHOUT_PAGES: Duration = Duration::from_secs(5 * 60);
const A_PAUSE: Duration = Duration::from_millis(500);
const WAYS: [&str; 3] = ["button", "menu", "address"];

/// Each takes as many programs as a browser does.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
  static ONE: Mutex<()> = Mutex::new(());
  static STAYS_HERE: Once = Once::new();
  STAYS_HERE.call_once(system::stays_here);
  ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Folder(Option<TempDir>);

impl Folder {
  pub fn new() -> Self {
    Self(Some(tempfile::tempdir().unwrap()))
  }

  pub fn path(&self) -> &Path {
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
  let folder = folder.to_owned();
  Arc::new(Browser::new(
    move || Some(folder.clone()),
    THIS_COMPUTER,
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
    // Its tip would lie over the page, and goes only a moment after the pointer.
    self.screen.hover("message-text");
    self.screen.wait(Duration::from_millis(500));
    self.is_called(title);
  }

  #[track_caller]
  fn is_called_while_it_is_looked_for(&mut self, title: &str) {
    let began = Instant::now();
    while self::title(&self.screen) != title {
      assert!(began.elapsed() < PATIENCE, "{}", self.screen.texts());
      self.screen.wait(super::TRIES_AGAIN);
      thread::sleep(Duration::from_millis(200));
    }
  }

  #[track_caller]
  fn is_called(&mut self, title: &str) {
    self.until(&format!("the page is called {title}"), |screen| {
      self::title(screen) == title
    });
  }

  // A modified mouse click can open a new tab with none of this one's history.
  #[track_caller]
  fn taps_in_this_tab(&mut self, (x, y): (f32, f32), what: &str, mut holds: impl FnMut(&mut Screen<'s>) -> bool) {
    self.until("the page has finished loading", |screen| {
      front(screen).is_some_and(|page| !page.loads().get_untracked())
    });
    let tab = of_chat(&self.screen).front().get_untracked();
    let page = self.screen.bounds("browser-page");
    if IS_A_MAC {
      self.screen.click_at(page.x + x, page.y + y, MouseButton::Left, 1);
    } else {
      self.screen.tap_at(page.x + x, page.y + y);
    }
    self.until(what, |screen| {
      assert_eq!(of_chat(screen).front().get_untracked(), tab, "{what} in the same tab");
      holds(screen)
    });
  }

  /// Where each press opens or counts something: on a busy computer what it does can come later than a second one.
  #[track_caller]
  fn presses_once(&mut self, (x, y): (f32, f32), what: &str, holds: impl FnMut(&mut Screen<'s>) -> bool) {
    self.rests();
    self.screen.wait(A_PAUSE);
    let page = self.screen.bounds("browser-page");
    self.screen.click_at(page.x + x, page.y + y, MouseButton::Left, 1);
    self.until(what, holds);
  }

  /// Where a second press changes nothing. A page that was only just drawn takes a moment to be led the pointer.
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

  #[track_caller]
  fn loads_again_by(&mut self, way: &str) {
    self.until("the page has finished loading", |screen| {
      front(screen).is_some_and(|page| !page.loads().get_untracked()) && screen.is_there("browser-reload")
    });
    match way {
      "button" => self.screen.click("browser-reload"),
      "menu" => {
        self.rests();
        let page = self.screen.bounds("browser-page");
        self
          .screen
          .click_at(page.x + 60.0, page.y + 300.0, MouseButton::Right, 1);
        self.until("there is a menu", |screen| screen.shows("Reload"));
        self.screen.click_text("Reload");
      }
      _ => {
        self.screen.click("browser-address");
        self.screen.key("Enter");
      }
    }
  }

  fn hangs(&mut self, site: &Site) {
    self.goes_to(&site.page("/hangs"), "Hangs");
    self.rests();
    let page = self.screen.bounds("browser-page");
    self.screen.click_at(page.x + 50.0, page.y + 50.0, MouseButton::Left, 1);
    // The browser checks for a hang only when it has input to deliver.
    self.screen.key("a");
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

fn has_something_open(screen: &Screen<'_>) -> bool {
  front(screen).is_some_and(|page| page.asks().get_untracked().is_some() || page.opens().get_untracked().is_some())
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

#[cfg(windows)]
pub use system::processes_in as lines_of_processes_in;

pub fn processes_in(folder: &Path) -> usize {
  system::processes_in(folder).len()
}

#[track_caller]
pub fn has_ended(folder: &Path) {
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
  assert!(browser.is_installed());
  let mut window = Window::on(&stage, &browser);
  let never = format!("{}/never", site.address());
  window.screen.write(&never);
  window.screen.key("Enter");
  window.until("it is on its way", |_| site.asked().len() == 1);
  window.rests();
  assert_eq!(window.screen.value("browser-address"), never);
  window.goes_to(&site.address(), "Ferry times");
  assert_eq!(window.screen.value("browser-address"), site.address());
  window.screen.key("k");
  window.is_called("k");
  window.has_picture("browser-real");
  window.taps_in_this_tab((50.0, 50.0), "the link is followed", |screen| title(screen) == "Fares");
  assert_eq!(
    window.screen.value("browser-address"),
    format!("{}/fares", site.address())
  );
  window.until("one can go back", |screen| {
    front(screen).is_some_and(|page| !page.loads().get_untracked() && page.can_go_back().get_untracked())
  });
  window.screen.click("browser-back");
  // WebKit keeps a page as it was left, with what was typed there.
  window.is_called(if IS_A_MAC { "k" } else { "Ferry times" });
  window.until("one can go forward", |screen| {
    front(screen).is_some_and(|page| !page.loads().get_untracked() && page.can_go_forward().get_untracked())
  });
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
  window.is_called_while_it_is_looked_for("Ferry times");
  window.until("the page is shown", |screen| !screen.is_there("browser-instead"));
  let page = front(&window.screen).unwrap();
  assert_eq!(page.address().get_untracked(), home);
  assert!(
    !page.can_go_back().get_untracked(),
    "it is one page, however often it was looked for"
  );

  window.goes_to(&format!("{address}/sign-in"), "Sign in");
  drop(site);
  window.taps_in_this_tab((50.0, 50.0), "the form goes nowhere", |screen| {
    screen.shows("does not answer")
  });
  let site = Site::at(&address);
  window.screen.click("browser-load-again");
  window.until("it is loaded", |screen| !screen.is_there("browser-instead"));
  thread::sleep(Duration::from_millis(500));
  assert_eq!(site.posts(), 0, "{:?}", site.asked());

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
  // WebKit shows what is empty as an empty page.
  if !IS_A_MAC {
    window.screen.click("browser-address");
    window.screen.write(&format!("{address}/fails"));
    window.screen.key("Enter");
    window.until("it is no page", |screen| screen.shows("The page could not be loaded"));
    window.goes_to(&format!("{address}/fares"), "Fares");
  }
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
  let not_now = window.screen.ids("browser-not-saved-").remove(0);
  window.screen.click(&not_now);
  window.until("it is said where the page is", |screen| {
    screen.value("browser-address") == format!("{address}/fares")
  });
  window.screen.click("browser-address");
  window.screen.write("nowhere.invalid/a");
  window.screen.key("Enter");
  window.until("there is no such site", |screen| {
    screen.shows("nowhere.invalid does not exist")
  });
  window.ends();
}

#[test]
fn browser_real_page_without_a_history_goes_nowhere() {
  let _one = one_at_a_time();
  let (stage, folder) = (super::stage(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.screen.write("nowhere.invalid/a");
  window.screen.key("Enter");
  let is_said =
    |screen: &mut Screen<'_>| screen.shows("nowhere.invalid does not exist") && screen.is_there("browser-reload");
  window.until("there is no such site", is_said);
  // The browser looks by itself whether it comes, first after a second and then after five, and that would be said as well.
  window.rests();
  window.rests();
  let page = window.screen.bounds("browser-page");
  for button in [MouseButton::Back, MouseButton::Forward] {
    window.screen.click_at(page.x + 40.0, page.y + 40.0, button, 1);
    window.rests();
    assert!(is_said(&mut window.screen), "{button:?}: {}", window.screen.texts());
  }

  let site = Site::new();
  let address = site.address();
  drop(site);
  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/#today"));
  window.screen.key("Enter");
  // Of an address with a place in it `lurq_browser` 0.91 does not say on a Mac that the page goes there, so nobody knows whose
  // failure this is.
  let says = if IS_A_MAC {
    "could not be loaded"
  } else {
    "does not answer"
  };
  window.until("nobody answers there", |screen| {
    screen.shows(says) && screen.is_there("browser-reload")
  });
  let site = Site::at(&address);
  if IS_A_MAC {
    window.screen.click("browser-reload");
  }
  window.is_called_while_it_is_looked_for("Ferry times");
  assert_eq!(
    front(&window.screen).unwrap().address().get_untracked(),
    site.page("/#today")
  );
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
  adds_a_page(&mut window.screen);
  window.screen.settle();
  window.goes_to(&format!("{}/fares", site.address()), "Fares");
  window.screen.click("close-panes");
  let before = ticks();
  window.until("it goes on, while nobody sees it", |_| ticks() > before + 1);

  window.screen.click("open-browser");
  window.screen.settle();
  let first = window.screen.ids("close-page-").remove(0);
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
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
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
  window.taps_in_this_tab((50.0, 50.0), "one is signed in there", |screen| {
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
fn browser_real_signs_out_without_sending_the_form_again() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/stays", site.address()), "Not yet");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Welcome, Kim"
  });
  let sent = site.posts();
  window.loads_again_by("button");
  window.is_called("Still Kim");
  window.screen.click("browser-more");
  window.screen.settle();
  window.screen.click("browser-sign-out");
  window.is_called("Not yet");
  assert_eq!(site.posts(), sent, "{:?}", site.asked());

  window.goes_to(&format!("{}/#today", site.address()), "Ferry times");
  let before = site.asked().len();
  window.screen.click("browser-more");
  window.screen.settle();
  window.screen.click("browser-sign-out");
  window.until("it is loaded anew", |_| site.asked().len() > before);
  window.ends();
}

#[test]
fn browser_real_crash_after_a_link_in_a_form_result_never_repeats_the_post() {
  let _one = one_at_a_time();
  let (site, folder) = (Site::new(), Folder::new());
  let engine = lurq_browser::Browser::start(lurq_browser::EngineOptions {
    folder: folder.path().join("web"),
    ..Default::default()
  })
  .unwrap();
  let page = engine.open(&site.page("/stays"), Default::default());
  let arrives = |name: &str| {
    let began = Instant::now();
    while page.title().get_untracked() != name || page.loading().get_untracked() {
      assert!(began.elapsed() < PATIENCE, "{name}: {:?}", site.asked());
      thread::sleep(Duration::from_millis(20));
    }
  };
  arrives("Not yet");
  page.eval("document.forms[0].submit(); 1").wait().unwrap();
  arrives("Welcome, Kim");
  page.eval("document.querySelector('a').click(); 1").wait().unwrap();
  assert_eq!(page.eval("location.hash").wait().unwrap(), "#there");
  system::crashes(&page);
  arrives("Still Kim");
  assert_eq!(site.posts(), 1, "{:?}", site.asked());
  assert_eq!(page.eval("location.hash").wait().unwrap(), "#there");
}

#[test]
fn browser_real_loads_again_without_sending_the_form_again() {
  loads_a_forms_result_again(&[("", false, "")]);
}

#[cfg_attr(target_os = "macos", ignore = "lurq_browser 0.92 sends the form again")]
#[test]
fn browser_real_loads_a_place_again_without_sending_the_form_again() {
  loads_a_forms_result_again(&[("?in", false, "#in"), ("", true, "#there")]);
}

fn loads_a_forms_result_again(cases: &[(&str, bool, &str)]) {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  for &(query, follows_a_link, place) in cases {
    for way in WAYS {
      window.goes_to(&format!("{}/stays{query}", site.address()), "Not yet");
      window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
        title(screen) == "Welcome, Kim"
      });
      if follows_a_link {
        window.taps_in_this_tab((50.0, 145.0), "the link is followed", |screen| {
          screen.value("browser-address").ends_with(place)
        });
      }
      let stays = format!("{}/stays", site.address());
      window.until("it is said where the page is", |screen| {
        screen.value("browser-address") == format!("{stays}{place}")
      });
      let sent = site.posts();
      window.loads_again_by(way);
      window.is_called("Still Kim");
      window.until(&format!("the reload from {place} by {way} has finished"), |screen| {
        front(screen).is_some_and(|page| !page.loads().get_untracked()) && screen.value("browser-address") == stays
      });
      let asked = site.asked();
      assert_eq!(
        (site.posts(), asked.last().unwrap().as_str()),
        (sent, "GET /stays"),
        "{place} by {way}: {asked:?}"
      );
      assert_eq!(window.screen.value("browser-address"), stays);
      window.screen.click("browser-more");
      window.screen.settle();
      window.screen.click("browser-sign-out");
      window.is_called("Not yet");
      // The next one is called the same, and could not be told from this one.
      window.goes_to(&format!("{}/fares", site.address()), "Fares");
    }
  }

  window.ends();
}

#[test]
fn browser_real_loads_a_forms_result_again_that_was_come_back_to_without_sending_the_form() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/stays", site.address()), "Not yet");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Welcome, Kim"
  });
  for way in WAYS {
    window.goes_to(&format!("{}/fares", site.address()), "Fares");
    window.screen.click("browser-back");
    let stays = format!("{}/stays", site.address());
    window.until("one is back", |screen| {
      title(screen) != "Fares" && screen.value("browser-address") == stays
    });
    window.rests();
    let before = site.asked().len();
    window.loads_again_by(way);
    window.until(&format!("it is loaded again by {way}"), |_| site.asked().len() > before);
    window.is_called("Still Kim");
    assert_eq!(site.posts(), 1, "{way}: {:?}", site.asked());
  }
  window.ends();
}

#[test]
fn browser_real_loads_a_place_in_a_page_again() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/#today", site.address()), "Ferry times");
  for way in WAYS {
    let before = site.asked().len();
    window.loads_again_by(way);
    window.until(&format!("it is loaded again by {way}"), |_| site.asked().len() > before);
    window.rests();
    assert_eq!(site.asked()[before..], ["GET /"], "{way}");
    assert_eq!(
      window.screen.value("browser-address"),
      format!("{}/#today", site.address())
    );
  }
  let before = site.asked().len();
  window.goes_to(&format!("{}/#tomorrow", site.address()), "Ferry times");
  window.rests();
  assert_eq!(site.asked().len(), before, "it is another place in the same page");
  window.ends();
}

#[test]
fn browser_real_window_says_no_address_where_another_page_can_write() {
  let _one = one_at_a_time();
  let (stage, site, other, folder) = (super::stage(), Site::new(), Site::new(), Folder::new());
  for (query, comes_first) in [
    (format!("{}/never", other.address()), false),
    (format!("{}/fares,back", other.address()), true),
  ] {
    let browser = folder.browser(&stage);
    let mut window = Window::on(&stage, &browser);
    let opener = format!("{}/opener?{query}", site.address());
    window.goes_to(&opener, "Opener");
    window.presses_once((50.0, 50.0), "a window is opened", |screen| {
      of_chat(screen).tabs().get_untracked().len() == 2
    });
    let mut has_said_the_other = false;
    window.until("the page writes in it", |screen| {
      let address = front(screen).unwrap().address().get_untracked();
      let has_written = title(screen) == "Filled";
      assert!(address.is_empty() || (comes_first && !has_written), "{address}");
      has_said_the_other |= address == other.page("/fares");
      has_written
    });
    window.rests();
    assert_eq!(window.screen.value("browser-address"), "");
    window.has_picture("browser-real-written");
    assert_eq!(has_said_the_other, comes_first);
    window.ends();
  }
}

#[test]
fn browser_real_offers_nothing_where_it_has_nothing() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/media", site.address()), "Media");
  window.rests();
  let page = window.screen.bounds("browser-page");
  let presses = |window: &mut Window<'_>, y: f32, button| {
    let before = title(&window.screen);
    window.screen.click_at(page.x + 60.0, page.y + y, button, 1);
    window.until("the page hears it", |screen| title(screen) != before);
    window.rests();
  };
  for (y, button) in [(100.0, MouseButton::Right), (240.0, MouseButton::Left)] {
    presses(&mut window, y, button);
    assert!(
      !window.screen.outline().contains("asks for something"),
      "{}",
      window.screen.outline()
    );
    assert!(!has_something_open(&window.screen));
  }
  presses(&mut window, 400.0, MouseButton::Right);
  assert!(window.screen.shows("Forward"));
  window.has_picture("browser-real-menu");
  window.screen.click_text("Reload");
  window.until("the menu is closed", |screen| !has_something_open(screen));
  window.ends();
}

#[test]
fn browser_real_tab_reaches_stop_when_the_focused_page_hangs() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.hangs(&site);
  window.until("it hangs", |screen| screen.is_there("browser-stop-script"));
  window.screen.key("Tab");
  window.screen.settle();
  assert_eq!(window.screen.focus().as_deref(), Some("browser-stop-script"));
  window.screen.key("Enter");
  window.until("it reacts again", |screen| !screen.is_there("browser-instead"));
  window.ends();
}

#[test]
fn browser_real_page_that_hangs_says_so_and_takes_no_keyboard() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.hangs(&site);
  window.screen.click("message-text");
  let mut written = String::new();
  window.until("it hangs", |screen| {
    screen.key("b");
    written.push('b');
    screen.shows("The page does not react")
  });
  window.has_picture("browser-real-hangs");
  for _ in 0..5 {
    window.screen.key("c");
    written.push('c');
  }
  assert_eq!(window.screen.value("message-text"), written);
  window.screen.click("browser-stop-script");
  window.until("it reacts again", |screen| !screen.is_there("browser-instead"));
  window.goes_to(&format!("{}/fares", site.address()), "Fares");
  window.ends();
}

#[cfg_attr(
  target_os = "macos",
  ignore = "lurq_browser 0.91 takes the Enter that ends an address for a press on the page"
)]
#[test]
fn browser_real_page_opens_no_window_by_itself() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&site.page("/windows"), "Windows");
  window.rests();
  assert_eq!(window.tabs(), 1, "nobody has pressed anything");
  window.ends();
}

#[cfg_attr(
  target_os = "macos",
  ignore = "lurq_browser 0.91 has one press open any number of windows"
)]
#[test]
fn browser_real_press_opens_one_window() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&site.page("/windows"), "Windows");
  window.rests();
  window.presses_once((50.0, 50.0), "a window is opened", |screen| title(screen) == "Opened");
  window.rests();
  let opened = site.asked().iter().filter(|asked| asked.contains("/opened")).count();
  assert_eq!((window.tabs(), opened), (2, 1), "one press opens one window");
  window.presses_once((50.0, 50.0), "it closes itself", |screen| title(screen) == "Windows");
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
  let address = site.address();
  for (name, (x, y), says) in [
    ("alert", (100.0, 96.0), format!("{address} says")),
    ("confirm", (100.0, 146.0), "Import 128 rows?".to_owned()),
    ("prompt", (100.0, 196.0), "What is it called?".to_owned()),
    ("list", (100.0, 246.0), "Dagebüll".to_owned()),
    ("date", (230.0, 296.0), "December".to_owned()),
    ("time", (230.0, 346.0), "Clear".to_owned()),
    ("color", (100.0, 396.0), "#4D6BFE".to_owned()),
    ("download", (100.0, 496.0), "timetable-2027.pdf".to_owned()),
  ] {
    let opened = |screen: &mut Screen<'_>| screen.outline().contains(&says);
    if name == "download" {
      window.taps_in_this_tab((x, y), name, opened);
    } else {
      window.presses_once((x, y), name, opened);
    }
    window.has_picture(&format!("browser-real-{name}"));
    assert!(!window.screen.hears_a_key_on_the_page(), "{name}");
    match name {
      "download" => {
        let not_now = window.screen.ids("browser-not-saved-").remove(0);
        window.screen.click(&not_now);
      }
      _ => window.screen.key("Esc"),
    }
    window.until(&format!("{name} is closed"), |screen| !screen.outline().contains(&says));
  }

  window.screen.click("message-text");
  assert!(window.screen.hears_a_key_on_the_page(), "nothing is open any more");

  // The page may ask before the press that triggered the request has moved focus out of the message.
  window.screen.key("F6");
  window.until("the page has the keyboard", |screen| {
    of_chat(screen).keyboard().is_with_the_page()
  });
  let where_am_i = (100.0, 446.0);
  let asks = system::WISH;
  // The question can be drawn before the keyboard has left the page.
  let ready = |screen: &mut Screen<'_>| screen.shows(asks) && screen.focus().as_deref() == Some("browser-asks-main");
  window.presses_once(where_am_i, "it asks and takes the keyboard", ready);
  window.has_picture("browser-real-permission");
  window.screen.key("Enter");
  window.is_called("Refused 1");
  window.presses_once(where_am_i, "it asks again and takes the keyboard", ready);
  for key in ["Shift+Tab", "Shift+Tab", "Space", "Tab", "Tab", "Enter"] {
    window.screen.key(key);
  }
  window.is_called("Refused 2");
  window.presses_once(where_am_i, "it is refused at once", |screen| {
    title(screen) == "Refused 3"
  });
  assert!(!window.screen.shows(asks));

  window.screen.click("browser-address");
  window.screen.write(&format!("{address}/staff"));
  window.screen.key("Enter");
  let asks = format!("{address} wants a name and a password");
  window.until("it asks who one is", |screen| screen.shows(&asks));
  assert!(!window.screen.is_there("browser-instead"));
  window.has_picture("browser-real-sign-in");
  window.screen.wait(A_PAUSE);
  window.screen.key("Esc");
  window.is_called("Not for you");
  assert!(!window.screen.is_there("browser-instead"));
  window.screen.click("browser-reload");
  window.until("it asks again", |screen| screen.shows(&asks));
  window.screen.click("browser-asks-name");
  window.screen.write("kim");
  window.screen.key("Tab");
  window.screen.write("ferry");
  window.screen.key("Enter");
  window.is_called("Staff");
  window.ends();
}

#[test]
fn browser_real_page_is_given_the_file_that_was_chosen() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/asks", site.address()), "Import");
  window.rests();
  let page = window.screen.bounds("browser-page");
  window
    .screen
    .click_at(page.x + 60.0, page.y + 596.0, MouseButton::Left, 1);
  let mut asked = None;
  window.until("a file is asked for", |screen| {
    asked = screen.asked_for_a_file();
    asked.is_some()
  });
  let asked = asked.unwrap();
  window.has_picture("browser-real-file");
  assert_eq!(asked["filters"][0][1], serde_json::json!(["csv", "txt"]), "{asked}");
  assert!(!window.screen.hears_a_key_on_the_page());
  let file = folder.path().join("times.csv");
  std::fs::write(&file, "7:05").unwrap();
  window.screen.chooses(&asked, &file);
  window.is_called("times.csv");
  assert!(!has_something_open(&window.screen));
  window.ends();
}

struct Office {
  serves: Child,
  address: String,
}

impl Office {
  fn new() -> Self {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/all/browser");
    let mut serves = Command::new(system::PYTHON)
      .args([files.join("tls.py"), files.join("certificate.pem")])
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let mut port = String::new();
    BufReader::new(serves.stdout.take().unwrap())
      .read_line(&mut port)
      .unwrap();
    Self {
      serves,
      address: format!("https://127.0.0.1:{}/", port.trim()),
    }
  }
}

impl Drop for Office {
  /// It ends with its input.
  fn drop(&mut self) {
    drop(self.serves.stdin.take());
    let _ = self.serves.wait();
  }
}

#[test]
fn browser_real_asks_about_a_certificate_that_nobody_trusts() {
  let _one = one_at_a_time();
  let (stage, office, folder) = (super::stage(), Office::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.screen.write(&office.address);
  window.screen.key("Enter");
  let asks = |screen: &mut Screen<'_>| screen.shows("This site cannot prove who it is");
  window.until("it asks", asks);
  window.rests();
  assert!(!window.screen.is_there("browser-instead") && !window.screen.hears_a_key_on_the_page());
  window.has_picture("browser-real-certificate");
  assert!(window.screen.shows("It was given to 127.0.0.1 by 127.0.0.1."));
  window.screen.click("browser-asks-main");
  window.until("the page is not opened", |screen| {
    screen.shows("The page could not be loaded")
  });
  assert_eq!(
    format!("https://{}/", window.screen.value("browser-address")),
    office.address
  );

  window.screen.click("browser-load-again");
  window.until("it asks again", asks);
  window.screen.click("browser-asks-other");
  window.is_called("Harbour office");
  assert!(!window.screen.is_there("browser-instead"));
  window.ends();
}

/// WebKit keeps nothing in the folder, and always starts.
#[cfg(windows)]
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
  let says_so = |screen: &mut Screen<'_>| screen.shows("The browser did not start");
  window.until("it says so", says_so);
  window.has_picture("browser-real-not-started");
  assert_eq!(window.screen.value("browser-address"), site.address());
  window.screen.click("browser-load-again");
  window.until("it says so again", says_so);
  std::fs::remove_file(&file).unwrap();
  window.screen.wait(Duration::from_secs(1));
  window.screen.click("browser-load-again");
  window.is_called("Ferry times");
  assert!(!window.screen.is_there("browser-instead"));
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
    presses_the_cross_of_the_page(&mut window.screen);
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
