use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row};
use lurq::core::{Memo, Signal};
use lurq::layout::quad::QuadContent;
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::screen::{Backstage, Screen};
use simpleharness_ui::search::{Found, Search, WIDTH, over};
use simpleharness_ui::signals::set;
use simpleharness_ui::window::{Around, chrome, title_bar};

use crate::controls::Paper;

const SIZE: (u32, u32) = (1000, 700);
const SMALL: (u32, u32) = (720, 480);
const TOP: f32 = 112.0;
const STEP: f32 = 34.0;
const REST: Duration = Duration::from_secs(1);
const RIGHT_TO_LEFT: &str = "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء في السنة الماضية";

#[derive(Clone)]
struct Held {
  around: Around<Own>,
  search: Search,
  open: Signal<bool>,
  on_close: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Held {
  fn eq(&self, other: &Self) -> bool {
    self.search == other.search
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
    let Held {
      around,
      search,
      open,
      on_close,
    } = self.0.clone();
    let opens = open.clone();
    around.window(ctx, chrome(title_bar::<Own>(Row::new())), move |_| {
      Column::new()
        .child(quiet("Search").id("opens").on_click(move |_| set(&opens, true)))
        .child(over(search, &open, on_close))
        .into()
    })
  }
}

struct Stage {
  screen: Screen,
  chats: Signal<Vec<Found>>,
  text: Signal<String>,
  open: Signal<bool>,
  heard: Arc<Mutex<Vec<String>>>,
}

impl Stage {
  fn opened(size: (u32, u32), chats: impl IntoIterator<Item = Found>) -> Self {
    Self::with(size, chats, false)
  }

  fn with(size: (u32, u32), chats: impl IntoIterator<Item = Found>, are_chats_disabled: bool) -> Self {
    let backstage = Arc::new(Backstage::new());
    let dialogs = Dialogs::default();
    let around = Around {
      clock: backstage.clock.clone(),
      keys: Keys::new(dialogs.clone(), Signal::new(true)),
      dialogs,
      theme: Memo::new(Theme::default),
    };
    let chats = Signal::new(chats.into_iter().collect::<Vec<_>>());
    let (text, open) = (Signal::new(String::new()), Signal::new(false));
    let heard = Arc::<Mutex<Vec<String>>>::default();
    let (opens, closes) = (heard.clone(), heard.clone());
    let mut screen = Screen::new(&backstage, size);
    screen.show::<Window>(Held {
      around,
      search: Search {
        id: "search".into(),
        text: text.clone(),
        found: finds(&text, &chats),
        are_chats_disabled,
        on_open: Arc::new(move |id| opens.lock().unwrap().push(id.to_owned())),
      },
      open: open.clone(),
      on_close: Arc::new(move || closes.lock().unwrap().push("closed".to_owned())),
    });
    screen.click("opens");
    screen.settle();
    Self {
      screen,
      chats,
      text,
      open,
      heard,
    }
  }

  fn heard(&self) -> Vec<String> {
    std::mem::take(&mut self.heard.lock().unwrap())
  }

  #[track_caller]
  fn chosen(&mut self) -> String {
    let mut all = self.lines();
    all.retain(|id| self.screen.said(id, "a11y_selected").as_deref() == Some("true"));
    assert_eq!(all.len(), 1, "{all:?} are chosen");
    let chosen = all.remove(0);
    assert!(self.is_whole(&chosen), "{chosen} is not in view");
    let says = self.screen.label(&chosen);
    let active = self.screen.said("search-field", "a11y_activedescendant");
    assert_eq!(active.as_deref(), Some(&*says));
    chosen.trim_start_matches("search-").to_owned()
  }

  fn lines(&self) -> Vec<String> {
    let mut all = self.screen.ids("search-");
    all.retain(|id| id != "search-field" && id != "search-found");
    all
  }

  fn is_whole(&mut self, id: &str) -> bool {
    let (line, list) = (self.screen.bounds(id), self.screen.bounds("search-found"));
    line.y >= list.y && line.y + line.height <= list.y + list.height
  }
}

fn finds(text: &Signal<String>, chats: &Signal<Vec<Found>>) -> Memo<Arc<Vec<Found>>> {
  let (text, chats) = (text.clone(), chats.clone());
  Memo::new(move || {
    let text = text.get();
    let found = |chat: &&Found| chat.name.contains(&text) || chat.project.contains(&text);
    chats.with(|chats| Arc::new(chats.iter().filter(found).cloned().collect()))
  })
}

fn chat(id: &str, name: &str, project: &str) -> Found {
  Found {
    id: id.into(),
    name: name.to_owned(),
    project: project.to_owned(),
    mark: None,
    is_archived: false,
    age: "3w".to_owned(),
  }
}

fn painted(screen: &mut Screen, id: &str) -> Vec<(f32, String)> {
  let line = screen.bounds(id);
  let mut texts: Vec<_> = screen
    .painted()
    .into_iter()
    .filter(|quad| quad.y >= line.y && quad.y < line.y + line.height)
    .filter_map(|quad| match quad.content {
      QuadContent::Text { text, .. } => Some((quad.x, text.to_string())),
      _ => None,
    })
    .collect();
  texts.sort_by(|one, other| one.0.total_cmp(&other.0));
  texts
}

fn some() -> [Found; 4] {
  let works = Found {
    mark: Some(Mark::Works),
    age: "now".to_owned(),
    ..chat("csv", "Last CSV row missing", "ferry-times")
  };
  let old = Found {
    is_archived: true,
    ..chat("font", "Try another font", "notes-site")
  };
  [
    works,
    chat("winter", "Winter timetable parser", "ferry-times"),
    chat("heic", "Read HEIC photo dates", "photo-sorter"),
    old,
  ]
}

fn numbered(many: usize) -> impl Iterator<Item = Found> {
  (0..many).map(|number| chat(&number.to_string(), &format!("Chat {number}."), "ferry-times"))
}

#[test]
fn search_finds_what_is_typed_and_opens_it() {
  let mut stage = Stage::opened(SIZE, some());
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
  assert_eq!(
    stage.lines(),
    ["search-csv", "search-winter", "search-heic", "search-font"]
  );
  let works = stage.screen.text("search-csv");
  assert!(works.ends_with("Last CSV row missing · ferry-times now"), "{works}");
  assert_eq!(
    stage.screen.text("search-font"),
    "Try another font · notes-site archived, 3w"
  );
  assert_eq!(stage.chosen(), "csv");
  stage.screen.write("photo");
  assert_eq!(stage.text.get_untracked(), "photo");
  assert_eq!(stage.lines(), ["search-heic"]);
  assert_eq!(stage.chosen(), "heic");
  stage.screen.key("Enter");
  assert_eq!(stage.heard(), ["heic"]);
}

#[test]
fn search_goes_through_what_it_has_found() {
  let mut stage = Stage::opened(SIZE, some());
  for expected in ["winter", "heic", "font", "csv", "winter"] {
    stage.screen.key("Down");
    assert_eq!(stage.chosen(), expected);
  }
  for expected in ["csv", "font", "heic"] {
    stage.screen.key("Up");
    assert_eq!(stage.chosen(), expected);
  }
  stage.screen.key("Shift+Down");
  assert_eq!(stage.chosen(), "heic");
  stage.screen.key("Enter");
  stage.screen.write("e");
  assert_eq!(stage.chosen(), "csv", "whoever types begins again with the first");
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
  assert_eq!(stage.heard(), ["heic"]);
}

#[test]
fn search_opens_what_is_pressed() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.hover("search-heic");
  assert_eq!(stage.chosen(), "heic");
  stage.screen.click("search-winter");
  assert_eq!(stage.heard(), ["winter"]);
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
}

#[test]
fn search_opens_what_was_typed_before_it_was_drawn() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.key("Down");
  stage.text.set("notes".to_owned());
  stage.screen.key("Enter");
  assert_eq!(stage.heard(), ["font"]);
}

#[test]
fn search_does_not_open_for_the_key_that_is_still_held() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.hold("Enter", 4);
  assert_eq!(stage.heard(), ["csv"]);
}

#[test]
fn search_opens_nothing_while_the_chats_are_disabled() {
  let mut stage = Stage::with(SIZE, some(), true);
  stage.screen.click("search-winter");
  stage.screen.key("Down");
  assert_eq!(stage.chosen(), "winter");
  stage.screen.key("Enter");
  stage.screen.write("photo");
  assert_eq!(stage.chosen(), "heic");
  stage.screen.key("Enter");
  assert_eq!(stage.heard(), [""; 0]);
  assert!(stage.open.get_untracked(), "a press on one closes nothing");
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
}

#[test]
fn search_builds_only_what_is_in_view() {
  let mut stage = Stage::opened(SIZE, numbered(5000));
  assert!(stage.lines().len() < 30, "{} are there", stage.lines().len());
  stage.screen.write("4");
  assert_eq!(stage.chosen(), "4");
  assert!(stage.lines().len() < 30);
}

#[test]
fn search_keeps_the_chosen_one_in_view() {
  let mut stage = Stage::opened(SIZE, numbered(5000));
  for expected in 1..40 {
    stage.screen.key("Down");
    assert_eq!(stage.chosen(), expected.to_string());
  }
  let last = format!("search-{}", 39);
  let (line, list) = (stage.screen.bounds(&last), stage.screen.bounds("search-found"));
  assert!(
    list.y + list.height - line.y <= STEP,
    "it is the lowest: {line:?} in {list:?}"
  );
  for expected in (20..39).rev() {
    stage.screen.key("Up");
    assert_eq!(stage.chosen(), expected.to_string());
  }
  stage.screen.write("9");
  assert_eq!(stage.chosen(), "9");
  stage.screen.key("Up");
  assert_eq!(stage.chosen(), "4999");
  stage.screen.key("Down");
  assert_eq!(stage.chosen(), "9");
  assert!(stage.lines().len() < 30);
}

#[test]
fn search_chooses_one_in_view_when_it_is_scrolled() {
  let mut stage = Stage::opened(SIZE, numbered(5000));
  stage.screen.scroll("search-3", 1000.0);
  stage.screen.settle();
  let chosen: usize = stage.chosen().parse().unwrap();
  assert!((29..41).contains(&chosen), "{chosen}");
  stage.screen.key("Down");
  assert_eq!(stage.chosen(), (chosen + 1).to_string());
  stage.screen.scroll(&format!("search-{chosen}"), -100_000.0);
  stage.screen.settle();
  let chosen: usize = stage.chosen().parse().unwrap();
  assert!(chosen < 10, "{chosen}");
}

#[test]
fn search_scrolls_with_the_wheel_held_down_and_opens_nothing() {
  let mut stage = Stage::opened(SIZE, numbered(5000));
  stage.screen.drag_wheel("search-3", (0.0, 100.0));
  let chosen = stage.chosen();
  assert!(chosen.parse::<usize>().unwrap() > 10, "{chosen}");
  assert!(stage.screen.in_view(&format!("search-{chosen}")));
  assert!(stage.lines().len() < 30);

  stage.screen.press_wheel(&format!("search-{chosen}"));
  stage.screen.pull(0.0, -60.0);
  stage.screen.key("Esc");
  assert!(!stage.screen.is_pulled());
  stage.screen.release_wheel();
  stage.screen.click_at(40.0, 600.0, MouseButton::Middle, 1);
  stage.screen.settle();
  assert!(stage.open.get_untracked(), "only the scrolling has ended");
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
  assert_eq!(stage.heard(), [""; 0]);
}

#[test]
fn search_leaves_the_pointer_out_of_it_while_the_keys_go() {
  let mut stage = Stage::opened(SIZE, numbered(100));
  stage.screen.hover("search-9");
  assert_eq!(stage.chosen(), "9");
  for expected in 10..30 {
    stage.screen.key("Down");
    stage.screen.settle();
    assert_eq!(
      stage.chosen(),
      expected.to_string(),
      "another one lies under the pointer now"
    );
  }
  let (x, y) = stage.screen.bounds("search-25").center();
  stage.screen.click_at(x + 3.0, y, MouseButton::Left, 0);
  assert_eq!(stage.chosen(), "25");
}

#[test]
fn search_keeps_what_was_chosen_when_the_chats_change() {
  let mut stage = Stage::opened(SIZE, numbered(500));
  for _ in 0..30 {
    stage.screen.key("Down");
  }
  let more = numbered(5).map(|chat| Found {
    id: format!("new-{}", chat.id).into(),
    ..chat
  });
  let chats: Vec<Found> = more.chain(numbered(500)).collect();
  let changes = stage.chats.clone();
  let rendered = stage.screen.renders(|_| changes.set(chats));
  stage.screen.settle();
  assert_eq!(stage.chosen(), "30");
  assert_eq!(rendered.get("Line"), None, "those in view are the same: {rendered:?}");
  assert!(stage.lines().len() < 40);
  stage.chats.update(|chats| chats.retain(|chat| &*chat.id != "30"));
  stage.screen.settle();
  assert_eq!(stage.chosen(), "new-0", "it is gone");
}

#[test]
fn search_says_when_nothing_is_there() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.write("harbour");
  assert!(stage.screen.shows("No chat or project has these words in its name."));
  assert_eq!(stage.lines(), [""; 0]);
  for key in ["Down", "Up", "Enter"] {
    stage.screen.key(key);
  }
  assert_eq!(stage.heard(), [""; 0]);

  let mut stage = Stage::opened(SIZE, []);
  assert!(stage.screen.shows("No other chats yet"));
  assert!(!stage.screen.shows("No chat or project"));
}

#[test]
fn search_stands_where_it_is_drawn() {
  for (size, many) in [(SIZE, 3), (SIZE, 5000), (SMALL, 3), (SMALL, 5000)] {
    let mut stage = Stage::opened(size, numbered(many));
    let place = stage.screen.bounds("search");
    assert_eq!((place.y, place.width), (TOP, WIDTH), "{size:?}");
    assert_eq!(place.x, (size.0 as f32 - WIDTH) / 2.0, "{size:?}");
    assert!(place.y + place.height <= size.1 as f32 - 32.0, "{place:?} in {size:?}");
    let list = stage.screen.bounds("search-found");
    assert!(list.y + list.height <= place.y + place.height);
    if many == 3 {
      assert_eq!(place.height, 4.0 + 32.0 + 2.0 + 9.0 + 2.0 + 3.0 * STEP - 2.0 + 4.0);
    }
    assert_eq!(stage.screen.ids("scrim-"), [""; 0]);
  }
}

#[test]
fn search_goes_with_the_size_of_the_window() {
  let mut stage = Stage::opened(SIZE, numbered(5000));
  let before = stage.screen.bounds("search-found").height;
  assert_eq!(before, 10.0 * STEP);
  for _ in 0..9 {
    stage.screen.key("Down");
  }
  stage.screen.resize(SMALL.0, SMALL.1);
  stage.screen.settle();
  let place = stage.screen.bounds("search");
  assert!(place.y + place.height <= SMALL.1 as f32 - 32.0, "{place:?}");
  assert!(stage.screen.bounds("search-found").height < before);
  assert_eq!(stage.chosen(), "9");
  stage.screen.resize(SIZE.0, SIZE.1);
  stage.screen.settle();
  assert_eq!(stage.screen.bounds("search-found").height, before);
  assert_eq!(stage.chosen(), "9");
}

#[test]
fn search_goes_with_the_window_and_the_chats_at_once() {
  let mut stage = Stage::opened(SIZE, numbered(500));
  for _ in 0..12 {
    stage.screen.key("Down");
  }
  let more = numbered(15).map(|chat| Found {
    id: format!("new-{}", chat.id).into(),
    ..chat
  });
  stage.chats.set(more.chain(numbered(500)).collect());
  stage.screen.resize(SMALL.0, SMALL.1);
  stage.screen.settle();
  assert_eq!(stage.chosen(), "12");
}

#[test]
fn search_is_closed_by_esc_and_by_a_press_beside_it() {
  let mut stage = Stage::opened(SIZE, some());
  let place = stage.screen.bounds("search");
  stage
    .screen
    .click_at(place.x + 100.0, place.y + 42.0, MouseButton::Left, 1);
  stage.screen.settle();
  assert!(stage.open.get_untracked(), "a press in it closes nothing");
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
  stage.screen.key("Esc");
  stage.screen.settle();
  assert!(!stage.open.get_untracked() && !stage.screen.is_there("search"));
  assert_eq!(stage.screen.focus().as_deref(), Some("opens"));
  assert_eq!(stage.heard(), ["closed"]);

  stage.screen.click("opens");
  stage.screen.settle();
  assert_eq!(stage.screen.focus().as_deref(), Some("search-field"));
  stage.screen.click_at(40.0, 600.0, MouseButton::Left, 1);
  stage.screen.settle();
  assert!(!stage.open.get_untracked() && !stage.screen.is_there("search"));
  assert_eq!(stage.screen.focus().as_deref(), Some("opens"));
  assert_eq!(stage.heard(), ["closed"]);
}

#[test]
fn search_stays_open_when_the_second_press_of_a_double_click_falls_beside_it() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.key("Esc");
  stage.screen.settle();
  assert_eq!(stage.heard(), ["closed"]);
  let button = stage.screen.bounds("opens");
  let (x, y) = (button.x + button.width / 2.0, button.y + button.height / 2.0);
  stage.screen.click_at(x, y, MouseButton::Left, 1);
  stage.screen.wait(DOUBLE / 2);
  stage.screen.click_at(x, y, MouseButton::Left, 1);
  stage.screen.settle();
  assert!(stage.open.get_untracked() && stage.screen.is_there("search"));
  assert!(stage.heard().is_empty());
  stage.screen.wait(DOUBLE);
  stage.screen.click_at(x, y, MouseButton::Left, 1);
  assert!(!stage.open.get_untracked());
  assert_eq!(stage.heard(), ["closed"]);
}

#[test]
fn search_stays_open_when_its_text_is_selected_beyond_it() {
  let mut stage = Stage::opened(SIZE, some());
  stage.screen.write("ferry");
  let from = stage.screen.bounds("search-field");
  stage.screen.drag((from.x + 20.0, from.y + 16.0), (40.0, 600.0));
  stage.screen.settle();
  assert!(stage.open.get_untracked());
  assert_eq!(stage.heard(), [""; 0]);
}

#[test]
fn search_has_a_dot_between_the_name_and_the_project_whichever_way_they_are_read() {
  let hebrew = ("קישורים שבורים בטלפון", "מפת-הנמל");
  let pairs = [
    ("Dates", "ferry-times"),
    ("Dates", hebrew.1),
    (hebrew.0, "ferry-times"),
    hebrew,
  ];
  let chats = pairs.iter().zip(0..);
  let chats = chats.map(|((name, project), number)| chat(&number.to_string(), name, project));
  let mut stage = Stage::opened(SIZE, chats);
  for ((name, project), number) in pairs.into_iter().zip(0..) {
    let painted = painted(&mut stage.screen, &format!("search-{number}"));
    let says: Vec<_> = painted.iter().map(|(_, text)| &**text).collect();
    assert_eq!(says, [name, "·", project, "3w"]);
  }
}

#[test]
fn search_cuts_long_names() {
  let long = "Winter timetable of the northern line ".repeat(6);
  let of = |id, name: &str, project: &str| Found {
    is_archived: true,
    ..chat(id, name, project)
  };
  let mut stage = Stage::opened(
    SMALL,
    [
      of("long", &long, "ferry-times"),
      of("project", "Dates", &long),
      of("both", &long, &long),
      of("right", &RIGHT_TO_LEFT.repeat(3), RIGHT_TO_LEFT),
    ],
  );
  let screen = &mut stage.screen;
  assert_eq!(screen.sticks_out_of("search"), [""; 0]);
  for id in ["search-long", "search-project", "search-both", "search-right"] {
    let line = screen.bounds(id);
    assert_eq!((line.width, line.height), (WIDTH - 8.0, 32.0), "{id}");
    assert!(screen.text(id).ends_with("archived, 3w"));
    let before = screen.texts().len();
    let name = screen.bounds(id);
    screen.click_at(name.x + 60.0, name.y + 16.0, MouseButton::Left, 0);
    screen.wait(REST);
    let is_cut = id != "search-project";
    assert_eq!(
      screen.texts().len() > before + 150,
      is_cut,
      "{id} is said under the pointer"
    );
    screen.leave();
    screen.wait(REST);
  }
}

#[test]
fn search_follows_the_theme() {
  let chats = Signal::new(some().to_vec());
  for typed in ["", "ferry", "harbour master"] {
    let text = Signal::new(typed.to_owned());
    let search = Search {
      id: "search".into(),
      found: finds(&text, &chats),
      text,
      are_chats_disabled: false,
      on_open: Arc::new(|_| {}),
    };
    Paper::of(Theme::Dark, move || search.clone()).follows_the_theme();
  }
}
