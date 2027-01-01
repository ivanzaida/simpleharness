use simpleharness::place::Place;
use simpleharness_link::messages::Ask;

use super::*;
use crate::support::scene::{FERRY_TIMES, PHOTO_SORTER};
use crate::support::screen::light;

const TEXT: &str = "message-text";
const SENTENCE: &str = "please look why the last row is lost and add a test for it";

impl Window<'_> {
  /// So quickly that the page does what it does in the middle.
  fn writes_until(&mut self, what: &str, holds: impl Fn(&mut Screen<'_>) -> bool) -> String {
    let mut letters = SENTENCE.chars().cycle();
    let (mut written, mut left) = (String::new(), None);
    let began = Instant::now();
    while left != Some(0) {
      let letter = letters.next().unwrap();
      match letter {
        ' ' => self.screen.key("Space"),
        letter => self.screen.key(&letter.to_string()),
      }
      written.push(letter);
      thread::sleep(Duration::from_millis(15));
      // The rest of the sentence is what went to the page.
      left = match left {
        None => holds(&mut self.screen).then_some(20),
        Some(left) => Some(left - 1),
      };
      assert!(began.elapsed() < PATIENCE, "still not: {what}");
    }
    written
  }

  fn presses(&mut self, y: f32, button: MouseButton) {
    let page = self.screen.bounds("browser-page");
    self.screen.click_at(page.x + 100.0, page.y + y, button, 1);
  }

  #[track_caller]
  fn types_into_the_page(&mut self, before: &mut String) {
    self.presses(20.0, MouseButton::Left);
    self.rests();
    self.screen.key("End");
    self.screen.key("p");
    before.push('p');
    self.is_called(&format!("Later {before}"));
  }

  #[track_caller]
  fn types_into_the_message(&mut self, before: &mut String, when: &str) {
    self.screen.click(TEXT);
    self.screen.key("End");
    self.screen.key("m");
    before.push('m');
    assert_eq!(self.screen.value(TEXT), *before, "{when}");
  }
}

fn sent(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Say { message, .. } => Some(message.text.clone()),
    _ => None,
  })
}

#[test]
fn browser_real_page_gets_no_word_of_a_message() {
  let _one = one_at_a_time();
  let (site, folder) = (Site::new(), Folder::new());
  for what in ["alert", "confirm", "prompt", "place", "staff", "file", "loop"] {
    let stage = super::super::stage();
    let browser = folder.browser(&stage);
    let mut window = Window::on(&stage, &browser);
    window.goes_to(&format!("{}/later?{what},900", site.address()), "Later");
    window.screen.click(TEXT);
    let written = window.writes_until(what, |screen| {
      let page = front(screen).unwrap();
      page.asks().get_untracked().is_some() || page.saves().get_untracked().is_some()
    });
    window.has_picture(&format!("browser-real-keyboard-{what}"));
    assert_eq!(window.screen.value(TEXT), written, "{what}");
    assert_eq!(window.screen.focus().as_deref(), Some(TEXT), "{what}");
    window.screen.key("Enter");
    window.until("it is sent to the agent", |_| !sent(&stage).is_empty());
    assert_eq!(sent(&stage), [written]);
    // On its way to another page it is called by that address.
    assert!(!title(&window.screen).starts_with("Later "), "{what}");
    if what == "loop" {
      window.screen.click("browser-asks-other");
      window.until("it asks again and again", |screen| {
        screen.shows("Show no more of these")
      });
      window.goes_to(&format!("{}/fares", site.address()), "Fares");
    }
    window.ends();
  }
}

#[test]
fn browser_real_page_that_asks_while_it_loads_is_heard_after_it() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  let asks = system::WISH;
  window.goes_to(&format!("{}/slow", site.address()), "Slow");
  window.until("it asks", |screen| screen.shows(asks));
  let loads = |screen: &Screen<'_>| front(screen).unwrap().loads().get_untracked();
  assert!(loads(&window.screen));
  window.until("it has loaded", |screen| !loads(screen));
  window.rests();
  assert!(window.screen.shows(asks));
  window.ends();
}

#[test]
fn browser_real_page_opens_nothing_once_one_writes_elsewhere() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/later?picker,500", site.address()), "Later");
  window.rests();
  window.presses(140.0, MouseButton::Left);
  window.until("it is there while one is in the page", |screan| {
    screan.outline().contains("Today")
  });
  window.screen.key("Esc");
  window.until("it is closed", |screen| !has_something_open(screen));

  window.presses(140.0, MouseButton::Left);
  window.screen.click(TEXT);
  let began = Instant::now();
  let written = window.writes_until("a while has passed", |_| began.elapsed() > Duration::from_millis(1500));
  assert_eq!(window.screen.value(TEXT), written);
  assert!(!window.screen.outline().contains("Today"));
  assert_eq!(title(&window.screen), "Later");
  window.ends();
}

#[test]
fn browser_real_tapping_a_field_moves_typing_from_the_message_to_the_page() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&site.page("/later?"), "Later");
  window.rests();
  window.screen.click(TEXT);
  window.screen.key("m");
  let page = window.screen.bounds("browser-page");
  window.screen.tap_at(page.x + 100.0, page.y + 20.0);
  window.rests();
  window.screen.key("p");
  assert_eq!(window.screen.value(TEXT), "m");
  window.is_called("Later p");
  window.ends();
}

#[test]
fn browser_real_page_lets_go_of_the_keyboard_with_one_press() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/later?", site.address()), "Later");
  window.rests();
  let (mut in_page, mut in_message) = (String::new(), String::new());
  for (name, y, button) in [
    ("nothing", 20.0, MouseButton::Left),
    ("a menu", 200.0, MouseButton::Right),
    ("a date", 80.0, MouseButton::Left),
    ("a menu", 20.0, MouseButton::Right),
  ] {
    window.types_into_the_page(&mut in_page);
    if name != "nothing" {
      let page = window.screen.bounds("browser-page");
      let x = if name == "a date" { 185.0 } else { 100.0 };
      window.screen.click_at(page.x + x, page.y + y, button, 1);
      window.until(name, has_something_open_and_drawn);
    }
    window.types_into_the_message(&mut in_message, name);
    window.until("it is closed", |screen| !has_something_open(screen));
    window.types_into_the_message(&mut in_message, name);
  }
  window.types_into_the_page(&mut in_page);

  window.goes_to(&format!("{}/asks", site.address()), "Import");
  for (name, y) in [("a list", 246.0), ("a box", 146.0), ("a prompt", 196.0)] {
    window.presses_once((100.0, y), name, has_something_open_and_drawn);
    window.types_into_the_message(&mut in_message, name);
    if name != "a list" {
      assert!(window.screen.is_there("browser-asks"), "it waits");
      window.screen.click("browser-asks-main");
      window.until("it is answered", |screen| !has_something_open(screen));
    }
  }
  window.goes_to(&format!("{}/full", site.address()), "Small");
  window.presses_until((50.0, 50.0), "it is full", |screen| title(screen) == "Full");
  window.types_into_the_message(&mut in_message, "it fills the pane");
  assert_eq!(title(&window.screen), "Full", "it stays so");
  window.ends();
}

fn has_something_open_and_drawn(screen: &mut Screen<'_>) -> bool {
  let is_drawn = |screen: &mut Screen<'_>| {
    let outline = screen.outline();
    ["browser-page-menu", "Today", "Skerry", "#browser-asks"]
      .iter()
      .any(|part| outline.contains(part))
  };
  has_something_open(screen) && is_drawn(screen)
}

#[test]
fn browser_real_page_hears_no_enter_that_was_held_in_the_address() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/later?", site.address()), "Later");
  window.screen.click("browser-address");
  window.screen.key("Ctrl+A");
  window.screen.write(&format!("{}/later?#there", site.address()));
  window.screen.hold("Enter", 8);
  window.rests();
  assert_eq!(title(&window.screen), "Later");
  window.screen.key("Enter");
  window.is_called("Later Enter");
  window.ends();
}

#[cfg_attr(
  target_os = "macos",
  ignore = "lurq_browser 0.91 does not ask whether a page is to be left"
)]
#[test]
fn browser_real_page_that_is_not_left_after_all_says_where_it_is() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  let leaves = format!("{}/leaves", site.address());
  window.goes_to(&leaves, "Unsaved");
  window.presses_until((50.0, 20.0), "the page is there", |_| true);
  window.rests();
  window.screen.key("a");
  window.rests();
  for (button, title, address) in [
    ("browser-asks-main", "Unsaved", leaves.clone()),
    ("browser-asks-other", "Fares", format!("{}/fares", site.address())),
  ] {
    window.screen.click("browser-address");
    window.screen.key("Ctrl+A");
    window.screen.write(&format!("{}/fares", site.address()));
    window.screen.key("Enter");
    window.until("it asks", |screen| {
      screen.shows("What you have typed there may be lost.")
    });
    window.has_picture("browser-real-leaves");
    window.screen.click(button);
    window.is_called(title);
    window.until("it is said where the page is", |screen| {
      screen.value("browser-address") == address
    });
  }
  window.ends();
}

/// Tab would not come out of WebKit again, so F6 leads in and out.
#[cfg(target_os = "macos")]
#[test]
fn browser_real_page_is_gone_through_with_tab_between_two_f6() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&site.page("/stops"), "Stops");
  window.rests();
  window.screen.click(TEXT);
  let is_in = |screen: &mut Screen<'_>| of_chat(screen).keyboard().is_in_any_part();
  window.screen.key("F6");
  window.until("F6 leads into the page", is_in);
  for (key, stop) in [("Tab", "one"), ("Tab", "two"), ("Tab", "three"), ("Shift+Tab", "two")] {
    window.screen.key(key);
    window.is_called(stop);
  }
  window.screen.key("F6");
  window.until("F6 leads out of it", |screen| !is_in(screen));
  window.ends();
}

#[cfg(windows)]
#[test]
fn browser_real_page_is_gone_through_with_tab() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/stops", site.address()), "Stops");
  window.rests();
  window.screen.click("browser-more");
  window.screen.key("Esc");
  window.screen.settle();
  window.screen.key("Tab");
  window.is_called("one");
  window.screen.key("Tab");
  window.is_called("two");
  window.screen.key("Tab");
  window.is_called("three");
  let is_out = |screen: &mut Screen<'_>| !of_chat(screen).keyboard().is_in_any_part();
  window.screen.key("Tab");
  window.until("one Tab leaves the page", is_out);
  window.is_called("Outside");
  window.screen.key("Shift+Tab");
  window.is_called("three");
  window.screen.key("Shift+Tab");
  window.is_called("two");
  window.screen.key("Shift+Tab");
  window.is_called("one");
  window.screen.key("Shift+Tab");
  window.until("one Shift+Tab leaves the page", is_out);
  assert_eq!(window.screen.focus().as_deref(), Some("browser-more"));
  window.ends();
}

#[test]
fn browser_real_page_that_is_one_editor_is_come_back_to_with_a_key() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/editors?page", site.address()), "Editors");
  window.presses_once((60.0, 60.0), "it has the keyboard", |screen| {
    of_chat(screen).keyboard().is_with_the_page()
  });
  window.rests();
  window.screen.write("Har");
  window.is_called("Written Har");
  // Tab goes past a page of WebKit.
  if IS_A_MAC {
    window.screen.click(TEXT);
    window.screen.key("F6");
  } else {
    window.screen.click("browser-more");
    window.screen.key("Esc");
    window.screen.settle();
    window.screen.key("Tab");
  }
  window.rests();
  window.screen.write("bour");
  window.is_called("Written Harbour");
  window.ends();
}

#[test]
fn browser_real_page_looks_like_the_window() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/looks", site.address()), "Dark");
  light(&stage);
  window.is_called("Light");
  window.goes_to(&format!("{}/fares", site.address()), "Fares");
  window.goes_to(&format!("{}/looks", site.address()), "Light");
  window.ends();
}

#[test]
fn browser_real_page_goes_with_its_new_chat_into_another_project() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut screen = Screen::browsing(&stage, browser.clone());
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  screen.desk.show_beside(&Url::parse(&site.page("/sign-in")).unwrap());
  let mut window = Window { screen };
  window.is_called("Sign in");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Signed in as Kim"
  });
  let goes_into = |window: &mut Window<'_>, folder: &str| {
    window.screen.wait(Duration::from_secs(1));
    window.screen.click("under-box-project");
    window.screen.click(&format!("choose-project-{folder}"));
    window.screen.settle();
  };
  goes_into(&mut window, PHOTO_SORTER);
  window.is_called("Nobody is signed in");
  assert_eq!(window.tabs(), 1);
  goes_into(&mut window, FERRY_TIMES);
  window.is_called("Signed in as Kim");

  let mirrors = format!("{}/mirrors", site.address());
  let is_left_behind = |screen: &mut Screen<'_>| screen.is_there("browser-left-behind");
  window.goes_to(&mirrors, "Mirrors");
  window.presses_once((185.0, 140.0), "a date", has_something_open_and_drawn);
  window.screen.click_text("17");
  window.is_called("Day 2026-12-17");
  goes_into(&mut window, PHOTO_SORTER);
  window.until("it asks although the page has written it into itself", is_left_behind);
  goes_into(&mut window, FERRY_TIMES);
  window.screen.click("browser-reload");
  window.is_called("Mirrors");
  window.presses_once((50.0, 200.0), "a list", has_something_open_and_drawn);
  window.screen.key("Esc");
  window.until("it is closed", |screen| !has_something_open(screen));
  window.rests();
  window.screen.key("Down");
  // On a Mac this opens the list once more.
  if IS_A_MAC {
    window.until("the list is there", has_something_open_and_drawn);
    window.screen.click_text("Skerry");
  }
  window.is_called("Harbour Skerry");
  goes_into(&mut window, PHOTO_SORTER);
  window.until("it asks although no list was used", is_left_behind);
  goes_into(&mut window, FERRY_TIMES);

  window.goes_to(&format!("{}/later?", site.address()), "Later");
  window.types_into_the_page(&mut String::new());
  goes_into(&mut window, PHOTO_SORTER);
  window.until("it asks what becomes of it", |screen| {
    screen.is_there("browser-left-behind")
  });
  window.has_picture("browser-real-left-behind");
  window.screen.click(TEXT);
  for (key, expected) in [
    ("F6", "browser-keep-left-behind"),
    ("Shift+Tab", "browser-close-left-behind"),
    ("Shift+Tab", "browser-more"),
    ("Tab", "browser-close-left-behind"),
    ("Tab", "browser-keep-left-behind"),
  ] {
    window.screen.key(key);
    window.screen.settle();
    assert_eq!(window.screen.focus().as_deref(), Some(expected), "{key}");
    window.screen.key("x");
  }
  window.rests();
  assert!(is_left_behind(&mut window.screen));
  assert_eq!(title(&window.screen), "Later p", "nothing is lost yet");
  window.screen.click("browser-close-left-behind");
  window.screen.settle();
  assert_eq!(window.tabs(), 0);
  window.ends();
}

#[test]
fn browser_real_page_does_not_count_untouched_controls_as_written_in() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut screen = Screen::browsing(&stage, browser.clone());
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  screen.desk.show_beside(&Url::parse(&site.page("/sign-in")).unwrap());
  let mut window = Window { screen };
  window.is_called("Sign in");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Signed in as Kim"
  });
  let goes_into = |window: &mut Window<'_>, folder: &str| {
    window.screen.wait(Duration::from_secs(1));
    window.screen.click("under-box-project");
    window.screen.click(&format!("choose-project-{folder}"));
    window.screen.settle();
  };
  let is_left_behind = |screen: &mut Screen<'_>| screen.is_there("browser-left-behind");
  for control in ["checkbox", "radio", "range", "colour", "text", "select"] {
    window.goes_to(&format!("{}/fields?{control}", site.address()), "Fields for Kim");
    window.rests();
    goes_into(&mut window, PHOTO_SORTER);
    window.is_called("Fields for nobody");
    assert!(
      !is_left_behind(&mut window.screen),
      "an untouched {control} counts as written in"
    );
    goes_into(&mut window, FERRY_TIMES);
    window.is_called("Fields for Kim");
  }
  for (control, (x, y)) in [
    ("checkbox", (20.0, 20.0)),
    ("radio", (20.0, 20.0)),
    ("range", (60.0, 70.0)),
    ("colour", (60.0, 70.0)),
  ] {
    window.goes_to(&format!("{}/fields?{control}", site.address()), "Fields for Kim");
    window.rests();
    window.presses_once((x, y), &format!("a {control} is changed"), |screen| {
      title(screen) == format!("Changed {control}")
    });
    goes_into(&mut window, PHOTO_SORTER);
    window.until(&format!("it asks after a changed {control}"), is_left_behind);
    assert_eq!(title(&window.screen), format!("Changed {control}"));
    goes_into(&mut window, FERRY_TIMES);
    window.screen.click("browser-reload");
    window.is_called("Fields for Kim");
  }
  window.ends();
}

#[test]
fn browser_real_page_that_a_link_has_opened_has_the_keyboard() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/links", site.address()), "Links");
  window.presses_once((50.0, 50.0), "a page is opened", |screen| title(screen) == "Later");
  window.rests();
  window.screen.key("Enter");
  window.is_called("Later Enter");
  window.ends();
}
