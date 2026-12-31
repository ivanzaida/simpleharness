mod folders;
mod here;
mod moving;
mod near;
mod onward;
mod pictures;
mod removing;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::color::Color;
use simpleharness::known::Seen;
use simpleharness::place::{Dialog, NamedAt, Page, Place, Renaming};
use simpleharness::sidebar::Sidebar;
use simpleharness_link::chat::{ChatId, Now};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::{Project, Theme};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_ui::marks::Colours;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::screen::written_with_ctrl;
use simpleharness_ui::sidebar::WIDTH;
use simpleharness_ui::theme::Shade;

use crate::support::conversation::Conversation;
use crate::support::later::with;
use crate::support::scene::{
  self, CSV, DUPLICATES, FERRY_TIMES, HEIC, LINKS, NOTES_SITE, PARSER, PHOTO_SORTER, ROUTES, SEARCH, claude, codex,
  deepseek_flash, now, stands,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::World;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
pub const WEEK: u64 = 7 * DAY;
const MONTH: u64 = 30 * DAY;
pub const FARES: ChatId = 101;
const SUMMER: ChatId = 102;
const SET_UP: ChatId = 103;
pub const BY_DATE: ChatId = 104;
const PHOTOS: ChatId = 105;
const LOADER_CIRCLE: char = '\u{E10A}';
const RIGHT_TO_LEFT: &str = "جداول العبارات الشتوية لميناء الشمال كما كتبها مكتب الميناء في السنة الماضية";

fn alone(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::of(stage, (WIDTH as u32, 900), |ctx| ctx.mount::<Sidebar>(()));
  screen.settle();
  screen
}

fn done(id: ChatId, project: &str, title: &str, ago: u64) -> Conversation {
  let mut chat = Conversation::new(id, project, title, 0);
  chat.said("Go on.");
  chat.begins(&codex());
  chat.text("It is done.");
  chat.ends(Ended::Done);
  chat.ends_at(now() - ago);
  chat
}

fn archived(id: ChatId, project: &str, title: &str, ago: u64) -> Conversation {
  let mut chat = done(id, project, title, ago);
  chat.listed.put_away = true;
  chat
}

pub fn with_an_archive() -> World {
  let mut world = scene::world();
  world.chats.extend([
    archived(FARES, FERRY_TIMES, "Fares for bicycles", 3 * WEEK),
    archived(SUMMER, FERRY_TIMES, "Summer timetable 2026", 4 * MONTH),
    archived(SET_UP, FERRY_TIMES, "Set up the project", 5 * MONTH),
    archived(BY_DATE, PHOTO_SORTER, "Rename photos by date", 3 * WEEK),
    archived(PHOTOS, NOTES_SITE, "Show photos on the start page", 6 * WEEK),
  ]);
  world
}

fn with_nothing(folder: String) -> Project {
  Project {
    folder,
    ..Project::default()
  }
}

fn many(project: &str, chats: ChatId) -> impl Iterator<Item = Conversation> {
  (0..chats).map(move |number| {
    let ago = DAY + number * MINUTE;
    done(1000 + number, project, &format!("Chat {number}"), ago)
  })
}

fn project(folder: &str) -> String {
  format!("project-{folder}")
}

fn chat(id: ChatId) -> String {
  format!("chat-{id}")
}

fn goes_to(screen: &mut Screen, id: &str) {
  let mut stops = Vec::new();
  while screen.focus().as_deref() != Some(id) {
    screen.key("Tab");
    stops.extend(screen.focus());
    assert!(stops.len() < 300, "no {id} in {stops:?}");
  }
}

fn rows(screen: &Screen) -> Vec<String> {
  let is_control = |id: &str| {
    ["-more", "-less", "-new-chat", "-icon", "-mark"]
      .iter()
      .any(|end| id.ends_with(end))
  };
  let mut rows = screen.ids("");
  rows.retain(|id| (id.starts_with("project-") || id.starts_with("chat-")) && !is_control(id));
  rows
}

/// What is far out of view is not built.
fn rows_to_the_end(screen: &mut Screen) -> BTreeSet<String> {
  screen.scroll("sidebar", -100_000.0);
  let (mut all, first) = (BTreeSet::new(), rows(screen).swap_remove(0));
  loop {
    all.extend(rows(screen));
    let before = screen.bounds(&first);
    screen.scroll("sidebar", 300.0);
    if screen.bounds(&first) == before {
      break;
    }
  }
  screen.scroll("sidebar", -100_000.0);
  all
}

fn page(screen: &Screen) -> Place {
  screen.desk.places.now().get_untracked()
}

fn new_chat(folder: &str) -> Place {
  Place::NewChat {
    project: Some(folder.to_owned()),
  }
}

fn shows_the_archive(screen: &mut Screen) {
  screen.click("sidebar-filter");
  screen.settle();
  screen.click("sidebar-show-archived");
  screen.settle();
}

fn inside(screen: &mut Screen, id: &str) -> Vec<Quad> {
  let bounds = screen.bounds(id);
  let mut quads = screen.painted();
  quads.retain(|quad| {
    // `painted` gives a turned quad by its turned corner.
    let (right, down, turned) = (quad.width / 2.0, quad.height / 2.0, quad.transform);
    let x = quad.x + turned.a * right + turned.c * down;
    let y = quad.y + turned.b * right + turned.d * down;
    let is_in = (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y);
    is_in && quad.opacity > 0.0
  });
  quads
}

fn filled(quad: &Quad, width: f32, height: f32) -> Option<Color> {
  match quad.content {
    QuadContent::Rect { color, .. } if (quad.width, quad.height) == (width, height) && color.a() > 0 => Some(color),
    _ => None,
  }
}

fn is_lit(screen: &mut Screen, id: &str) -> bool {
  let bounds = screen.bounds(id);
  inside(screen, id)
    .iter()
    .any(|quad| filled(quad, bounds.width, bounds.height).is_some())
}

pub fn mark(screen: &mut Screen, id: &str) -> Option<Mark> {
  let dots: Vec<Color> = inside(screen, id)
    .iter()
    .filter_map(|quad| filled(quad, 8.0, 8.0))
    .collect();
  match dots[..] {
    [] => (ring(screen, id).is_some() || screen.text(id).contains(LOADER_CIRCLE)).then_some(Mark::Works),
    [dot] if dot == Shade::Attention.value(Theme::Dark) => Some(Mark::Needs),
    [dot] if dot == Shade::Link.value(Theme::Dark) => Some(Mark::New),
    _ => panic!("`{id}` has the marks {dots:?}"),
  }
}

fn ring(screen: &mut Screen, id: &str) -> Option<Color> {
  let quads = inside(screen, id);
  quads.iter().find_map(|quad| match &quad.content {
    QuadContent::Svg { data } if quad.width == 20.0 => data.stroke_override(),
    _ => None,
  })
}

/// Without the symbols, which are letters of a font of their own, in the part of Unicode that is for no language.
fn says(screen: &Screen, id: &str) -> String {
  let text = screen.text(id);
  let words = text.split_whitespace();
  let words = words.filter(|word| !word.starts_with(|letter| ('\u{E000}'..='\u{F8FF}').contains(&letter)));
  words.collect::<Vec<_>>().join(" ")
}

#[test]
fn sidebar_menu_of_a_project_hears_a_letter_for_its_lines() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let photos = project(PHOTO_SORTER);
  let menu = format!("{photos}-menu");
  let opens = |screen: &mut Screen| {
    screen.wait(DOUBLE);
    screen.hover(&photos);
    screen.click(&format!("{photos}-more"));
    screen.settle();
    assert!(screen.is_there(&menu));
  };
  opens(&mut screen);
  assert_eq!(
    says(&screen, &menu),
    "New chat N Project settings S Remove from the list"
  );
  assert_eq!(screen.sticks_out_of(&menu), [""; 0]);
  screen.key("N");
  screen.settle();
  assert_eq!(page(&screen), new_chat(PHOTO_SORTER));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert_eq!(screen.value("message-text"), "", "the letter is not written there");

  opens(&mut screen);
  screen.key("S");
  screen.settle();
  assert_eq!(page(&screen), Place::Settings(Page::Project(PHOTO_SORTER.to_owned())));
}

#[test]
fn sidebar_has_projects_in_their_order_and_the_last_used_chat_first() {
  let stage = Stage::drawn();
  let mut screen = alone(&stage);
  let expected = |ferry: [ChatId; 3]| {
    let mut rows = vec![project(FERRY_TIMES)];
    rows.extend(ferry.map(chat));
    rows.push(project(PHOTO_SORTER));
    rows.extend([HEIC, DUPLICATES].map(chat));
    rows.push(project(NOTES_SITE));
    rows.extend([LINKS, SEARCH].map(chat));
    rows
  };
  assert_eq!(rows(&screen), expected([CSV, PARSER, ROUTES]));
  for (id, name, age) in [
    (CSV, "Last CSV row missing", "now"),
    (PARSER, "Winter timetable parser", ""),
    (ROUTES, "Speed up route search", "2h"),
    (HEIC, "Read HEIC photo dates", ""),
    (DUPLICATES, "Skip duplicate imports", "3d"),
    (SEARCH, "Move search to header", "1w"),
  ] {
    let row = says(&screen, &chat(id));
    assert!(row.starts_with(name) && row.ends_with(age), "{row}");
  }

  stage.wait(Duration::from_secs(1));
  stage.chat(ROUTES, |chat| chat.said("And the way back?"));
  screen.settle();
  assert_eq!(rows(&screen), expected([ROUTES, CSV, PARSER]));
  let place = |screen: &mut Screen, id: &str| screen.bounds(id).y;
  assert!(place(&mut screen, "chat-5") < place(&mut screen, "chat-7"));
  assert!(place(&mut screen, "chat-1") < place(&mut screen, "sidebar-settings"));
}

#[test]
fn sidebar_opens_chats_the_search_and_the_settings() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let selected = |screen: &mut Screen, id: &str| screen.said(id, "a11y_selected").is_some();
  assert!(selected(&mut screen, "sidebar-new-chat"));

  screen.click(&chat(ROUTES));
  screen.settle();
  assert_eq!(page(&screen), Place::Chat(ROUTES));
  assert!(selected(&mut screen, &chat(ROUTES)));
  assert!(!selected(&mut screen, &chat(CSV)) && !selected(&mut screen, "sidebar-new-chat"));

  assert!(says(&screen, "sidebar-new-chat").contains(&written_with_ctrl("N")));
  screen.click("sidebar-new-chat");
  screen.settle();
  assert_eq!(page(&screen), new_chat(FERRY_TIMES));
  assert!(selected(&mut screen, "sidebar-new-chat") && !selected(&mut screen, &chat(ROUTES)));

  assert!(says(&screen, "sidebar-search").contains(&written_with_ctrl("K")));
  screen.click("sidebar-search");
  screen.settle();
  let open = screen.desk.dialogs.all().get_untracked();
  assert!(matches!(&open[..], [open] if *open.dialog() == Dialog::Search));
  screen.desk.dialogs.close_all();

  screen.click("sidebar-settings");
  assert_eq!(page(&screen), Place::Settings(Page::General));
}

#[test]
fn sidebar_shows_ten_chats_of_a_project_and_the_older_ones_behind_a_link() {
  let mut world = scene::world();
  world.chats.extend(many(PHOTO_SORTER, 121));
  world.chats.extend(many(NOTES_SITE, 8).map(|mut chat| {
    chat.listed.id += 1000;
    chat
  }));
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  let more = format!("{}-show-more", project(PHOTO_SORTER));
  // "Read HEIC photo dates" is as old as the first of the many.
  assert_eq!(rows_to_the_end(&mut screen).len(), 3 + 3 + 10 + 10);
  assert_eq!(says(&screen, &more), "Show more · 113");
  assert!(screen.is_there(&chat(HEIC)) && !screen.is_there(&chat(DUPLICATES)));
  assert!(!screen.is_there(&format!("{}-show-more", project(NOTES_SITE))));

  screen.click(&more);
  screen.settle();
  assert_eq!(says(&screen, &more), "Show more · 13");
  screen.scroll("sidebar", 100_000.0);
  screen.click(&more);
  screen.settle();
  let all = rows_to_the_end(&mut screen);
  assert_eq!(all.len(), 3 + 3 + 123 + 10);
  assert!(!screen.is_there(&more) && all.contains(&chat(DUPLICATES)) && all.contains("chat-1120"));

  for _ in 0..2 {
    screen.click(&project(PHOTO_SORTER));
    screen.settle();
  }
  assert_eq!(says(&screen, &more), "Show more · 113");
}

#[test]
fn sidebar_scrolls_with_the_wheel_held_down_and_opens_no_chat() {
  let mut world = scene::world();
  world.chats.extend(many(FERRY_TIMES, 60));
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let folder = project(FERRY_TIMES);
  screen.click(&format!("{folder}-show-more"));
  screen.settle();
  let (row, top) = (screen.bounds(&chat(ROUTES)), screen.bounds(&folder).y);
  screen.drag_wheel(&chat(ROUTES), (0.0, 60.0));
  assert!(!screen.is_there(&chat(ROUTES)));
  assert!(
    screen.bounds(&folder).y < top - 200.0,
    "it goes on without the row that was pressed"
  );
  screen.press_wheel_at(row.center().0, row.center().1);
  screen.pull(0.0, -200.0);
  for _ in 0..10 {
    screen.turn();
  }
  screen.release_wheel();
  assert_eq!(screen.bounds(&chat(ROUTES)), row);
  assert_eq!(page(&screen), Place::Chat(CSV));
}

#[test]
fn sidebar_opens_no_chat_with_a_double_click_on_show_more() {
  let mut world = scene::world();
  world.chats.extend(many(PHOTO_SORTER, 121));
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  let begun = page(&screen);
  let more = format!("{}-show-more", project(PHOTO_SORTER));
  screen.hover(&more);
  let line = screen.bounds(&more);
  let (x, y) = (line.x + line.width / 2.0, line.y + line.height / 2.0);
  let press = |screen: &mut Screen<'_>| {
    screen.click_at(x, y, MouseButton::Left, 1);
    screen.settle();
  };
  press(&mut screen);
  screen.wait(DOUBLE / 2);
  press(&mut screen);
  assert_eq!(says(&screen, &more), "Show more · 13");
  assert_eq!(page(&screen), begun);
  screen.wait(DOUBLE);
  press(&mut screen);
  assert!(matches!(page(&screen), Place::Chat(_)), "a chat lies under the pointer");
}

#[test]
fn sidebar_keeps_a_project_folded_after_the_next_start() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  assert_eq!(says(&screen, &project(PHOTO_SORTER)), "photo-sorter · 2");
  assert!(!screen.is_there(&chat(HEIC)) && screen.is_there(&chat(CSV)));
  assert_eq!(
    screen.said(&project(PHOTO_SORTER), "a11y_expanded").as_deref(),
    Some("false")
  );
  stage.block_on(screen.desk.known.leave());
  drop(screen);

  let mut screen = Screen::on(&stage);
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)) && screen.is_there(&chat(CSV)));
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  assert!(screen.is_there(&chat(HEIC)));
  assert_eq!(says(&screen, &project(PHOTO_SORTER)), "photo-sorter");
}

#[test]
fn sidebar_marks_what_a_chat_is_at_until_it_is_looked_at() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let (parser, routes) = (chat(PARSER), chat(ROUTES));
  assert_eq!(mark(&mut screen, &parser), Some(Mark::Works));
  assert_eq!(mark(&mut screen, &routes), None);
  assert_eq!(mark(&mut screen, &chat(HEIC)), Some(Mark::New));

  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  assert_eq!(mark(&mut screen, &parser), Some(Mark::Needs));
  let failed = Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("Codex can’t be reached."),
  });
  for (ended, expected) in [
    (Ended::Interrupted, Some(Mark::Needs)),
    (failed, Some(Mark::Needs)),
    (Ended::Done, Some(Mark::New)),
    (Ended::Stopped, None),
  ] {
    stage.wait(Duration::from_secs(1));
    stage.chat(ROUTES, |chat| {
      chat.said("Go on.");
      chat.begins(&codex());
      chat.ends(ended.clone());
    });
    screen.settle();
    assert_eq!(mark(&mut screen, &routes), expected, "{ended:?}");
    screen.open(ROUTES);
    screen.settle();
    assert_eq!(mark(&mut screen, &routes), None, "it was looked at, {ended:?}");
    screen.open(CSV);
    screen.settle();
    assert_eq!(mark(&mut screen, &routes), None, "{ended:?}");
  }
}

#[test]
fn sidebar_marks_a_chat_that_waited_when_its_runner_ended() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  stage.wait(Duration::from_secs(1));
  for (id, now) in [(ROUTES, Now::Waiting), (PARSER, Now::Working)] {
    stage.chat(id, |chat| {
      chat.said("Go on.");
      stands(chat, now, None);
    });
  }
  screen.settle();
  let ended = [ROUTES, PARSER];
  for id in ended {
    screen.open(id);
    screen.settle();
  }
  screen.open(CSV);
  stage.crash();
  screen.until("the chats have ended", |screen| {
    let chats = screen.desk.known.chats().get_untracked();
    let own = chats.iter().filter(|shown| ended.contains(&shown.chat.id));
    !screen.desk.known.is_away() && own.clone().all(|shown| shown.chat.now == Now::Idle)
  });
  screen.settle();
  for id in ended {
    assert_eq!(mark(&mut screen, &chat(id)), Some(Mark::Needs), "{id}");
    screen.open(id);
    screen.settle();
    screen.open(CSV);
    screen.settle();
    assert_eq!(mark(&mut screen, &chat(id)), None, "{id} was looked at");
  }
}

#[test]
fn sidebar_shows_the_most_urgent_mark_of_a_folded_project() {
  let mut world = scene::world();
  world.settings.projects.push(with_nothing(r"E:\code\empty".to_owned()));
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  let empty = project(r"E:\code\empty");
  for folded in [&project(FERRY_TIMES), &project(PHOTO_SORTER), &empty] {
    assert_eq!(mark(&mut screen, folded), None);
    screen.click(folded);
  }
  screen.leave();
  screen.settle();
  assert_eq!(says(&screen, &project(FERRY_TIMES)), "ferry-times · 3");
  assert_eq!(mark(&mut screen, &project(FERRY_TIMES)), Some(Mark::Works));
  assert_eq!(mark(&mut screen, &project(PHOTO_SORTER)), Some(Mark::New));
  assert_eq!(
    (says(&screen, &empty).as_str(), mark(&mut screen, &empty)),
    ("empty · 0", None)
  );

  stage.chat(ROUTES, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  assert_eq!(mark(&mut screen, &project(FERRY_TIMES)), Some(Mark::Needs));
  // What was empty when it was drawn first gets a mark as well.
  stage.change(|world| world.chats.push(done(200, r"E:\code\empty", "The first one", 0)));
  screen.settle();
  assert_eq!(
    (says(&screen, &empty).as_str(), mark(&mut screen, &empty)),
    ("empty · 1", Some(Mark::New))
  );
  let seen = Arc::new(Seen {
    all_before: u64::MAX,
    ..Seen::default()
  });
  screen.desk.known.remembered().seen.set(seen);
  screen.settle();
  assert_eq!(mark(&mut screen, &empty), None);
}

#[test]
fn sidebar_says_by_itself_how_long_ago_something_happened() {
  let stage = Stage::drawn();
  let mut screen = alone(&stage);
  assert!(says(&screen, &chat(CSV)).ends_with("now") && says(&screen, &chat(ROUTES)).ends_with("2h"));
  screen.wait(Duration::from_secs(5 * 60));
  assert!(says(&screen, &chat(CSV)).ends_with("5m") && says(&screen, &chat(ROUTES)).ends_with("2h"));
}

#[test]
fn sidebar_never_says_that_a_chat_is_older_than_the_one_below_it() {
  let mut world = scene::world();
  world.chats = vec![
    done(FARES, FERRY_TIMES, "Fares for bicycles", 10_000),
    done(SUMMER, FERRY_TIMES, "Summer timetable 2026", 50_000),
  ];
  world.seen.as_mut().unwrap().all_before = now();
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  let (above, below) = (chat(FARES), chat(SUMMER));
  let ages = |screen: &Screen| [&above, &below].map(|id| says(screen, id).rsplit(' ').next().unwrap().to_owned());
  assert_eq!(ages(&screen), ["now", "now"]);
  screen.wait(Duration::from_secs(52));
  screen.click(&format!("{above}-more"));
  assert_eq!(ages(&screen), ["now", "now"]);
  screen.wait(Duration::from_secs(8));
  assert_eq!(ages(&screen), ["1m", "1m"]);
}

#[test]
fn sidebar_shows_the_archived_chats_in_place_of_the_others() {
  let stage = Stage::with(with_an_archive());
  let mut screen = alone(&stage);
  assert!(!screen.is_there(&chat(FARES)));
  screen.click("sidebar-filter");
  screen.settle();
  let checked = |screen: &mut Screen, id: &str| screen.said(id, "a11y_checked");
  assert_eq!(checked(&mut screen, "sidebar-show-chats").as_deref(), Some("true"));
  assert_eq!(checked(&mut screen, "sidebar-show-archived").as_deref(), Some("false"));
  screen.click("sidebar-show-archived");
  screen.settle();
  let expected = [
    vec![project(FERRY_TIMES)],
    [FARES, SUMMER, SET_UP].map(chat).into(),
    vec![project(PHOTO_SORTER), chat(BY_DATE), project(NOTES_SITE), chat(PHOTOS)],
  ];
  assert_eq!(rows(&screen), expected.concat());
  assert!(screen.shows("Archived chats") && screen.shows("Back to chats") && !screen.shows("Projects"));
  assert!(says(&screen, &chat(SUMMER)).ends_with("4mo"));
  assert!(screen.is_there(&format!("{}-more", project(FERRY_TIMES))));
  assert!(!screen.is_there(&format!("{}-new-chat", project(FERRY_TIMES))));

  screen.click(&project(FERRY_TIMES));
  screen.settle();
  assert!(!screen.is_there(&chat(FARES)));
  screen.click("sidebar-back");
  screen.settle();
  assert!(screen.is_there(&chat(CSV)) && !screen.is_there(&chat(BY_DATE)));
  assert!(screen.shows("Projects") && !screen.shows("Back to chats"));
}

#[test]
fn sidebar_leaves_out_projects_without_archived_chats() {
  let stage = Stage::drawn();
  let mut screen = alone(&stage);
  shows_the_archive(&mut screen);
  assert_eq!(rows(&screen), Vec::<String>::new());
  assert!(screen.shows("No archived chats"));
  stage.chat(HEIC, |chat| chat.listed.put_away = true);
  screen.settle();
  assert_eq!(rows(&screen), [project(PHOTO_SORTER), chat(HEIC)]);
}

#[test]
fn sidebar_marks_the_way_back_for_all_chats_that_are_out_of_sight() {
  let stage = Stage::with(with_an_archive());
  let mut screen = alone(&stage);
  shows_the_archive(&mut screen);
  assert_eq!(mark(&mut screen, "sidebar-back"), Some(Mark::Works));
  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  assert_eq!(mark(&mut screen, "sidebar-back"), Some(Mark::Needs));
  // An archived one is in sight.
  stage.chat(PARSER, |chat| chat.listed.put_away = true);
  screen.settle();
  assert_eq!(mark(&mut screen, "sidebar-back"), Some(Mark::New));
}

#[test]
fn sidebar_has_a_menu_and_a_new_chat_at_a_project() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let photos = project(PHOTO_SORTER);
  let of = |end: &str| format!("{photos}-{end}");
  assert!(!is_lit(&mut screen, &photos));
  screen.click(&of("new-chat"));
  screen.settle();
  assert_eq!(page(&screen), new_chat(PHOTO_SORTER));
  assert!(screen.is_there(&chat(HEIC)), "it was not folded");

  screen.click(&of("more"));
  screen.settle();
  let (row, more, menu) = (
    screen.bounds(&photos),
    screen.bounds(&of("more")),
    screen.bounds(&of("menu")),
  );
  assert_eq!(
    (menu.x, menu.y, menu.width),
    (more.x - 8.0, row.y + row.height + 4.0, 200.0)
  );
  screen.leave();
  assert!(is_lit(&mut screen, &photos), "its menu is open");
  screen.click(&of("settings"));
  screen.settle();
  assert_eq!(page(&screen), Place::Settings(Page::Project(PHOTO_SORTER.to_owned())));

  screen.desk.places.go(Place::Chat(CSV));
  screen.settle();
  screen.click(&of("more"));
  screen.settle();
  screen.click(&of("menu-new-chat"));
  screen.settle();
  assert_eq!(page(&screen), new_chat(PHOTO_SORTER));
  assert!(!screen.is_there(&of("menu-new-chat")));

  screen.click(&of("more"));
  screen.settle();
  screen.click(&of("remove"));
  screen.settle();
  assert!(screen.is_there("remove-project"));
}

#[test]
fn sidebar_keeps_a_chat_marked_while_its_menu_is_open() {
  let stage = Stage::drawn();
  let mut screen = alone(&stage);
  let (dots, photo) = (format!("{}-more", chat(HEIC)), chat(HEIC));
  let elsewhere = |screen: &mut Screen| {
    screen.hover("sidebar-settings");
    screen.settle();
    is_lit(screen, &photo)
  };
  assert!(!elsewhere(&mut screen));
  screen.click(&dots);
  assert!(elsewhere(&mut screen));
  screen.click(&dots);
  assert!(!elsewhere(&mut screen));
  screen.right_click(&photo);
  assert!(elsewhere(&mut screen));
}

#[test]
fn sidebar_gives_a_name_its_field_where_it_is_changed() {
  let stage = Stage::drawn();
  let mut screen = alone(&stage);
  let renaming = screen.desk.places.renaming().clone();
  let names = |at| {
    renaming.set(Some(Renaming { chat: HEIC, at }));
  };
  names(NamedAt::TitleBar);
  screen.settle();
  assert!(screen.is_there(&chat(HEIC)));
  names(NamedAt::Sidebar);
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)) && screen.is_there(&chat(DUPLICATES)));
  renaming.set(None);
  screen.settle();
  assert!(screen.is_there(&chat(HEIC)));
}

#[test]
fn sidebar_can_be_used_with_the_keyboard_alone() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  let photos = project(PHOTO_SORTER);
  let mut stops = Vec::new();
  while screen.focus().as_deref() != Some("sidebar-settings") {
    screen.key("Tab");
    stops.extend(screen.focus());
    assert!(stops.len() < 100, "{stops:?}");
  }
  let begins = stops.iter().position(|id| *id == photos).expect("one comes to it");
  let expected = [
    photos.clone(),
    format!("{photos}-more"),
    format!("{photos}-new-chat"),
    chat(HEIC),
    format!("{}-more", chat(HEIC)),
    chat(DUPLICATES),
  ];
  assert_eq!(stops[begins..begins + expected.len()], expected);

  while screen.focus().as_ref() != Some(&expected[1]) {
    screen.key("Shift+Tab");
  }
  assert!(is_lit(&mut screen, &photos), "its buttons are in view");
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there(&format!("{photos}-remove")));
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(&format!("{photos}-remove")));
  assert_eq!(screen.focus().as_ref(), Some(&expected[1]));

  screen.key("Enter");
  screen.settle();
  screen.key("End");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("remove"));
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there("remove-project"));
  assert_eq!(screen.focus().as_ref(), Some(&expected[1]));
  screen.key("Shift+Tab");
  screen.key(" ");
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)));
}

#[test]
fn sidebar_without_a_project_has_only_the_plus_and_the_settings() {
  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert!(screen.shows("No projects yet"));
  assert_eq!(rows(&screen), Vec::<String>::new());
  assert_eq!(screen.said("sidebar-new-chat", "a11y_selected"), None);
  screen.click("sidebar-search");
  screen.click("sidebar-new-chat");
  assert!(!screen.desk.dialogs.is_open());
  assert_eq!(page(&screen), Place::NewChat { project: None });
  screen.click("sidebar-settings");
  assert_eq!(page(&screen), Place::Settings(Page::General));
}

#[test]
fn sidebar_opens_the_next_row_while_the_tip_of_the_last_one_shows() {
  let stage = Stage::with({
    let mut world = scene::world();
    for (id, title) in [(601, "The first"), (602, "The second"), (603, "The third")] {
      let title = format!("{title} of the timetables of all the winters before this one");
      world.chats.push(done(id, NOTES_SITE, &title, id - 600));
    }
    world
  });
  let rest = Duration::from_secs(1);
  for size in [(1536, 900), (720, 480)] {
    let mut screen = Screen::on(&stage);
    screen.resize(size.0, size.1);
    screen.settle();
    if !screen.is_there(&chat(601)) {
      screen.click("title-bar-sidebar");
      screen.settle();
    }
    let listed = rows(&screen);
    let at = listed.iter().position(|id| *id == chat(601)).unwrap();
    assert_eq!(listed[at + 2], chat(603));
    for (from, to) in [(at, at + 1), (at + 1, at + 2), (at + 2, at + 1), (at + 1, at)] {
      if !screen.is_there(&chat(601)) {
        screen.click("title-bar-sidebar");
        screen.settle();
      }
      screen.leave();
      screen.wait(rest);
      let row = screen.bounds(&listed[from]);
      let before = screen.painted().len();
      screen.hover_at(row.x + 60.0, row.center().1);
      screen.wait(rest);
      assert!(
        screen.painted().len() > before,
        "{size:?}: {} says nothing",
        listed[from]
      );
      screen.click(&listed[to]);
      screen.settle();
      let shown = page(&screen);
      let wanted = Place::Chat(listed[to].trim_start_matches("chat-").parse().unwrap());
      assert_eq!(shown, wanted, "{size:?}: after {}", listed[from]);
    }
  }
}

#[test]
fn sidebar_says_nothing_of_projects_before_the_runner_was_there() {
  let stage = Stage::drawn();
  stage.reach(Reach::Fails("There is no such file.".to_owned()));
  let mut screen = alone(&stage);
  let links = ["sidebar-new-chat", "sidebar-search", "sidebar-settings"];
  assert_eq!(screen.ids("sidebar-"), links);
  assert!(!screen.shows("project") && !screen.shows("Projects"));
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.awaits_id(&chat(CSV));
  assert!(screen.shows("Projects"));
}

#[test]
fn sidebar_renders_only_the_row_of_a_chat_that_goes_on() {
  let mut world = scene::world();
  world.chats.extend(many(PHOTO_SORTER, 100));
  world
    .settings
    .projects
    .extend((0..100).map(|number| with_nothing(format!(r"E:\many\project-{number}"))));
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  stage.wait(Duration::from_secs(1));
  let rendered = screen.renders(|_| stage.chat(CSV, |chat| chat.said("And now?")));
  let own = ["ListedChat", "SidebarRow", "TooltipHost"];
  let others: Vec<_> = rendered.keys().filter(|name| !own.contains(name)).collect();
  assert_eq!((rendered["ListedChat"], rendered["SidebarRow"]), (1, 1), "{rendered:?}");
  assert!(others.is_empty(), "{rendered:?}");

  // It comes first now, so the list of its project is in another order.
  stage.wait(Duration::from_secs(1));
  let rendered = screen.renders(|_| stage.chat(ROUTES, |chat| chat.said("And now?")));
  assert_eq!((rendered["ListedChat"], rendered["SidebarRow"]), (1, 1), "{rendered:?}");
  assert_eq!(rendered["ChatsOfProject"], 1, "{rendered:?}");
  assert!(
    !rendered.contains_key("ListedProject") && !rendered.contains_key("Sidebar"),
    "{rendered:?}"
  );

  screen.hover(&chat(PARSER));
  let rendered = screen.renders(|screen| screen.click(&chat(PARSER)));
  assert_eq!((rendered["ListedChat"], rendered["SidebarRow"]), (1, 1), "{rendered:?}");
}

#[test]
fn sidebar_takes_long_and_strange_names() {
  let mut world = scene::world();
  let deep = format!(r"E:\{}\{}", "timetables\\".repeat(20), "n".repeat(60));
  let hidden = "E:\\code\\ferry\u{202e}semit".to_owned();
  let names = [deep.clone(), format!(r"E:\code\{RIGHT_TO_LEFT}"), hidden.clone()];
  for (number, folder) in names.iter().enumerate() {
    world.settings.projects.push(with_nothing(folder.clone()));
    let id = 300 + number as ChatId;
    world.chats.push(done(id, folder, &"A long name. ".repeat(16), MINUTE));
    world.chats.push(done(id + 100, folder, RIGHT_TO_LEFT, MINUTE));
  }
  let mut nameless = done(500, NOTES_SITE, "", 0);
  nameless.listed.title.clear();
  world.chats.push(nameless);
  world.folders.insert(
    hidden.clone(),
    Ok(Folder {
      path: hidden.clone(),
      kind: FolderKind::Ordinary,
    }),
  );
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  assert_eq!(screen.sticks_out_of("sidebar"), Vec::<String>::new());
  assert!(
    says(&screen, &project(&hidden)).contains(r"\u{202E}"),
    "{}",
    screen.texts()
  );
  assert!(says(&screen, "chat-500").starts_with("New chat"));
  for folder in &names {
    screen.click(&project(folder));
  }
  screen.settle();
  assert_eq!(screen.sticks_out_of("sidebar"), Vec::<String>::new());
}

#[test]
fn sidebar_shows_the_agent_whose_turn_runs_whoever_is_chosen_for_the_next_message() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let parser = chat(PARSER);
  let of = |agent: &str| Some(Colours::of(agent, Theme::Dark).agent);
  screen.open(PARSER);
  screen.settle();
  assert_eq!(ring(&mut screen, &parser), of("Codex"));
  let open = screen.desk.known.shown().get_untracked();
  open.chosen.set(Some(with(&claude())));
  screen.settle();
  assert_eq!(ring(&mut screen, &parser), of("Codex"));

  stage.chat(PARSER, |chat| chat.ends(Ended::Done));
  screen.settle();
  assert_eq!((ring(&mut screen, &parser), mark(&mut screen, &parser)), (None, None));
  for by in [claude(), deepseek_flash()] {
    stage.chat(PARSER, |chat| {
      chat.said("Go on.");
      chat.begins(&by);
    });
    screen.settle();
    assert_eq!(ring(&mut screen, &parser), of(&by.agent), "{}", by.agent);
    stage.chat(PARSER, |chat| chat.ends(Ended::Done));
  }
  stage.chat(PARSER, |chat| chat.compacts(&codex(), ""));
  screen.settle();
  assert_eq!(ring(&mut screen, &parser), of("Codex"));

  // An older runner tells of no agent.
  stage.chat(PARSER, |chat| chat.listed.agent_at_work = None);
  screen.settle();
  assert_eq!(ring(&mut screen, &parser), None);
  assert_eq!(mark(&mut screen, &parser), Some(Mark::Works));
}

#[test]
fn sidebar_renders_nothing_while_ten_chats_are_at_work() {
  let mut world = scene::world();
  let agents = [claude(), codex(), deepseek_flash()];
  world.chats = (0..10)
    .map(|number| {
      let mut chat = done(700 + number, FERRY_TIMES, &format!("Chat {number}"), number * MINUTE);
      chat.said("And now?");
      chat.begins(&agents[number as usize % 3]);
      chat
    })
    .collect();
  let stage = Stage::with(world);
  let mut screen = alone(&stage);
  for number in 0..10 {
    assert!(ring(&mut screen, &chat(700 + number)).is_some(), "{number}");
  }
  screen.hold_still();
  let mut frames = 0;
  let renders = screen.renders(|screen| frames = screen.draws_in(Duration::from_secs(1)));
  assert!(frames >= 20, "{frames}");
  assert!(renders.is_empty(), "{renders:?}");
}
