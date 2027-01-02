use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row as Across};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::menu::{Handle, Menu, choice, item};
use simpleharness_ui::rows::badge;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::under_box::{
  CanHaveWorktree, Opens, Places, SettingsRow, Works, mode_menu, places_menu, project, project_menu, ring, servers_menu,
};
use simpleharness_ui::words::mode_symbol;

use crate::support::Screen;
use crate::words::english;

const WIDTH: u32 = 656;
const ARROW: char = '\u{e06d}';
const REST: Duration = Duration::from_millis(600);

#[derive(Clone)]
struct Row {
  project: Signal<String>,
  works: Signal<Option<Works>>,
  account: Signal<Option<String>>,
  trouble: Signal<Option<String>>,
  mode: Signal<Mode>,
  plans_first: Signal<bool>,
  tools: Signal<usize>,
  can: [bool; 5],
  handles: Arc<Mutex<Vec<Handle>>>,
}

impl Row {
  fn new([project, account, mode, tools]: [bool; 4]) -> Self {
    Self {
      project: Signal::new("ferry-times".to_owned()),
      works: Signal::new(None),
      account: Signal::new(Some("Personal".to_owned())),
      trouble: Signal::new(None),
      mode: Signal::new(Mode::Write),
      plans_first: Signal::new(false),
      tools: Signal::new(45),
      can: [project, account, mode, tools, project],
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
    while handles.len() < 5 {
      handles.push(Handle::new(ctx));
    }
    let menu = |at: usize| self.can[at].then(|| handles[at].clone());
    SettingsRow {
      id: "row".into(),
      project: self.project.get(),
      project_menu: menu(0),
      computer: None,
      computers_menu: None,
      works: self.works.get(),
      places_menu: menu(4),
      account: self.account.get(),
      account_trouble: self.trouble.get(),
      account_menu: menu(1),
      mode: self.mode.get(),
      plans_first: self.plans_first.get(),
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

const LONG_PROJECT: &str = "harbour-office-winter-timetable-import-and-everything-that-belongs-to-it";
const LONG_ACCOUNT: &str = "kim.andersen-lindqvist@harbour-office.example";

#[test]
fn under_box_cuts_the_project_then_the_account_and_only_then_the_words() {
  let row = Row::new([true; 4]);
  row.project.set(LONG_PROJECT.to_owned());
  row.account.set(Some(LONG_ACCOUNT.to_owned()));
  for (trouble, least) in [(None, 80.0), (Some("Key refused"), 159.0)] {
    row.trouble.set(trouble.map(str::to_owned));
    let mut screen = row.screen(1200);
    let widths = |screen: &mut Screen| ["row-project", "row-account"].map(|id| screen.bounds(id).width);
    let words = ["row-mode", "row-tools"].map(|id| screen.bounds(id).width);
    let mut before = widths(&mut screen);
    let (whole, mut width) = (before[1], 1200);
    while !is_short(&screen) {
      let now = widths(&mut screen);
      assert_eq!(
        ["row-mode", "row-tools"].map(|id| screen.bounds(id).width),
        words,
        "at {width}"
      );
      assert_eq!(screen.sticks_out_of("row"), [""; 0], "at {width}");
      if now[1] < whole - 1.0 {
        assert!(now[0] <= 81.0, "the project is still {} wide at {width}", now[0]);
      }
      before = now;
      width -= if now[1] > 200.0 { 25 } else { 1 };
      screen.resize(width, 200);
      screen.settle();
    }
    about(before[0], 80.0, "the project");
    about(before[1], least, "the account");
    screen.picture(&format!("under-box-without-words-{least}"));
    screen.resize(width + 1, 200);
    screen.settle();
    screen.picture(&format!("under-box-cut-names-{least}"));
    assert!(!is_short(&screen), "the words come back");
  }
}

#[test]
fn under_box_always_says_autopilot() {
  for (project, account) in [("ferry-times", "Personal"), (LONG_PROJECT, LONG_ACCOUNT)] {
    for trouble in [None, Some("Key refused".to_owned())] {
      let row = Row::new([true; 4]);
      row.project.set(project.to_owned());
      row.account.set(Some(account.to_owned()));
      row.trouble.set(trouble);
      row.mode.set(Mode::Autopilot);
      let mut screen = row.screen(340);
      assert_eq!(says(&screen, "row-mode"), "Autopilot");
      assert_eq!(says(&screen, "row-tools"), "");
      assert_eq!(screen.label("row-tools"), "45 tools on");
      assert_eq!(screen.sticks_out_of("row"), [""; 0]);
      screen.picture("under-box-autopilot");
    }
  }
}

#[test]
fn under_box_says_what_is_wrong_with_an_account_whatever_its_name() {
  let row = Row::new([true; 4]);
  row.trouble.set(Some("Signed out".to_owned()));
  let mut screen = row.screen(WIDTH);
  assert_eq!(says(&screen, "row-account"), "Personal · Signed out");
  let quads = screen.painted();
  let attention = quads.iter().find_map(|quad| match &quad.content {
    QuadContent::Text { text, style, .. } if text.contains("Signed out") => Some(style.color),
    _ => None,
  });
  assert_eq!(attention, Some(Shade::Attention.value(Theme::Dark)));
  let is_symbol = |text: &str| text.chars().all(|char| ('\u{e000}'..='\u{f8ff}').contains(&char));
  let is_orange_symbol = |quad: &Quad| match &quad.content {
    QuadContent::Text { text, style, .. } => is_symbol(text) && Some(style.color) == attention,
    _ => false,
  };
  assert!(!quads.iter().any(is_orange_symbol), "only what it says is orange");
  screen.picture("under-box-signed-out");
  let long = "kim.andersen-lindqvist@harbour-office.example".repeat(3);
  row.account.set(Some(long.clone()));
  for can in [true, false] {
    let row = Row {
      can: [can; 5],
      ..row.clone()
    };
    for width in [320, 400, WIDTH] {
      let mut screen = row.screen(width);
      assert!(says(&screen, "row-account").ends_with(" · Signed out"));
      assert_eq!(screen.sticks_out_of("row"), [""; 0], "at {width}");
    }
  }
}

#[test]
fn under_box_says_where_a_chat_works() {
  let row = Row::new([true; 4]);
  let mut screen = row.screen(WIDTH);
  assert!(!screen.is_there("row-works"));
  for (works, says_it) in [
    (Works::InProject, "In the project"),
    (Works::InNewWorktree, "New worktree"),
    (
      Works::InWorktree {
        branch: "last-csv-row".into(),
      },
      "last-csv-row",
    ),
  ] {
    row.works.set(Some(works));
    screen.settle();
    assert!(
      says(&screen, "row-works").ends_with(says_it),
      "{}",
      says(&screen, "row-works")
    );
  }
  let (project, works, account) = (
    screen.bounds("row-project"),
    screen.bounds("row-works"),
    screen.bounds("row-account"),
  );
  assert!(project.x < works.x && works.x < account.x);
  let long = "skip-duplicate-imports-from-two-cameras".repeat(4);
  row.works.set(Some(Works::InWorktree {
    branch: long.as_str().into(),
  }));
  row.trouble.set(Some("92% used".to_owned()));
  screen.settle();
  assert!(
    says(&screen, "row-project").ends_with("ferry-times"),
    "the branch gives way first"
  );
  assert!(says(&screen, "row-account").ends_with("92% used"));
  assert_eq!(screen.sticks_out_of("row"), [""; 0]);
  screen.hover("row-works");
  screen.wait(REST);
  assert!(screen.shows(&long), "it is there whole");
}

#[test]
fn under_box_offers_a_new_worktree_or_says_why_there_is_none() {
  let chosen = Arc::new(Mutex::new(Vec::new()));
  for (can_have_worktree, says_it, can_be) in [
    (
      CanHaveWorktree::Yes { uncommitted: Some(1) },
      "Your 1 uncommitted file and what git ignores, such as .env, are not in it.",
      true,
    ),
    (
      CanHaveWorktree::Yes { uncommitted: Some(0) },
      "What git ignores, such as .env, is not in it.",
      true,
    ),
    (
      CanHaveWorktree::Yes { uncommitted: None },
      "What is not committed and what git ignores, such as .env, are not in it.",
      true,
    ),
    (
      CanHaveWorktree::No {
        why: "A worktree needs a first commit.".into(),
      },
      "A worktree needs a first commit.",
      false,
    ),
  ] {
    let (kept, words, took): (Mutex<Option<Handle>>, _, _) = (Mutex::default(), english(), chosen.clone());
    let mut screen = Screen::of((700, 600), move |ctx| {
      let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
      let button = handle.on(quiet("Opens it")).id("button").mount(ctx);
      let places = Places {
        branch_or_commit: Some("main".into()),
        in_worktree: false,
        can_have_worktree: can_have_worktree.clone(),
      };
      let took = took.clone();
      let menu = places_menu(&words, &handle, &places, move |in_worktree| {
        took.lock().unwrap().push(in_worktree);
      });
      Column::new().child(Across::new().child(button).child(menu)).into()
    });
    screen.click("button");
    screen.settle();
    assert_eq!(screen.bounds("places-menu").width, 300.0);
    assert!(
      says(&screen, "places-menu").contains(says_it),
      "{}",
      says(&screen, "places-menu")
    );
    screen.click("in-worktree");
    screen.settle();
    let chosen = std::mem::take(&mut *chosen.lock().unwrap());
    assert_eq!(chosen, if can_be { vec![true] } else { Vec::new() });
  }
}

#[test]
fn under_box_makes_up_its_mind_again_for_other_names() {
  let row = Row::new([true; 4]);
  let short = Some("Me".to_owned());
  row.account.set(short.clone());
  let mut screen = row.screen(412);
  assert!(!is_short(&screen));
  for _ in 0..2 {
    row.account.set(Some(LONG_ACCOUNT.to_owned()));
    screen.settle();
    assert!(is_short(&screen));
    row.account.set(short.clone());
    screen.settle();
    assert!(!is_short(&screen));
  }
  row.account.set(Some(LONG_ACCOUNT.to_owned()));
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
  let (project, account) = (LONG_PROJECT, LONG_ACCOUNT);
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

type Makes = fn(&Handle, Opens) -> Menu;

fn hangs(makes: Makes, opens: Opens, fills: impl Fn(Menu) -> Menu + Send + Sync + 'static) -> Screen {
  let kept: Mutex<Option<Handle>> = Mutex::default();
  let mut screen = Screen::of((700, 600), move |ctx| {
    let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
    let button = handle.on(quiet("Opens it")).id("button").mount(ctx);
    let menu = fills(makes(&handle, opens)).id("menu");
    let button = Across::new().child(button).child(menu);
    Column::new()
      .padding_top(280.0)
      .padding_start(300.0)
      .child(button)
      .into()
  });
  screen.click("button");
  screen.settle();
  screen
}

#[test]
fn under_box_hangs_its_menus_where_they_are_drawn() {
  let line = |menu: Menu| menu.item(item("ferry-times"));
  for (makes, width, away, is_at_the_end) in [
    (project_menu as Makes, 280.0, 4.0, false),
    (mode_menu, 372.0, 4.0, false),
    (servers_menu, 284.0, 8.0, true),
  ] {
    for opens in [Opens::Above, Opens::Below] {
      let mut screen = hangs(makes, opens, line);
      let (button, menu) = (screen.bounds("button"), screen.bounds("menu"));
      assert_eq!(menu.width, width);
      match is_at_the_end {
        true => assert_eq!(menu.x + menu.width, button.x + button.width + 8.0),
        false => assert_eq!(menu.x, button.x - 8.0),
      }
      match opens {
        Opens::Above => assert_eq!(menu.y + menu.height, button.y - away),
        Opens::Below => assert_eq!(menu.y, button.y + button.height + away),
      }
    }
  }
}

#[test]
fn under_box_lays_out_the_modes_as_drawn() {
  let words = english();
  let mut screen = hangs(mode_menu, Opens::Above, move |menu| {
    let modes = [Mode::Read, Mode::Write, Mode::Autopilot];
    menu.items(modes.map(|mode| choice(mode_symbol(mode), &words.mode(mode), &words.mode_says(mode))))
  });
  about(screen.bounds("menu").height, 198.0, "the menu");
}

#[test]
fn under_box_cuts_the_folder_of_a_project_after_its_name() {
  let deep = r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand";
  let long = "harbour-office-".repeat(14);
  for (name, folder) in [
    ("ferry-times", r"E:\code"),
    ("D:", ""),
    ("ferry-times", deep),
    (&*long, deep),
    ("مواعيد-العبارات", deep),
  ] {
    let (name, folder) = (name.to_owned(), folder.to_owned());
    let mut screen = hangs(project_menu, Opens::Below, move |menu| {
      menu.item(project(&name, &folder).checked(true))
    });
    let out = screen.sticks_out_of("menu");
    assert!(out.is_empty(), "{out:#?}");
    let menu = screen.bounds("menu");
    assert!((280.0..=320.0).contains(&menu.width), "{menu:?}");
  }
}

#[test]
fn under_box_leaves_the_end_of_a_folder_that_is_cut() {
  let deep = r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand";
  let mut screen = hangs(project_menu, Opens::Below, move |menu| {
    menu
      .item(project("ferry-times", deep).id("deep"))
      .item(project("photo-sorter", r"E:\code").id("short"))
  });
  assert_eq!(says(&screen, "deep"), format!("ferry-times · {deep}"));
  let line = screen.bounds("deep");
  let painted = screen.painted();
  let is_cut = |quad: &Quad| matches!(&quad.content, QuadContent::Text { text, .. } if text.starts_with('…') && text.ends_with(r"\checked-by-hand"));
  assert!(painted.iter().any(is_cut));
  screen.picture("under-box-deep-folder");
  screen.hover_at(line.x + line.width - 60.0, line.y + line.height / 2.0);
  screen.wait(REST);
  screen.picture("under-box-deep-folder-tip");
  assert_eq!(screen.texts().matches(deep).count(), 2);
  assert_eq!(screen.texts().matches(&format!("· {deep}")).count(), 1);
}

#[test]
fn under_box_has_a_ring_as_large_as_a_letter() {
  let mut screen = Screen::of((200, 100), |_| {
    let ring = Element::from(ring()).id("ring");
    Across::new().child(ring).child(badge("GitHub").id("letter")).into()
  });
  let (ring, letter) = (screen.bounds("ring"), screen.bounds("letter"));
  assert_eq!((ring.width, ring.height), (letter.width, letter.height));
}
