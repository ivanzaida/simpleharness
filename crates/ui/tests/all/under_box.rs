use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use simpleharness_link::approval::Mode;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::under_box::SettingsRow;

use crate::support::Screen;

const WIDTH: u32 = 656;
const ARROW: char = '\u{e06d}';
const REST: Duration = Duration::from_millis(600);

#[derive(Clone)]
struct Row {
  project: Signal<String>,
  account: Signal<Option<String>>,
  mode: Signal<Mode>,
  tools: Signal<usize>,
  can: [bool; 4],
  handles: Arc<Mutex<Vec<Handle>>>,
}

impl Row {
  fn new(can: [bool; 4]) -> Self {
    Self {
      project: Signal::new("ferry-times".to_owned()),
      account: Signal::new(Some("Personal".to_owned())),
      mode: Signal::new(Mode::Write),
      tools: Signal::new(45),
      can,
      handles: Arc::default(),
    }
  }

  fn screen(&self, width: u32) -> Screen {
    let own = self.clone();
    let mut screen = Screen::of((width, 200), move |ctx| own.shown(ctx).into());
    screen.settle();
    screen
  }

  fn shown(&self, ctx: &mut Ctx) -> SettingsRow {
    let mut handles = self.handles.lock().unwrap();
    while handles.len() < 4 {
      handles.push(Handle::new(ctx));
    }
    let menu = |at: usize| self.can[at].then(|| handles[at].clone());
    SettingsRow {
      id: "row".into(),
      project: self.project.get(),
      project_menu: menu(0),
      account: self.account.get(),
      account_menu: menu(1),
      mode: self.mode.get(),
      mode_menu: menu(2),
      tools_on: self.tools.get(),
      tools_menu: menu(3),
    }
  }

  fn is_open(&self, at: usize) -> bool {
    self.handles.lock().unwrap()[at].is_open()
  }
}

fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

fn is_short(screen: &Screen) -> bool {
  let short = [says(screen, "row-mode"), says(screen, "row-tools")].map(|says| says.is_empty());
  assert_eq!(short[0], short[1], "both go at once");
  short[0]
}

#[track_caller]
fn about(is: f32, drawn: f32, what: &str) {
  assert!((is - drawn).abs() <= 2.0, "{what} is {is} and drawn {drawn}");
}

#[test]
fn under_box_is_as_large_as_drawn() {
  let mut screen = Row::new([false, true, true, true]).screen(WIDTH);
  let row = screen.bounds("row");
  assert_eq!((row.width, row.height), (656.0, 24.0));
  // Four pixels around each belong to what is pressed, and are not drawn.
  for (id, x, width) in [
    ("row-project", 12.0, 81.0),
    ("row-mode", 12.0 + 81.0 + 16.0 + 84.0 + 16.0, 130.0),
    ("row-tools", 564.0, 80.0),
  ] {
    let part = screen.bounds(id);
    about(part.x + 4.0, x, id);
    about(part.width - 8.0, width, id);
  }
}

#[test]
fn under_box_has_an_arrow_only_where_something_can_be_chosen() {
  let parts = ["row-project", "row-account", "row-mode", "row-tools"];
  for can in [[false; 4], [true; 4], [false, true, true, true]] {
    let mut screen = Row::new(can).screen(WIDTH);
    let arrows = parts.map(|id| screen.text(id).contains(ARROW));
    assert_eq!(arrows, can);
    let mut passed = Vec::new();
    for _ in 0..4 {
      screen.key("Tab");
      passed.extend(screen.focus());
    }
    passed.dedup();
    let expected: Vec<_> = parts
      .iter()
      .zip(can)
      .filter(|(_, can)| *can)
      .map(|(id, _)| *id)
      .collect();
    assert_eq!(passed[..expected.len()], expected);
  }
}

#[test]
fn under_box_says_what_is_chosen() {
  let row = Row::new([true; 4]);
  let mut screen = row.screen(WIDTH);
  let parts = ["row-project", "row-account", "row-mode", "row-tools"];
  assert_eq!(
    parts.map(|id| says(&screen, id)),
    ["ferry-times", "Personal", "Workspace write", "45 tools on"]
  );
  row.mode.set(Mode::Autopilot);
  row.tools.set(1);
  row.account.set(None);
  screen.settle();
  assert!(!screen.is_there("row-account"));
  assert_eq!(says(&screen, "row-mode"), "Autopilot");
  assert_eq!(says(&screen, "row-tools"), "1 tool on");
}

#[test]
fn under_box_opens_the_menu_of_what_was_pressed() {
  let row = Row::new([true; 4]);
  for width in [WIDTH, 320] {
    let mut screen = row.screen(width);
    for (at, id) in ["row-project", "row-account", "row-mode", "row-tools"]
      .iter()
      .enumerate()
    {
      screen.click(id);
      assert!(row.is_open(at), "{id} at {width}");
      screen.click(id);
      assert!(!row.is_open(at), "{id} at {width}");
    }
  }
  let mut screen = row.screen(WIDTH);
  let renders = screen.renders(|screen| screen.click("row-mode"));
  assert!(!renders.contains_key("Part"), "{renders:?}");
}

#[test]
fn under_box_gives_up_words_before_it_cuts_names() {
  let row = Row::new([true; 4]);
  let mut screen = row.screen(WIDTH);
  assert!(!is_short(&screen));
  let (project, account) = (screen.bounds("row-project").width, screen.bounds("row-account").width);
  let needed = {
    let (mode, tools) = (screen.bounds("row-mode"), screen.bounds("row-tools"));
    (mode.x + mode.width + 8.0 + tools.width + 8.0).ceil() as u32
  };

  screen.resize(needed, 200);
  screen.settle();
  assert!(!is_short(&screen), "all of it fits into {needed}");
  screen.resize(needed - 2, 200);
  screen.settle();
  assert!(is_short(&screen));
  assert_eq!(screen.label("row-mode"), "Workspace write");
  assert_eq!(screen.label("row-tools"), "45 tools on");
  assert_eq!(screen.bounds("row-project").width, project, "no name is cut yet");
  assert_eq!(screen.bounds("row-account").width, account);
  screen.resize(needed, 200);
  screen.settle();
  assert!(!is_short(&screen), "the words come back");
}

#[test]
fn under_box_cuts_the_longer_name_first() {
  let row = Row::new([true; 4]);
  let project = row.screen(WIDTH).bounds("row-project").width;
  row
    .account
    .set(Some("kim.andersen-lindqvist@harbour-office.example".to_owned()));
  let mut screen = row.screen(320);
  assert_eq!(screen.bounds("row-project").width, project);
  assert!(screen.bounds("row-account").width >= 100.0);
}

#[test]
fn under_box_makes_up_its_mind_again_for_other_names() {
  let row = Row::new([true; 4]);
  let mut screen = row.screen(500);
  assert!(!is_short(&screen));
  row.project.set("harbour-office-winter-timetable-import".to_owned());
  screen.settle();
  assert!(is_short(&screen));
  row.project.set("ferry-times".to_owned());
  screen.settle();
  assert!(!is_short(&screen));
  row
    .account
    .set(Some("kim.andersen-lindqvist@harbour-office.example".to_owned()));
  screen.settle();
  assert!(is_short(&screen));
}

#[test]
fn under_box_says_in_a_tooltip_what_its_symbols_mean() {
  for can in [true, false] {
    let mut screen = Row::new([can; 4]).screen(320);
    assert!(is_short(&screen));
    for (id, says) in [("row-mode", "Workspace write"), ("row-tools", "45 tools on")] {
      assert_eq!(screen.label(id), says);
      assert!(!screen.shows(says), "{says} is there without the pointer");
      screen.hover(id);
      screen.wait(REST);
      assert!(screen.shows(says), "{says}");
      screen.leave();
      screen.wait(REST);
    }
  }
}

#[test]
fn under_box_says_a_name_whole_where_it_is_cut() {
  let (project, account) = (
    "harbour-office-winter-timetable-import-and-everything-that-belongs-to-it",
    "kim.andersen-lindqvist@harbour-office.example",
  );
  for can in [true, false] {
    let row = Row::new([can; 4]);
    row.project.set(project.to_owned());
    row.account.set(Some(account.to_owned()));
    for (width, times) in [(400, 2), (1200, 1)] {
      let mut screen = row.screen(width);
      for (id, name) in [("row-project", project), ("row-account", account)] {
        assert_eq!(screen.texts().matches(name).count(), 1);
        screen.hover(id);
        screen.wait(REST);
        assert_eq!(screen.texts().matches(name).count(), times, "{name} at {width}");
        screen.leave();
        screen.wait(REST);
      }
    }
  }
}

#[test]
fn under_box_fits_where_there_is_little_room() {
  let long = "harbour-office-".repeat(14);
  for (project, account) in [
    ("ferry-times", "Personal"),
    (&*long, "Personal"),
    ("ferry-times", &*long),
    (&*long, &*long),
    ("مواعيد-العبارات", "مواعيد"),
  ] {
    for can in [[true; 4], [false; 4]] {
      let row = Row::new(can);
      row.project.set(project.to_owned());
      row.account.set(Some(account.to_owned()));
      for width in [320, 400, WIDTH] {
        let mut screen = row.screen(width);
        let out = screen.sticks_out_of("row");
        assert!(out.is_empty(), "{project} of {account} at {width}: {out:#?}");
        let (mode, tools) = (screen.bounds("row-mode"), screen.bounds("row-tools"));
        assert!(mode.x + mode.width <= tools.x, "{mode:?} {tools:?}");
        assert!(tools.x + tools.width <= width as f32, "{tools:?}");
      }
    }
  }
}

#[test]
fn under_box_writes_out_what_a_stranger_hides() {
  let row = Row::new([true; 4]);
  row.project.set("ferry\u{202e}semit".to_owned());
  row.account.set(Some("Per\u{200b}sonal".to_owned()));
  let screen = row.screen(WIDTH);
  assert!(!screen.text("row").contains(['\u{202e}', '\u{200b}']));
}
