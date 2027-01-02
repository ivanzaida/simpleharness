use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use simpleharness_ui::settings_sidebar::{Page, Project, SettingsSidebar};
use simpleharness_ui::sidebar::WIDTH;

use crate::controls::Paper;
use crate::support::Screen;

const SIZE: (u32, u32) = (600, 480);
const REST: Duration = Duration::from_secs(1);
const RIGHT_TO_LEFT: &str = "جداول-العبارات-الشتوية-لميناء-الشمال-كما-كتبها-مكتب-الميناء";
const PAGES: [(Page, &str); 6] = [
  (Page::General, "side-general"),
  (Page::Agents, "side-agents"),
  (Page::Usage, "side-usage"),
  (Page::Servers, "side-servers"),
  (Page::Worktrees, "side-worktrees"),
  (Page::Devices, "side-devices"),
];

struct Stage {
  screen: Screen,
  open: Signal<Page>,
  is_disabled: Signal<bool>,
  opened: Arc<Mutex<Vec<Option<Page>>>>,
}

impl Stage {
  fn of(projects: impl IntoIterator<Item = Project>) -> Self {
    let (open, is_disabled) = (Signal::new(Page::General), Signal::new(false));
    let opened = Arc::<Mutex<Vec<Option<Page>>>>::default();
    let (opens, goes_back) = (opened.clone(), opened.clone());
    let sidebar = SettingsSidebar {
      id: "side".into(),
      open: Page::General,
      projects: projects.into_iter().collect(),
      has_devices: true,
      are_pages_disabled: false,
      open_entry: ElementRef::new(),
      on_open: Arc::new(move |page| opens.lock().unwrap().push(Some(page.clone()))),
      on_back: Arc::new(move || goes_back.lock().unwrap().push(None)),
    };
    let (page, disables) = (open.clone(), is_disabled.clone());
    let mut screen = Screen::of(SIZE, move |_| {
      let sidebar = SettingsSidebar {
        open: page.get(),
        are_pages_disabled: disables.get(),
        ..sidebar.clone()
      };
      Column::new().size(WIDTH, SIZE.1 as f32).child(sidebar).into()
    });
    screen.settle();
    Self {
      screen,
      open,
      is_disabled,
      opened,
    }
  }

  fn opened(&self) -> Vec<Option<Page>> {
    std::mem::take(&mut self.opened.lock().unwrap())
  }

  fn opens(&mut self, page: Page) {
    self.open.set(page);
    self.screen.settle();
  }

  fn marked(&mut self) -> Vec<String> {
    let mut all = self.screen.ids("side-");
    all.retain(|id| self.screen.said(id, "a11y_selected").as_deref() == Some("true"));
    all
  }
}

fn project(folder: &str, name: &str) -> Project {
  Project {
    id: folder.into(),
    folder: folder.into(),
    differs_in: None,
    name: name.to_owned(),
  }
}

fn hundred() -> impl Iterator<Item = Project> {
  (0..100).map(|number| project(&format!("project-{number}"), &format!("ferry-times-{number}")))
}

fn of(folder: &str) -> Page {
  Page::Project(folder.into())
}

#[test]
fn settings_sidebar_says_what_was_pressed_and_marks_what_is_open() {
  let mut stage = Stage::of([
    project(r"E:\code\ferry-times", "ferry-times"),
    project(r"D:\old\ferry-times", "ferry-times"),
  ]);
  let projects = [
    (of(r"E:\code\ferry-times"), r"side-E:\code\ferry-times"),
    (of(r"D:\old\ferry-times"), r"side-D:\old\ferry-times"),
  ];
  for (page, id) in PAGES.into_iter().chain(projects) {
    stage.screen.click(id);
    assert_eq!(stage.opened(), [Some(page.clone())]);
    stage.opens(page);
    assert_eq!(stage.marked(), [id]);
  }
  stage.screen.click("side-back");
  assert_eq!(stage.opened(), [None]);
}

#[test]
fn settings_sidebar_says_which_of_two_projects_with_the_same_name_it_is() {
  const NEW: &str = r"E:\code\ferry-times";
  const OLD: &str = r"D:\old\ferry-times";
  let mut stage = Stage::of([project(NEW, "ferry-times"), project(OLD, "ferry-times")]);
  let screen = &mut stage.screen;
  for folder in [NEW, OLD] {
    screen.hover(&format!("side-{folder}"));
    screen.wait(REST);
    assert!(screen.shows(folder));
  }
  screen.picture("settings-sidebar-same-name");
  screen.leave();
  screen.wait(REST);
  // It fades out, and nothing but what the pointer comes to asks for a frame here.
  screen.hover("side-general");
  assert!(!screen.shows(OLD));
  while screen.focus() != Some(format!("side-{OLD}")) {
    screen.key("Tab");
  }
  screen.wait(REST);
  assert!(screen.shows(OLD), "the keyboard reads it too");
}

#[test]
fn settings_sidebar_lays_no_tip_over_the_link_that_is_pressed_next() {
  const ROWS: usize = 4;
  let folder = |at: usize| format!("E:/work/of-the-harbour-office/timetables-of-the-winter-{at}");
  let mut stage = Stage::of((0..ROWS).map(|at| project(&folder(at), &format!("winter-{at}"))));
  for (from, to) in (1..ROWS).flat_map(|at| [(at - 1, at), (at, at - 1)]) {
    let screen = &mut stage.screen;
    screen.leave();
    screen.wait(REST);
    screen.hover(&format!("side-{}", folder(from)));
    screen.wait(REST);
    assert!(screen.shows(&folder(from)), "{from}");
    let tip = screen.painted().last().map(|tip| tip.x).unwrap();
    assert!(tip >= WIDTH - 8.0, "{tip}");
    if (from, to) == (1, 2) {
      screen.picture("settings-sidebar-tip");
    }
    screen.click(&format!("side-{}", folder(to)));
    assert_eq!(stage.opened(), [Some(of(&folder(to)))], "after {from}");
  }
}

#[test]
fn settings_sidebar_scrolls_with_a_hundred_projects() {
  let mut stage = Stage::of(hundred());
  let screen = &mut stage.screen;
  let general = screen.bounds("side-general");
  assert!(screen.in_view("side-project-0") && !screen.in_view("side-project-99"));
  screen.scroll("side-project-2", 100_000.0);
  screen.settle();
  assert!(screen.in_view("side-project-99") && !screen.in_view("side-project-0"));
  assert_eq!(screen.bounds("side-general"), general);
  let last = screen.bounds("side-project-99");
  assert!(last.y + last.height <= SIZE.1 as f32);
}

#[test]
fn settings_sidebar_scrolls_with_the_wheel_held_down_and_opens_nothing() {
  let mut stage = Stage::of(hundred());
  let general = stage.screen.bounds("side-general");
  stage.screen.drag_wheel("side-project-2", (0.0, 60.0));
  assert!(!stage.screen.in_view("side-project-0"));
  assert_eq!(stage.screen.bounds("side-general"), general);
  assert_eq!(stage.opened(), []);
}

#[test]
fn settings_sidebar_hears_a_press_on_the_whole_of_a_project_beside_the_scroll_bar() {
  let mut stage = Stage::of(hundred().take(20));
  let row = stage.screen.bounds("side-project-0");
  // lurq gives the bar no press before it was drawn.
  let quads = stage.screen.painted();
  let bar = quads.iter().find(|quad| (quad.x, quad.width) == (WIDTH - 4.0, 4.0));
  let middle = row.y + row.height / 2.0;
  assert!(bar.is_some_and(|bar| (bar.y..bar.y + bar.height).contains(&middle)));
  for from_edge in [1.0, 3.0] {
    let x = row.x + row.width - from_edge;
    stage.screen.click_at(x, middle, MouseButton::Left, 1);
    assert_eq!(stage.opened(), [Some(of("project-0"))], "{from_edge} from its edge");
  }
}

#[test]
fn settings_sidebar_shows_the_project_that_was_opened_elsewhere() {
  let mut stage = Stage::of(hundred());
  stage.opens(of("project-80"));
  assert!(stage.screen.in_view("side-project-80"));
  let place = stage.screen.bounds("side-project-80");
  stage.opens(of("project-79"));
  assert_eq!(stage.screen.bounds("side-project-80"), place, "it was in view already");

  stage.screen.scroll("side-project-80", -100_000.0);
  stage.screen.settle();
  stage.is_disabled.set(true);
  stage.screen.settle();
  assert!(
    !stage.screen.in_view("side-project-79"),
    "one looks at the others meanwhile"
  );
}

#[test]
fn settings_sidebar_leaves_only_the_way_back_while_nothing_answers() {
  let mut stage = Stage::of([project("ferry", "ferry-times")]);
  stage.is_disabled.set(true);
  stage.screen.settle();
  for id in [
    "side-general",
    "side-agents",
    "side-usage",
    "side-servers",
    "side-devices",
    "side-ferry",
  ] {
    stage.screen.click(id);
    assert_eq!(stage.opened(), [], "{id}");
  }
  stage.screen.click("side-back");
  assert_eq!(stage.opened(), [None]);
  assert_eq!(stage.marked(), ["side-general"]);
}

#[test]
fn settings_sidebar_has_no_heading_without_projects() {
  let mut stage = Stage::of([]);
  assert!(stage.screen.shows("MCP servers") && !stage.screen.shows("Projects"));
}

#[test]
fn settings_sidebar_cuts_long_names() {
  let long = "timetables-of-the-harbour-office-".repeat(6);
  let names = [long, RIGHT_TO_LEFT.repeat(3)];
  let mut stage = Stage::of(names.each_ref().map(|name| project(&format!(r"E:\code\{name}"), name)));
  let screen = &mut stage.screen;
  assert_eq!(screen.sticks_out_of("side"), [""; 0]);
  for id in names.map(|name| format!(r"side-E:\code\{name}")) {
    let id = id.as_str();
    let row = screen.bounds(id);
    assert_eq!((row.x, row.width, row.height), (8.0, WIDTH - 16.0, 32.0), "{id}");
    let before = screen.texts().len();
    screen.hover(id);
    screen.wait(REST);
    assert!(
      screen.texts().len() > before + 150,
      "the whole is said under the pointer"
    );
    screen.leave();
    screen.wait(REST);
    screen.hover("side-general");
  }
}

#[test]
fn settings_sidebar_works_with_the_keys_alone() {
  let mut stage = Stage::of([project("ferry", "ferry-times")]);
  for id in [
    "side-back",
    "side-general",
    "side-agents",
    "side-usage",
    "side-servers",
    "side-worktrees",
    "side-devices",
    "side-ferry",
  ] {
    stage.screen.key("Tab");
    assert_eq!(stage.screen.focus().as_deref(), Some(id));
  }
  stage.screen.key("Enter");
  assert_eq!(stage.opened(), [Some(of("ferry"))]);
}

#[test]
fn settings_sidebar_follows_the_theme() {
  Paper(Stage::of(hundred()).screen).follows_the_theme();
}
