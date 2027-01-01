use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::icon_button;
use simpleharness_ui::marks::Colours;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::rows::{ChatRow, Mark, ProjectRow, button};
use simpleharness_ui::screen::{time, written_with_ctrl, zone};
use simpleharness_ui::sidebar::{Near, Pressed, Shows, Sidebar, WIDTH};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::update::{Line, Stands};

use crate::controls::Paper;
use crate::drawn::THEMES;
use crate::support::Screen;

const HEIGHT: f32 = 480.0;
const SIZE: (u32, u32) = (600, 480);
const REST: Duration = Duration::from_secs(1);
const RIGHT_TO_LEFT: &str = "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء في السنة الماضية";
const LINKS: [(Pressed, &str); 4] = [
  (Pressed::NewChat, "side-new-chat"),
  (Pressed::Search, "side-search"),
  (Pressed::AddProject, "side-add"),
  (Pressed::Settings, "side-settings"),
];

type Draws = Arc<dyn Fn(Sidebar) -> Sidebar + Send + Sync>;

#[derive(Clone)]
struct Held {
  pressed: Arc<Mutex<Vec<Pressed>>>,
  draws: Draws,
}

impl PartialEq for Held {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.draws, &other.draws)
  }
}

struct Holds {
  filter: Handle,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl Component for Holds {
  type Props = Held;

  fn create(ctx: &mut Ctx) -> Self {
    let pressed = ctx.props::<Held>().pressed.clone();
    Self {
      filter: Handle::new(ctx),
      on_press: Arc::new(move |button| pressed.lock().unwrap().push(button)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let draws = ctx.props::<Held>().draws.clone();
    let sidebar = draws(Sidebar {
      id: "side".into(),
      shows: Shows::Chats,
      is_new_chat: false,
      new_chat: ElementRef::new(),
      filter: self.filter.clone(),
      adds: None,
      is_adding: false,
      refused: None,
      update: None,
      rows: Vec::new(),
      on_press: self.on_press.clone(),
    });
    let menu = menu(&self.filter)
      .id("menu")
      .width(200.0)
      .item(item("Archived chats").id("archived"));
    Column::new().size(WIDTH, HEIGHT).child(sidebar).child(menu)
  }
}

struct Stage {
  screen: Screen,
  pressed: Arc<Mutex<Vec<Pressed>>>,
}

impl Stage {
  fn of(draws: impl Fn(Sidebar) -> Sidebar + Send + Sync + 'static) -> Self {
    let held = Held {
      pressed: Arc::default(),
      draws: Arc::new(draws),
    };
    let pressed = held.pressed.clone();
    let mut screen = Screen::of(SIZE, move |ctx| ctx.mount::<Holds>(held.clone()));
    screen.settle();
    Self { screen, pressed }
  }

  fn pressed(&self) -> Vec<Pressed> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn chat(number: usize, name: &str) -> Element {
  chat_row(number, name).into()
}

fn chat_row(number: usize, name: &str) -> ChatRow {
  ChatRow {
    id: format!("chat-{number}").into(),
    name: name.to_owned(),
    mark: None,
    agent: None,
    next_message: None,
    elsewhere: None,
    age: "3d".to_owned(),
    is_selected: false,
    menu: None,
    renaming: None,
    on_click: Arc::new(|| {}),
    on_menu: Arc::new(|_| {}),
  }
}

fn hundred() -> Vec<Element> {
  (0..100).map(|number| chat(number, &format!("Chat {number}"))).collect()
}

#[test]
fn sidebar_says_what_was_pressed() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: hundred(),
    ..sidebar
  });
  for (pressed, id) in LINKS {
    stage.screen.click(id);
    assert_eq!(stage.pressed(), [pressed]);
  }
  assert!(stage.screen.text("side-new-chat").contains(&written_with_ctrl("N")));
  assert!(stage.screen.text("side-search").contains(&written_with_ctrl("K")));
  assert!(!stage.screen.is_there("side-back"));
}

#[test]
fn sidebar_tells_of_an_update_above_the_settings() {
  let states = [
    (Stands::Offered, "Update to 1.1.0"),
    (Stands::Downloading, "Downloading 1.1.0"),
    (Stands::WhenDone, "Updates when all is done"),
    (Stands::NotInstalled, "1.1.0 wasn’t installed"),
  ];
  for (stands, says) in states {
    let mut stage = Stage::of(move |sidebar| Sidebar {
      update: Some(Line {
        version: "1.1.0".into(),
        stands,
      }),
      ..sidebar
    });
    assert!(stage.screen.text("side-update").contains(says));
    let (line, settings) = (stage.screen.bounds("side-update"), stage.screen.bounds("side-settings"));
    assert_eq!((line.x, line.y + line.height), (settings.x, settings.y));
    stage.screen.click("side-update");
    assert_eq!(stage.pressed(), [Pressed::Update]);
  }
  assert!(!Stage::of(|sidebar| sidebar).screen.is_there("side-update"));
}

#[test]
fn sidebar_is_as_far_down_as_it_was_once_it_is_back() {
  let (has_place, is_over) = (Signal::new(true), Signal::new(false));
  let held = Held {
    pressed: Arc::default(),
    draws: Arc::new(|sidebar| Sidebar {
      rows: hundred(),
      ..sidebar
    }),
  };
  let (beside, over) = (has_place.clone(), is_over.clone());
  let mut screen = Screen::of(SIZE, move |ctx| {
    let (beside, over) = (beside.get(), over.get());
    let sidebar = ctx.mount_keyed_offstage::<Holds>("sidebar", held.clone(), beside || over);
    let place = Column::new().id(if over { "over" } else { "beside" });
    match over {
      true => Column::new().child(place.child(sidebar)).into(),
      false => place.child(sidebar).into(),
    }
  });
  screen.settle();
  screen.scroll("chat-3", 400.0);
  screen.settle();
  let stood = screen.bounds("chat-20").y;
  for (beside, over) in [(false, false), (false, true), (false, false), (true, false)] {
    set(&has_place, beside);
    set(&is_over, over);
    screen.settle();
    assert_eq!(screen.is_there("chat-20"), beside || over);
    if beside || over {
      assert_eq!(screen.bounds("chat-20").y, stood);
    }
  }
}

#[test]
fn sidebar_scrolls_only_what_is_below_the_heading() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: hundred(),
    ..sidebar
  });
  let screen = &mut stage.screen;
  let settings = screen.bounds("side-settings");
  assert_eq!(settings.y + settings.height, HEIGHT);
  assert_eq!((settings.x, settings.width), (8.0, WIDTH - 16.0));
  let filter = screen.bounds("side-filter");
  assert!(screen.in_view("chat-0") && !screen.in_view("chat-99"));
  screen.scroll("chat-3", 100_000.0);
  screen.settle();
  assert!(screen.in_view("chat-99") && !screen.in_view("chat-0"));
  assert_eq!(screen.bounds("side-settings"), settings);
  assert_eq!(screen.bounds("side-filter"), filter);
  let last = screen.bounds("chat-99");
  assert!(last.y + last.height <= settings.y);
}

#[test]
fn sidebar_scrolls_with_the_wheel_held_down_and_opens_nothing() {
  let opened = Arc::<Mutex<Vec<String>>>::default();
  let mut stage = Stage::of({
    let opened = opened.clone();
    move |sidebar| {
      let rows = (0..100).map(|number| {
        let (opened, name) = (opened.clone(), format!("Chat {number}"));
        let row = ChatRow {
          on_click: Arc::new({
            let name = name.clone();
            move || opened.lock().unwrap().push(name.clone())
          }),
          ..chat_row(number, &name)
        };
        row.into()
      });
      Sidebar {
        rows: rows.collect(),
        ..sidebar
      }
    }
  });
  let screen = &mut stage.screen;
  let settings = screen.bounds("side-settings");
  screen.press_wheel("chat-3");
  screen.release_wheel();
  assert!(screen.in_view("chat-0"));
  screen.drag_wheel("chat-3", (0.0, 60.0));
  assert!(!screen.in_view("chat-0"));
  assert_eq!(screen.bounds("side-settings"), settings);
  screen.drag_wheel("chat-12", (0.0, -200.0));
  assert!(screen.in_view("chat-0"));
  assert_eq!(opened.lock().unwrap().as_slice(), [""; 0]);
}

#[test]
fn sidebar_scrolls_beside_its_rows_and_hears_a_press_on_the_whole_of_each() {
  let presses = Arc::<Mutex<Vec<&str>>>::default();
  let mut stage = Stage::of({
    let presses = presses.clone();
    move |sidebar| {
      let says = |what| {
        let presses = presses.clone();
        move || presses.lock().unwrap().push(what)
      };
      let more = says("more");
      let project = ProjectRow {
        id: "project".into(),
        folder: "E:/work/ferry-times".to_owned(),
        differs_in: None,
        name: None,
        elsewhere: None,
        folded: None,
        is_selected: false,
        buttons: vec![
          icon_button("ellipsis", "More")
            .id("more")
            .on_click(move |_| more())
            .into(),
        ],
        on_click: Arc::new(says("project")),
      };
      let first = ChatRow {
        on_click: Arc::new(says("chat-0")),
        ..chat_row(0, "Read HEIC photo dates")
      };
      let others = (1..30).map(|number| chat(number, &format!("Chat {number}")));
      Sidebar {
        rows: [project.into(), first.into()].into_iter().chain(others).collect(),
        ..sidebar
      }
    }
  });
  let screen = &mut stage.screen;
  let row = screen.bounds("project");
  assert_eq!((row.x, row.x + row.width), (8.0, WIDTH - 8.0));
  let bar = screen.bar_beside("project");
  assert_eq!(bar.x, WIDTH - 4.0);

  for (id, from_edge) in [
    ("project", 1.0),
    ("project", 3.0),
    ("more", 1.0),
    ("more", 3.0),
    ("more", 5.0),
    ("chat-0", 1.0),
    ("chat-0", 3.0),
  ] {
    let place = screen.bounds(id);
    let middle = place.y + place.height / 2.0;
    assert!((bar.y..bar.y + bar.height).contains(&middle), "{id} is beside the bar");
    screen.click_at(place.x + place.width - from_edge, middle, MouseButton::Left, 1);
    screen.settle();
    let heard = std::mem::take(&mut *presses.lock().unwrap());
    assert_eq!(heard, [id], "{from_edge} from its edge");
  }
  screen.drag((bar.x + 2.0, bar.y + 10.0), (bar.x + 2.0, HEIGHT));
  screen.settle();
  assert!(screen.in_view("chat-29") && !screen.in_view("project"));
}

type Presses = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct RowProps {
  number: usize,
  presses: Presses,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    self.number == other.number
  }
}

struct NamedRow;

impl NamedRow {
  fn is_project(number: usize) -> bool {
    number.is_multiple_of(3)
  }

  fn id(number: usize) -> String {
    let what = if Self::is_project(number) { "project" } else { "chat" };
    format!("{what}-{number}")
  }

  fn whole(number: usize) -> String {
    match Self::is_project(number) {
      true => format!("E:/work/of-the-harbour-office/number-{number}"),
      false => format!("The timetables {number} of all the winters before this one"),
    }
  }
}

impl Component for NamedRow {
  type Props = RowProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RowProps { number, presses } = ctx.props::<RowProps>().clone();
    let says = |what: String| {
      let presses = presses.clone();
      move || presses.lock().unwrap().push(what.clone())
    };
    let (id, more) = (Self::id(number), format!("more-{number}"));
    let shows_more = says(more.clone());
    let more = button(ctx, "ellipsis", "More")
      .id(more)
      .on_click(move |_| shows_more())
      .mount(ctx);
    match Self::is_project(number) {
      true => Element::from(ProjectRow {
        id: id.as_str().into(),
        folder: Self::whole(number),
        differs_in: None,
        name: None,
        elsewhere: None,
        folded: None,
        is_selected: false,
        buttons: vec![more],
        on_click: Arc::new(says(id)),
      }),
      false => Element::from(ChatRow {
        menu: Some(more),
        on_click: Arc::new(says(id)),
        ..chat_row(number, &Self::whole(number))
      }),
    }
  }
}

#[test]
fn sidebar_lays_no_tip_over_what_is_pressed_next() {
  const ROWS: usize = 6;
  let presses = Presses::default();
  let mut stage = Stage::of({
    let presses = presses.clone();
    move |sidebar| {
      let row = |number: usize| {
        let presses = presses.clone();
        Element::component_keyed::<NamedRow>(number.to_string(), RowProps { number, presses })
      };
      Sidebar {
        rows: (0..ROWS).map(row).collect(),
        ..sidebar
      }
    }
  });
  let mut goes = |rests_on: &str, says: &str, next: &str| {
    let screen = &mut stage.screen;
    screen.leave();
    screen.wait(REST);
    let place = screen.bounds(rests_on);
    let before = screen.texts().matches(says).count();
    screen.hover_at(place.x + place.width.min(80.0) / 2.0, place.y + place.height / 2.0);
    screen.wait(REST);
    assert_eq!(
      screen.texts().matches(says).count(),
      before + 1,
      "{rests_on} says {says}"
    );
    if next.ends_with("-0") {
      screen.picture(&format!("sidebar-tip-{rests_on}"));
    }
    screen.click(next);
    screen.settle();
    let mut heard = std::mem::take(&mut *presses.lock().unwrap());
    heard.extend(stage.pressed().iter().map(|pressed| format!("{pressed:?}")));
    let next = LINKS
      .iter()
      .find(|(_, id)| *id == next)
      .map_or(next.to_owned(), |(of, _)| format!("{of:?}"));
    assert_eq!(heard, [next], "after {rests_on}");
  };
  for (from, to) in (1..ROWS).flat_map(|at| [(at - 1, at), (at, at - 1)]) {
    goes(&NamedRow::id(from), &NamedRow::whole(from), &NamedRow::id(to));
    goes(&format!("more-{from}"), "More", &format!("more-{to}"));
  }
  goes("side-add", "Add project", "side-search");
  goes("side-filter", "Filter chats", "project-0");
  goes("project-0", &NamedRow::whole(0), "side-add");
}

#[test]
fn sidebar_stands_at_the_bottom_with_few_rows_as_well() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: vec![chat(0, "Read HEIC photo dates")],
    ..sidebar
  });
  let settings = stage.screen.bounds("side-settings");
  assert_eq!(settings.y + settings.height, HEIGHT);
}

struct Counts {
  many: Signal<usize>,
}

impl Component for Counts {
  type Props = u8;

  fn create(ctx: &mut Ctx) -> Self {
    Self { many: ctx.signal(0) }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let many = self.many.clone();
    Column::new()
      .id("counts")
      .on_click(move |_| many.update(|many| *many += 1))
      .child(Text::new(&format!("Pressed {}", self.many.get())))
  }
}

#[test]
fn sidebar_does_not_render_with_one_of_its_rows() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: vec![Element::component::<Counts>(0), chat(1, "Read HEIC photo dates")],
    ..sidebar
  });
  stage.screen.hover("counts");
  let rendered = stage.screen.renders(|screen| screen.click("counts"));
  assert!(stage.screen.shows("Pressed 1"));
  assert_eq!(rendered.get("Counts"), Some(&1), "{rendered:?}");
  assert!(
    !rendered.contains_key("Drawn") && !rendered.contains_key("SidebarRow"),
    "{rendered:?}"
  );
}

#[test]
fn sidebar_shows_what_is_archived() {
  let is_empty = Signal::new(false);
  let read = is_empty.clone();
  let mut stage = Stage::of(move |sidebar| Sidebar {
    shows: Shows::Archived {
      mark_of_chats: Some(Mark::Needs),
    },
    rows: if read.get() { Vec::new() } else { hundred() },
    ..sidebar
  });
  assert!(stage.screen.shows("Archived chats") && !stage.screen.shows("Projects"));
  assert!(!stage.screen.shows("No archived chats"));
  let first = stage.screen.bounds("chat-0");
  let back = stage.screen.bounds("side-back");
  assert_eq!((back.y + back.height, back.width), (first.y, first.width));
  stage.screen.click("side-back");
  assert_eq!(stage.pressed(), [Pressed::BackToChats]);

  is_empty.set(true);
  stage.screen.settle();
  assert!(stage.screen.shows("No archived chats"));
  stage.screen.click("side-back");
  assert_eq!(stage.pressed(), [Pressed::BackToChats]);
}

#[test]
fn sidebar_keeps_the_place_among_the_chats_while_it_shows_what_is_archived() {
  for archived in [1, 100] {
    let is_archive = Signal::new(false);
    let read = is_archive.clone();
    let mut stage = Stage::of(move |sidebar| match read.get() {
      true => Sidebar {
        shows: Shows::Archived { mark_of_chats: None },
        rows: (200..200 + archived)
          .map(|number| chat(number, &format!("Old chat {number}")))
          .collect(),
        ..sidebar
      },
      false => Sidebar {
        rows: hundred(),
        ..sidebar
      },
    });
    let screen = &mut stage.screen;
    screen.scroll("chat-3", 1000.0);
    screen.settle();
    let place = screen.bounds("chat-35");
    assert!(screen.in_view("chat-35") && !screen.in_view("chat-3"));

    is_archive.set(true);
    screen.settle();
    assert!(
      screen.in_view("side-back") && screen.in_view("chat-200"),
      "{archived} are archived"
    );
    screen.scroll("chat-200", 1000.0);
    screen.settle();

    is_archive.set(false);
    screen.settle();
    assert_eq!(screen.bounds("chat-35"), place, "{archived} are archived");
  }
}

#[test]
fn sidebar_without_projects_leaves_the_plus_and_the_settings() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    shows: Shows::NoProjects,
    ..sidebar
  });
  assert!(stage.screen.shows("No projects yet"));
  for (_, id) in LINKS {
    stage.screen.click(id);
  }
  assert_eq!(stage.pressed(), [Pressed::AddProject, Pressed::Settings]);
  stage.screen.click("side-filter");
  stage.screen.settle();
  assert!(!stage.screen.is_there("archived"));
}

#[test]
fn sidebar_shows_nothing_while_nothing_is_known() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    shows: Shows::NothingKnown,
    refused: Some("There is no such folder.".into()),
    ..sidebar
  });
  assert_eq!(
    stage.screen.ids("side-"),
    ["side-new-chat", "side-search", "side-settings"]
  );
  for says in ["Projects", "chats", "no such folder"] {
    assert!(!stage.screen.shows(says), "{says}");
  }
  for id in ["side-new-chat", "side-search", "side-settings"] {
    stage.screen.click(id);
  }
  assert_eq!(stage.pressed(), []);
  let settings = stage.screen.bounds("side-settings");
  assert_eq!(settings.y + settings.height, HEIGHT);
}

#[test]
fn sidebar_opens_the_filter_below_its_symbol() {
  let mut stage = Stage::of(|sidebar| sidebar);
  let screen = &mut stage.screen;
  let filter = screen.bounds("side-filter");
  assert_eq!((filter.width, filter.height), (22.0, 22.0));
  screen.click("side-filter");
  screen.settle();
  let menu = screen.bounds("menu");
  assert_eq!((menu.x, menu.y), (filter.x - 8.0, filter.y + filter.height + 4.0));
  screen.click("side-filter");
  screen.settle();
  assert!(!screen.is_there("archived"));
}

#[test]
fn sidebar_adds_one_project_at_a_time() {
  let is_adding = Signal::new(false);
  let read = is_adding.clone();
  let mut stage = Stage::of(move |sidebar| Sidebar {
    is_adding: read.get(),
    refused: (!read.get()).then(|| "The folder cannot be read: access is denied.".into()),
    ..sidebar
  });
  assert!(stage.screen.text("side-refused").contains("access is denied"));
  let add = stage.screen.bounds("side-add");
  stage.screen.click("side-add");
  is_adding.set(true);
  stage.screen.settle();
  assert_eq!(stage.screen.bounds("side-add"), add);
  assert!(!stage.screen.is_there("side-refused"));
  stage.screen.click("side-add");
  assert_eq!(stage.pressed(), [Pressed::AddProject]);
}

#[test]
fn sidebar_has_the_clocks_of_its_chats_below_each_other() {
  let mut stage = Stage::of(|sidebar| {
    let row = |number, age: &str, next_message, menu| ChatRow {
      age: age.to_owned(),
      next_message,
      menu,
      ..chat_row(number, &"Broken links on mobile ".repeat(4))
    };
    let evening = Some(time("2026-03-12 18:30"));
    let more = Row::new().id("more").size(24.0, 24.0);
    let rows = vec![
      row(0, "now", evening, None).into(),
      row(1, "59m", evening, None).into(),
      row(2, "2h", evening, Some(more.into())).into(),
      row(3, "2h", None, None).into(),
    ];
    Sidebar { rows, ..sidebar }
  });
  let screen = &mut stage.screen;
  let clocks = |screen: &mut Screen| {
    let mut of = |number| screen.bounds(&format!("chat-{number}-next"));
    [0, 1, 2].map(&mut of).map(|clock| (clock.x, clock.width))
  };
  // The age ends 8 before the end of the row, and that is at 260.
  assert_eq!(clocks(screen), [(203.0, 14.0); 3]);
  assert!(!screen.is_there("chat-3-next"));
  screen.hover("chat-2");
  screen.settle();
  assert_eq!(clocks(screen), [(203.0, 14.0); 3], "it stays beside the button");
  screen.hover("chat-1-next");
  screen.wait(REST);
  assert!(screen.shows("Next message today at 18:30"));
  assert_eq!(screen.label("chat-0-next"), "Next message today at 18:30");
}

#[test]
fn sidebar_says_at_midnight_that_the_next_message_goes_today() {
  let mut stage = Stage::of(|sidebar| {
    let row = ChatRow {
      next_message: Some(time("2026-03-13 18:30")),
      ..chat_row(0, "Broken links on mobile")
    };
    Sidebar {
      rows: vec![row.into()],
      ..sidebar
    }
  });
  let screen = &mut stage.screen;
  screen.backstage.clock.set(time("2026-03-12 23:58"), zone());
  screen.wait(Duration::from_secs(60));
  assert_eq!(screen.label("chat-0-next"), "Next message tomorrow at 18:30");
  screen.wait(Duration::from_secs(60));
  assert_eq!(screen.label("chat-0-next"), "Next message today at 18:30");
}

#[test]
fn sidebar_cuts_long_names() {
  let long = "Winter timetable of the northern line ".repeat(6);
  let own = long.clone();
  let mut stage = Stage::of(move |sidebar| {
    let project = ProjectRow {
      id: "project".into(),
      folder: own.clone(),
      differs_in: None,
      name: None,
      elsewhere: None,
      folded: Some((1204, Some(Mark::Needs))),
      is_selected: false,
      buttons: Vec::new(),
      on_click: Arc::new(|| {}),
    };
    Sidebar {
      refused: Some(format!(r"E:\code\{} is a project already.", own.replace(' ', "-")).into()),
      rows: vec![project.into(), chat(0, &own), chat(1, &RIGHT_TO_LEFT.repeat(3))],
      ..sidebar
    }
  });
  let screen = &mut stage.screen;
  assert_eq!(screen.sticks_out_of("side"), [""; 0]);
  for id in ["project", "chat-0", "chat-1"] {
    let row = screen.bounds(id);
    assert_eq!((row.x, row.width, row.height), (8.0, WIDTH - 16.0, 32.0), "{id}");
  }
  let refused = screen.bounds("side-refused");
  assert!(
    refused.height > 40.0 && refused.x + refused.width <= WIDTH - 8.0,
    "{refused:?}"
  );
  screen.hover("chat-0");
  screen.wait(REST);
  assert!(
    screen.texts().matches(&*long).count() > 2,
    "the whole is said under the pointer"
  );
}

#[test]
fn sidebar_marks_a_folded_project_as_it_does_a_chat() {
  let mut stage = Stage::of(|sidebar| {
    let project = |id: &str, is_selected| ProjectRow {
      id: id.into(),
      folder: r"E:\code\photo-sorter".to_owned(),
      differs_in: None,
      name: None,
      elsewhere: None,
      folded: Some((2, None)),
      is_selected,
      buttons: Vec::new(),
      on_click: Arc::new(|| {}),
    };
    let open = ChatRow {
      is_selected: true,
      ..chat_row(0, "Read HEIC photo dates")
    };
    Sidebar {
      rows: vec![
        project("here", true).into(),
        project("there", false).into(),
        open.into(),
      ],
      ..sidebar
    }
  });
  let screen = &mut stage.screen;
  let below = |screen: &mut Screen, id: &str| {
    let row = screen.bounds(id);
    let is_row = |quad: &Quad| (quad.x, quad.y, quad.width, quad.height) == (row.x, row.y, row.width, row.height);
    let quads = screen.painted().into_iter().filter(is_row);
    quads
      .filter_map(|quad| match quad.content {
        QuadContent::Rect { color, .. } => Some(color),
        _ => None,
      })
      .collect::<Vec<_>>()
  };
  let chosen = below(screen, "chat-0");
  assert_eq!(chosen.len(), 1);
  assert_eq!(below(screen, "here"), chosen);
  assert_ne!(below(screen, "there"), chosen);
  for (id, is_selected) in [("here", Some("true")), ("there", None)] {
    assert_eq!(screen.said(id, "a11y_selected").as_deref(), is_selected, "{id}");
  }
}

#[test]
fn sidebar_works_with_the_keys_alone() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    shows: Shows::Archived { mark_of_chats: None },
    rows: vec![chat(0, "Read HEIC photo dates")],
    ..sidebar
  });
  let mut passed = Vec::new();
  for _ in 0..7 {
    stage.screen.key("Tab");
    passed.extend(stage.screen.focus());
  }
  assert_eq!(
    passed,
    [
      "side-new-chat",
      "side-search",
      "side-filter",
      "side-add",
      "side-back",
      "chat-0",
      "side-settings"
    ]
  );
  stage.screen.key("Enter");
  assert_eq!(stage.pressed(), [Pressed::Settings]);
}

#[test]
fn sidebar_follows_the_theme() {
  let stage = Stage::of(|sidebar| Sidebar {
    rows: hundred(),
    ..sidebar
  });
  Paper(stage.screen).follows_the_theme();
}

const LONG: usize = 300;
const KEPT: usize = 150;
const LINE: f32 = 32.0;
const REFUSAL_BELOW_THE_NAME: f32 = 200.0;

struct Long(Near);

impl Component for Long {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Near::keeping_out_of_view(ctx, || vec![KEPT]))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let all: Vec<u64> = (0..LONG as u64).collect();
    self.0.list(&all, LONG, |place| {
      let place = place as usize;
      let row = chat(place, &format!("Chat {place}"));
      match place {
        KEPT => Column::new().height(LINE + REFUSAL_BELOW_THE_NAME).child(row).into(),
        _ => row,
      }
    })
  }
}

#[test]
fn sidebar_builds_of_a_long_list_the_rows_near_the_view_and_those_it_keeps() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: vec![chat(1000, "Above"), Element::component::<Long>(()), chat(1001, "Below")],
    ..sidebar
  });
  let screen = &mut stage.screen;
  let view = screen.bounds("chat-1000").y..screen.bounds("side-settings").y;
  let below = |place: usize| place as f32 * LINE + if place > KEPT { REFUSAL_BELOW_THE_NAME } else { 0.0 };
  let (mut seen, mut most_built) = (0, 0);
  for (times, down) in [(110, 100.0), (110, -100.0), (3, 5000.0), (3, -5000.0)] {
    for _ in 0..times {
      // It takes one frame, so that a row that comes later is missed here.
      screen.scroll(&format!("chat-{seen}"), down);
      let top = screen.bounds("chat-0").y;
      let is_in_view = |place: &usize| top + below(*place) < view.end && top + below(*place) + LINE > view.start;
      let in_view: Vec<_> = (0..LONG).filter(is_in_view).collect();
      for place in in_view.iter().chain(&[0, KEPT - 1, KEPT, KEPT + 1, LONG - 1]) {
        assert_eq!(
          screen.bounds(&format!("chat-{place}")).y - top,
          below(*place),
          "{place}"
        );
      }
      assert_eq!(screen.bounds("chat-1001").y - top, below(LONG));
      seen = in_view[in_view.len() / 2];
      most_built = most_built.max(screen.ids("chat-").len());
    }
  }
  assert_eq!(seen, 5, "it is at the top again");
  assert!(most_built <= 45, "{most_built}");
}

const AGENTS: [&str; 4] = ["Claude Code", "Codex", "DeepSeek", "OpenRouter"];

fn at_work(number: usize, name: &str, agent: Option<&str>) -> ChatRow {
  ChatRow {
    mark: Some(Mark::Works),
    agent: agent.map(Into::into),
    ..chat_row(number, name)
  }
}

/// `painted` gives a turned quad by its turned corner.
fn middle(quad: &Quad) -> (f32, f32) {
  let (right, down, turned) = (quad.width / 2.0, quad.height / 2.0, quad.transform);
  let x = quad.x + turned.a * right + turned.c * down;
  let y = quad.y + turned.b * right + turned.d * down;
  (x, y)
}

fn quads(screen: &mut Screen, id: &str) -> Vec<Quad> {
  let row = screen.bounds(id);
  let mut quads = screen.painted();
  quads.retain(|quad| {
    let (x, y) = middle(quad);
    quad.opacity > 0.0 && x >= row.x && (row.y..row.y + row.height).contains(&y)
  });
  quads
}

fn quarter(screen: &mut Screen, id: &str) -> Option<(Quad, Color)> {
  quads(screen, id).into_iter().find_map(|quad| match &quad.content {
    QuadContent::Svg { data } if quad.width == 20.0 => {
      let colour = data.stroke_override()?;
      Some((quad, colour))
    }
    _ => None,
  })
}

#[test]
fn sidebar_moves_nothing_sideways_when_one_end_of_a_chat_takes_the_place_of_another() {
  let state = Signal::new(0);
  let read = state.clone();
  let mut stage = Stage::of(move |sidebar| {
    let name = "Broken links on mobile ".repeat(4);
    let row = |number| match read.get() {
      0 => chat_row(number, &name),
      1 => at_work(number, &name, Some("Codex")),
      2 => at_work(number, &name, None),
      state => ChatRow {
        mark: Some(if state == 3 { Mark::Needs } else { Mark::New }),
        ..chat_row(number, &name)
      },
    };
    let next_message = Some(time("2026-03-12 18:30"));
    let planned = ChatRow { next_message, ..row(0) };
    Sidebar {
      rows: vec![planned.into(), row(1).into()],
      ..sidebar
    }
  });
  let screen = &mut stage.screen;
  let name = |screen: &mut Screen, id: &str| {
    let texts = quads(screen, id).into_iter();
    let mut names =
      texts.filter(|quad| matches!(&quad.content, QuadContent::Text { text, .. } if text.starts_with("Broken")));
    let name = names.next().expect("it has a name");
    (name.x, name.x + name.width)
  };
  let row = screen.bounds("chat-1");
  let stood = ["chat-0", "chat-1"].map(|id| name(screen, id));
  let clock = screen.bounds("chat-0-next");
  assert!(stood[0].1 <= clock.x && stood[1].1 <= row.x + row.width - 8.0 - 27.0 - 8.0);
  for shown in 0..5 {
    state.set(shown);
    screen.settle();
    assert_eq!(["chat-0", "chat-1"].map(|id| name(screen, id)), stood, "{shown}");
    assert_eq!(screen.bounds("chat-0-next"), clock, "{shown}");
    let ends = quads(screen, "chat-1");
    let (right, half_way_down) = (row.x + row.width - 8.0, row.y + row.height / 2.0);
    match shown {
      0 => {
        let age = ends
          .iter()
          .find(|quad| matches!(&quad.content, QuadContent::Text { text, .. } if text == "3d"));
        let age = age.expect("it says how old it is");
        assert_eq!((age.x + age.width, age.y + age.height / 2.0), (right, half_way_down));
      }
      2 => assert!(screen.text("chat-1").contains('\u{e10a}')),
      _ => {
        let size = if shown == 1 { 20.0 } else { 8.0 };
        let marks: Vec<_> = ends
          .iter()
          .filter(|quad| (quad.width, quad.height) == (size, size))
          .collect();
        assert_eq!(marks.len(), if shown == 1 { 2 } else { 1 }, "{shown}");
        for (x, y) in marks.into_iter().map(middle) {
          let away = (x - right + 10.0).abs().max((y - half_way_down).abs());
          assert!(away < 0.01, "{shown} is at {x}, {y}");
        }
        assert!(!screen.text("chat-1").contains("3d"), "it takes the place of the age");
      }
    }
  }
}

#[test]
fn sidebar_turns_a_ring_in_the_colour_of_the_agent_which_stands_still_without_motion() {
  let mut stage = Stage::of(|sidebar| {
    let rows = AGENTS.iter().enumerate();
    Sidebar {
      rows: rows
        .map(|(number, agent)| at_work(number, "Last CSV row missing", Some(agent)).into())
        .collect(),
      ..sidebar
    }
  });
  let screen = &mut stage.screen;
  for theme in THEMES {
    screen.theme.set(theme);
    screen.settle();
    for (number, agent) in AGENTS.iter().enumerate() {
      let id = format!("chat-{number}");
      let (_, colour) = quarter(screen, &id).expect("it has a ring");
      assert_eq!(colour, Colours::of(agent, theme).agent, "{agent}, {theme:?}");
      let edge = Shade::Edge.value(theme);
      assert!(
        quads(screen, &id).iter().any(|quad| quad.width == 20.0
          && quad
            .border
            .is_some_and(|border| border.top.is_some_and(|line| line.color == edge))),
        "{agent}, {theme:?}"
      );
    }
  }
  screen.theme.set(Theme::Dark);
  screen.settle();
  screen.hold_still();
  let mut frames = 0;
  let renders = screen.renders(|screen| frames = screen.draws_in(REST));
  assert!(frames >= 20 && renders.is_empty(), "{frames}, {renders:?}");
  screen.reduce_motion();
  screen.rest();
  assert_eq!(screen.draws_in(REST), 0);
  assert!(quarter(screen, "chat-0").is_some());
}

#[test]
fn sidebar_says_which_agent_works() {
  let mut stage = Stage::of(|sidebar| Sidebar {
    rows: vec![at_work(0, "One", Some("Codex")).into(), at_work(1, "Two", None).into()],
    ..sidebar
  });
  for (id, says) in [
    ("chat-0", "One"),
    ("chat-0-mark", "Codex works"),
    ("chat-1-mark", "Works"),
  ] {
    assert_eq!(stage.screen.label(id), says);
  }
}
