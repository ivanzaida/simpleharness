use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::dimension::Dimension;
use lurq::node::{Element, WindowControl};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::Rename;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::dot::Dot;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::screen::{Backstage, Screen};
use simpleharness_ui::theme::height::TITLE_BAR;
use simpleharness_ui::title_bar::{Button, Press, State, Title, TitleBar, WindowButton, WindowButtons};
use simpleharness_ui::window::{Around, chrome, title_bar};

const SIZE: (u32, u32) = (1000, 600);
const SMALL: (u32, u32) = (720, 480);
const REST: Duration = Duration::from_secs(1);
const NAME: &str = "Last CSV row missing";
const RIGHT_TO_LEFT: &str = "جداول العبارات الشتوية لميناء الشمال";
const ALL: [(Button, &str); 5] = [
  (Button::Sidebar, "title-bar-sidebar"),
  (Button::Back, "title-bar-back"),
  (Button::Forward, "title-bar-forward"),
  (Button::Details, "title-bar-details"),
  (Button::Panes, "title-bar-panes"),
];

type Draws = Arc<dyn Fn(TitleBar<Own>, &Handle) -> TitleBar<Own> + Send + Sync>;

#[derive(Clone)]
struct Held {
  around: Around<Own>,
  pressed: Arc<Mutex<Vec<Press>>>,
  of_window: Option<WindowButtons>,
  draws: Draws,
}

impl PartialEq for Held {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.draws, &other.draws)
  }
}

struct Window(Held);

impl Component for Window {
  type Props = Held;

  fn create(ctx: &mut Ctx) -> Self {
    let held = ctx.props::<Held>().clone();
    held.around.provide(ctx);
    Self(held)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let bar = title_bar::<Own>(Element::component::<Holds>(self.0.clone()));
    let bar = match self.0.of_window.clone() {
      Some(buttons) if buttons.are_lights => bar.leading(buttons),
      Some(buttons) => bar.trailing(buttons),
      None => bar,
    };
    let around = self.0.around.clone();
    around.window(ctx, chrome(bar), |_| Column::new().into())
  }
}

struct Holds {
  handle: Handle,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Holds {
  type Props = Held;

  fn create(ctx: &mut Ctx) -> Self {
    let pressed = ctx.props::<Held>().pressed.clone();
    Self {
      handle: Handle::new(ctx),
      on_press: Arc::new(move |press| pressed.lock().unwrap().push(press)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let draws = ctx.props::<Held>().draws.clone();
    let bar = draws(TitleBar::new("title-bar", self.on_press.clone()), &self.handle);
    let menu = menu(&self.handle)
      .id("menu")
      .width(200.0)
      .item(item("Rename").id("rename"));
    Column::new().width(Dimension::Pct(100.0)).child(bar).child(menu)
  }
}

struct Stage {
  screen: Screen,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Stage {
  fn of(size: (u32, u32), draws: impl Fn(TitleBar<Own>, &Handle) -> TitleBar<Own> + Send + Sync + 'static) -> Self {
    Self::with(size, None, draws)
  }

  fn with(
    size: (u32, u32),
    of_window: Option<WindowButtons>,
    draws: impl Fn(TitleBar<Own>, &Handle) -> TitleBar<Own> + Send + Sync + 'static,
  ) -> Self {
    let backstage = Arc::new(Backstage::new());
    let dialogs = Dialogs::default();
    let around = Around {
      clock: backstage.clock.clone(),
      keys: Keys::new(dialogs.clone(), Signal::new(true)),
      dialogs,
      theme: Memo::new(Theme::default),
    };
    let pressed = Arc::<Mutex<Vec<Press>>>::default();
    let mut screen = Screen::new(&backstage, size);
    screen.show::<Window>(Held {
      around,
      pressed: pressed.clone(),
      of_window,
      draws: Arc::new(draws),
    });
    screen.settle();
    Self { screen, pressed }
  }

  fn pressed(&self) -> Vec<Button> {
    self.presses().into_iter().map(|press| press.button).collect()
  }

  fn presses(&self) -> Vec<Press> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn with_all(bar: TitleBar<Own>, state: State) -> TitleBar<Own> {
  ALL.iter().fold(bar, |bar, (button, _)| bar.button(*button, state))
}

fn right(screen: &mut Screen, id: &str) -> f32 {
  let bounds = screen.bounds(id);
  bounds.x + bounds.width
}

#[test]
fn title_bar_says_which_button_was_pressed() {
  let mut stage = Stage::of(SIZE, |bar, handle| {
    with_all(bar, State::AtRest).title(Title::of(NAME).in_project("ferry-times").menu(handle))
  });
  for (button, id) in ALL {
    let middle = stage.screen.bounds(id).center();
    assert!(!stage.screen.click_drags(middle), "{id} drags the window");
    assert_eq!(stage.pressed(), [button]);
  }
}

#[test]
fn title_bar_says_whether_a_key_has_pressed_a_button() {
  let mut stage = Stage::of(SIZE, |bar, _| with_all(bar, State::AtRest));
  for (_, id) in ALL {
    stage.screen.key("Tab");
    assert_eq!(stage.screen.focus().as_deref(), Some(id));
    stage.screen.key("Enter");
    stage.screen.key("Space");
    let by_key = stage.presses();
    assert!(by_key.len() == 2 && by_key.iter().all(|press| press.is_by_key), "{id}");
    assert!(
      by_key.iter().all(|press| press.at.focus_signal().get_untracked()),
      "{id}"
    );
  }
  for (_, id) in ALL {
    stage.screen.click(id);
    assert!(stage.presses().iter().all(|press| !press.is_by_key), "{id}");
  }
}

#[test]
fn title_bar_has_a_dot_at_the_button_of_the_side_pane() {
  let dot = Signal::new(None);
  let read = dot.clone();
  let mut stage = Stage::of(SIZE, move |bar, _| with_all(bar, State::AtRest).dot(read.get()));
  let screen = &mut stage.screen;
  while screen.focus().as_deref() != Some("title-bar-panes") {
    screen.key("Tab");
  }
  let button = screen.bounds("title-bar-panes");
  for (now, says) in [
    (Some(Dot::Needs), Some("Needs you")),
    (Some(Dot::New), Some("New")),
    (None, Some("Side pane")),
  ] {
    dot.set(now);
    screen.settle();
    let painted = screen.painted().into_iter();
    let dots = painted.filter(|quad| (quad.width, quad.height) == (7.0, 7.0));
    let dots: Vec<_> = dots.map(|quad| (quad.x, quad.y)).collect();
    let expected: Vec<_> = now.iter().map(|_| (button.x + 18.0, button.y + 3.0)).collect();
    assert_eq!(dots, expected, "{now:?}");
    assert_eq!(screen.said("title-bar-panes", "a11y_description").as_deref(), says);
    assert_eq!(screen.focus().as_deref(), Some("title-bar-panes"), "{now:?}");
  }
}

#[test]
fn title_bar_leaves_the_focus_to_a_button_while_others_come_and_go() {
  let has_all = Signal::new(true);
  let read = has_all.clone();
  let mut stage = Stage::of(SIZE, move |bar, handle| match read.get() {
    true => with_all(bar, State::AtRest).title(Title::of(NAME).menu(handle)),
    false => bar,
  });
  stage.screen.key("Tab");
  for is_there in [false, true] {
    has_all.set(is_there);
    stage.screen.settle();
    assert_eq!(stage.screen.is_there("title-bar-details"), is_there);
    assert_eq!(stage.screen.focus().as_deref(), Some("title-bar-sidebar"), "{is_there}");
  }
}

#[test]
fn title_bar_dims_marks_and_leaves_out() {
  let state = Signal::new(State::Dimmed);
  let read = state.clone();
  let mut stage = Stage::of(SIZE, move |bar, _| with_all(bar, read.get()));
  for (_, id) in ALL {
    stage.screen.click(id);
    assert_eq!(stage.pressed(), [], "{id} is dimmed");
  }
  let places = ALL.map(|(_, id)| stage.screen.bounds(id));
  state.set(State::Marked);
  stage.screen.settle();
  for ((button, id), place) in ALL.into_iter().zip(places) {
    assert_eq!(stage.screen.bounds(id), place, "{id} has moved");
    stage.screen.click(id);
    assert_eq!(stage.pressed(), [button]);
  }
  state.set(State::NotThere);
  stage.screen.settle();
  assert_eq!(stage.screen.ids("title-bar-"), [""; 0]);
}

#[test]
fn title_bar_dims_what_leads_nowhere_unless_it_is_told() {
  let mut stage = Stage::of(SIZE, |bar, _| bar);
  let (there, not_there) = ALL.split_at(3);
  for (_, id) in there {
    stage.screen.click(id);
  }
  for (_, id) in not_there {
    assert!(!stage.screen.is_there(id), "{id}");
  }
  assert_eq!(stage.pressed(), [Button::Sidebar]);
}

#[test]
fn title_bar_opens_its_menu_from_all_of_the_title() {
  let mut stage = Stage::of(SIZE, |bar, handle| {
    bar.title(Title::of(NAME).in_project("ferry-times").archived(true).menu(handle))
  });
  let screen = &mut stage.screen;
  assert_eq!(screen.label("title-bar-name"), format!("ferry-times · {NAME}"));
  assert!(screen.shows("ferry-times") && screen.shows(NAME) && screen.shows("archived"));
  let title = screen.bounds("title-bar-name");
  assert_eq!((title.x, title.height), (272.0, 28.0));
  let middle = title.y + title.height / 2.0;
  let (symbol, project, name) = (title.x + 12.0, title.x + 50.0, title.x + 160.0);
  let arrow = title.x + title.width - 10.0;
  for x in [symbol, project, name, arrow] {
    assert!(!screen.click_drags((x, middle)), "at {x}");
    screen.settle();
    let menu = screen.bounds("menu");
    assert_eq!(menu.y, title.y + title.height + 4.0);
    assert!(
      menu.x > title.x + 80.0 && menu.x < title.x + 160.0,
      "{menu:?} begins below the name"
    );
    screen.click_at(x, middle, MouseButton::Left, 1);
    screen.settle();
    assert!(!screen.is_there("rename"), "a second press closes it");
  }
  assert!(screen.click_drags((title.x + title.width + 8.0, middle)));
}

#[test]
fn title_bar_drags_the_window_where_the_title_opens_nothing() {
  let dims = Signal::new(false);
  let read = dims.clone();
  let mut stage = Stage::of(SIZE, move |bar, handle| {
    let title = Title::of(NAME).in_project("ferry-times");
    bar.title(match read.get() {
      true => title.menu(handle).menu_disabled(true),
      false => title,
    })
  });
  for is_disabled in [false, true] {
    dims.set(is_disabled);
    stage.screen.settle();
    assert!(stage.screen.shows(NAME));
    assert!(!stage.screen.is_there("title-bar-name"));
    assert!(stage.screen.click_drags((320.0, TITLE_BAR / 2.0)), "{is_disabled}");
    assert!(!stage.screen.is_there("rename"));
  }
}

#[test]
fn title_bar_cuts_long_names_and_nothing_else() {
  let long = "Winter timetable of the northern line ".repeat(6);
  for (project, name) in [
    ("ferry-times", &*long),
    (&*long, "Dates"),
    (&*long, &*long),
    (RIGHT_TO_LEFT, &*RIGHT_TO_LEFT.repeat(6)),
  ] {
    let (own_project, own_name) = (project.to_owned(), name.to_owned());
    let mut stage = Stage::of(SMALL, move |bar, handle| {
      with_all(bar, State::AtRest).title(
        Title::of(&own_name)
          .in_project(&own_project)
          .archived(true)
          .menu(handle),
      )
    });
    let screen = &mut stage.screen;
    for (_, id) in ALL {
      let button = screen.bounds(id);
      assert_eq!((button.width, button.height), (28.0, 28.0), "{id}");
    }
    assert_eq!(right(screen, "title-bar-panes"), SMALL.0 as f32 - 8.0);
    assert!(right(screen, "title-bar-name") <= screen.bounds("title-bar-details").x - 4.0);
    assert_eq!(screen.sticks_out_of("title-bar"), [""; 0]);
    let before = screen.texts();
    screen.hover("title-bar-name");
    screen.wait(REST);
    let says = screen.texts();
    let whole = format!("{project} · {name}");
    assert!(
      says.matches(&*whole).count() > before.matches(&*whole).count(),
      "the whole is said under the pointer: {says}"
    );
  }
}

#[test]
fn title_bar_keeps_more_of_the_name_than_of_the_project() {
  for (project, name, left) in [
    (
      "timetables-of-the-harbour-office".repeat(3),
      "Dates".to_owned(),
      120.0..500.0,
    ),
    (
      "timetables-of-the-harbour-office".repeat(3),
      NAME.repeat(9),
      120.0..121.0,
    ),
    ("ferry".to_owned(), NAME.repeat(9), 20.0..50.0),
  ] {
    let mut stage = Stage::of(SIZE, move |bar, handle| {
      with_all(bar, State::AtRest).title(Title::of(&name).in_project(&project).menu(handle))
    });
    let screen = &mut stage.screen;
    screen.click("title-bar-name");
    screen.settle();
    let begins = screen.bounds("title-bar-name").x + 8.0 + 14.0 + 8.0;
    let project = screen.bounds("menu").x + 12.0 - 8.0 - begins;
    assert!(left.contains(&project), "{project} of {left:?} are left of it");
  }
}

#[test]
fn title_bar_says_nothing_twice_where_there_is_room() {
  let mut stage = Stage::of(SIZE, |bar, handle| {
    bar.title(Title::of(NAME).in_project("ferry-times").menu(handle))
  });
  stage.screen.hover("title-bar-name");
  stage.screen.wait(REST);
  assert_eq!(stage.screen.texts().matches(NAME).count(), 1);
  stage.screen.hover("title-bar-sidebar");
  stage.screen.wait(REST);
  assert!(stage.screen.shows("Hide sidebar"));
}

#[test]
fn title_bar_begins_the_title_where_the_page_does() {
  let is_open = Signal::new(true);
  let read = is_open.clone();
  let mut stage = Stage::of(SIZE, move |bar, handle| {
    bar.beside_sidebar(read.get()).title(Title::of(NAME).menu(handle))
  });
  assert_eq!(stage.screen.bounds("title-bar-name").x, 272.0);
  assert_eq!(stage.screen.label("title-bar-sidebar"), "Hide sidebar");
  is_open.set(false);
  stage.screen.settle();
  assert_eq!(stage.screen.bounds("title-bar-name").x, 120.0);
  assert_eq!(stage.screen.label("title-bar-sidebar"), "Show sidebar");
}

#[test]
fn title_bar_makes_no_room_for_a_sidebar_that_lies_over_the_page() {
  let mut stage = Stage::of(SIZE, |bar, handle| {
    bar
      .beside_sidebar(false)
      .sidebar_over(true)
      .title(Title::of(NAME).menu(handle))
  });
  assert_eq!(stage.screen.bounds("title-bar-name").x, 120.0);
  assert_eq!(stage.screen.label("title-bar-sidebar"), "Hide sidebar");
}

#[test]
fn title_bar_has_the_buttons_of_the_window_beside_it() {
  let (minimize, close) = (
    (WindowButton::Minimize, WindowControl::Minimize, "minimize", "Minimize"),
    (WindowButton::Close, WindowControl::Close, "close", "Close"),
  );
  let maximize = (WindowButton::Maximize, WindowControl::Maximize, "maximize", "Maximize");
  let restore = (WindowButton::Restore, WindowControl::Maximize, "maximize", "Restore");
  for (is_maximized, middle) in [(false, maximize), (true, restore)] {
    let pressed = Arc::<Mutex<Vec<WindowButton>>>::default();
    let hears = pressed.clone();
    let buttons = WindowButtons {
      id: "window".into(),
      is_maximized,
      are_lights: false,
      on_press: Arc::new(move |button| hears.lock().unwrap().push(button)),
    };
    let mut stage = Stage::with(SIZE, Some(buttons), |bar, handle| {
      with_all(bar, State::AtRest).title(Title::of(NAME).menu(handle))
    });
    let screen = &mut stage.screen;
    for (button, control, name, says) in [minimize, middle, close] {
      let id = format!("window-{name}");
      let bounds = screen.bounds(&id);
      assert_eq!((bounds.y, bounds.height), (0.0, TITLE_BAR), "{id}");
      assert_eq!(screen.label(&id), says);
      let (x, y) = bounds.center();
      assert_eq!(screen.window_button(x, y), Some(control), "{id}");
      assert!(!screen.click_drags((x, y)), "{id} drags the window");
      assert_eq!(std::mem::take(&mut *pressed.lock().unwrap()), [button]);
    }
    assert_eq!(
      right(screen, "window-close"),
      SIZE.0 as f32,
      "a large window has no edge to resize it by"
    );
    assert_eq!(right(screen, "title-bar-panes"), SIZE.0 as f32 - 154.0);
    assert_eq!(screen.window_button(SIZE.0 as f32 - 154.0, 22.0), None);
  }
}

#[test]
fn title_bar_leaves_room_for_the_lights_of_a_mac() {
  for (has_sidebar, name) in [(true, 272.0), (false, 198.0)] {
    let pressed = Arc::<Mutex<Vec<WindowButton>>>::default();
    let hears = pressed.clone();
    let lights = WindowButtons {
      id: "window".into(),
      is_maximized: false,
      are_lights: true,
      on_press: Arc::new(move |button| hears.lock().unwrap().push(button)),
    };
    let mut stage = Stage::with(SIZE, Some(lights), move |bar, handle| {
      with_all(bar, State::AtRest)
        .beside_sidebar(has_sidebar)
        .beside_lights(true)
        .title(Title::of(NAME).menu(handle))
    });
    let screen = &mut stage.screen;
    for (button, control, id, x) in [
      (WindowButton::Close, WindowControl::Close, "window-close", 22.0),
      (WindowButton::Minimize, WindowControl::Minimize, "window-minimize", 45.0),
      (WindowButton::Maximize, WindowControl::Maximize, "window-maximize", 68.0),
    ] {
      let middle = screen.bounds(id).center();
      assert_eq!(middle, (x, TITLE_BAR / 2.0), "{id}");
      assert_eq!(screen.window_button(middle.0, middle.1), Some(control), "{id}");
      assert!(!screen.click_drags(middle), "{id} drags the window");
      assert_eq!(std::mem::take(&mut *pressed.lock().unwrap()), [button]);
    }
    assert_eq!(screen.bounds("title-bar-sidebar").x, 86.0);
    assert_eq!(screen.bounds("title-bar-name").x, name);
    assert_eq!(right(screen, "title-bar-panes"), SIZE.0 as f32 - 8.0);
  }
}

fn renaming(is_renaming: &Signal<bool>, name: &str) -> impl Fn(TitleBar<Own>, &Handle) -> TitleBar<Own> + use<> {
  let (is_renaming, name) = (is_renaming.clone(), name.to_owned());
  let (saves, cancels) = (is_renaming.clone(), is_renaming.clone());
  let save: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |_| saves.set(false));
  let cancel: Arc<dyn Fn() + Send + Sync> = Arc::new(move || cancels.set(false));
  move |bar, handle| {
    let field = is_renaming.get().then(|| {
      Element::from(Rename {
        id: "field".into(),
        label: "Name of the chat".into(),
        name: name.as_str().into(),
        width: 320.0,
        refused: None,
        beside: false,
        save: save.clone(),
        cancel: cancel.clone(),
      })
    });
    let title = Title::of(&name).in_project("ferry-times").menu(handle);
    with_all(bar, State::AtRest).title(title).renaming(field)
  }
}

#[test]
fn title_bar_has_a_field_in_place_of_the_name() {
  let is_renaming = Signal::new(false);
  let mut stage = Stage::of(SIZE, renaming(&is_renaming, NAME));
  let screen = &mut stage.screen;
  screen.click("title-bar-name");
  screen.settle();
  let words = screen.bounds("menu").x + 12.0;
  screen.key("Esc");
  is_renaming.set(true);
  screen.settle();
  assert!(!screen.is_there("title-bar-name"));
  assert!(screen.shows("ferry-times"));
  let field = screen.bounds("field");
  assert_eq!((field.width, field.height), (320.0, 24.0));
  assert_eq!(field.x + 4.0, words, "the letters stay where they were");
  assert_eq!(screen.focus().as_deref(), Some("field"));
  assert!(!screen.click_drags(field.center()));
  assert_eq!(screen.focus().as_deref(), Some("field"));

  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("title-bar-name") && !screen.is_there("field"));
}

#[test]
fn title_bar_makes_the_field_narrower_and_no_button() {
  let mut stage = Stage::of(SMALL, renaming(&Signal::new(true), &NAME.repeat(10)));
  let screen = &mut stage.screen;
  let field = screen.bounds("field");
  assert!(field.width > 100.0 && field.width < 320.0, "{field:?}");
  assert!(field.x + field.width <= screen.bounds("title-bar-details").x);
  assert_eq!(right(screen, "title-bar-panes"), SMALL.0 as f32 - 8.0);
  for (_, id) in ALL {
    assert_eq!(screen.bounds(id).width, 28.0, "{id}");
  }
}

#[test]
fn title_bar_says_nothing_over_the_field() {
  let mut stage = Stage::of(SMALL, renaming(&Signal::new(true), &NAME.repeat(10)));
  let screen = &mut stage.screen;
  let whole = format!("ferry-times · {}", NAME.repeat(10));
  screen.hover("field");
  screen.wait(REST);
  assert!(!screen.shows(&whole));
  let field = screen.bounds("field");
  screen.hover_at(field.x - 20.0, field.center().1);
  screen.wait(REST);
  assert!(screen.shows(&whole), "the name of the project is cut");
}

#[test]
fn title_bar_works_with_the_keys_alone() {
  let mut stage = Stage::of(SIZE, |bar, handle| {
    with_all(bar, State::AtRest)
      .button(Button::Forward, State::Dimmed)
      .title(Title::of(NAME).in_project("ferry-times").menu(handle))
  });
  let mut passed = Vec::new();
  for _ in 0..5 {
    stage.screen.key("Tab");
    passed.extend(stage.screen.focus());
    if stage.screen.focus().as_deref() == Some("title-bar-name") {
      stage.screen.key("Enter");
      stage.screen.settle();
      assert!(stage.screen.is_there("rename"));
      stage.screen.key("Esc");
      stage.screen.settle();
      assert_eq!(stage.screen.focus().as_deref(), Some("title-bar-name"));
    } else {
      stage.screen.key("Enter");
    }
  }
  assert_eq!(
    passed,
    [
      "title-bar-sidebar",
      "title-bar-back",
      "title-bar-name",
      "title-bar-details",
      "title-bar-panes"
    ]
  );
  assert_eq!(
    stage.pressed(),
    [Button::Sidebar, Button::Back, Button::Details, Button::Panes]
  );
}

#[test]
fn title_bar_renders_only_for_what_it_shows() {
  let (is_marked, unseen) = (Signal::new(false), Signal::new(0));
  let (marks, reads) = (is_marked.clone(), unseen.clone());
  let mut stage = Stage::of(SIZE, move |bar, handle| {
    let _ = reads.get();
    let details = if marks.get() { State::Marked } else { State::AtRest };
    bar
      .button(Button::Details, details)
      .title(Title::of(NAME).in_project("ferry-times").menu(handle))
  });
  let rendered = stage.screen.renders(|_| unseen.set(1));
  assert_eq!(
    rendered.keys().collect::<Vec<_>>(),
    [&"Floats", &"Holds"],
    "{rendered:?}"
  );
  let rendered = stage.screen.renders(|_| is_marked.set(true));
  assert!(
    rendered.contains_key("Bar") && !rendered.contains_key("Named"),
    "{rendered:?}"
  );
}
