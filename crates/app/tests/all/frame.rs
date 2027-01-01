mod edge;
mod sliding;

use std::collections::BTreeMap;
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::app::window::WindowInfo;
use lurq::core::ElementRect;
use lurq::layout::quad::QuadContent;
use lurq::node::WindowControl;
use serde_json::json;
use simpleharness::frame::room::{Fit, Panes, Stands, View, Wants, fit};
use simpleharness::frame::{dimmed, size};
use simpleharness::known::{Connection, WindowPlace};
use simpleharness::place::{Dialog, NamedAt, PANES, Page, Pane, Place, Renaming, Side, Width};
use simpleharness_link::chat::Now;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Project, Theme};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::keys::{BACK, FORWARD};
use simpleharness_ui::presses::TO_SEE_IT;
use simpleharness_ui::window::HasLights;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, PARSER, ROUTES, SEARCH};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};

const CHANGES: Pane = Pane::Changes { file: None };
const HELPERS: Pane = Pane::Helpers { helper: None };
const NARROW: (u32, u32) = (1180, 760);
const OF_WINDOW: [(&str, WindowControl); 3] = [
  ("title-bar-minimize", WindowControl::Minimize),
  ("title-bar-maximize", WindowControl::Maximize),
  ("title-bar-close", WindowControl::Close),
];

fn at(screen: &mut Screen<'_>, id: &str) -> Option<(f32, f32)> {
  screen.is_there(id).then(|| {
    let bounds = screen.bounds(id);
    (bounds.x, bounds.x + bounds.width)
  })
}

fn lines(screen: &mut Screen<'_>) -> ElementRect {
  screen.bounds("lines-in-sight")
}

fn is_marked(screen: &mut Screen<'_>, id: &str) -> bool {
  screen.leave();
  screen.settle();
  let bounds = screen.bounds(id);
  screen.painted().iter().any(|quad| {
    let is_this = (quad.x, quad.y, quad.width, quad.height) == (bounds.x, bounds.y, bounds.width, bounds.height);
    is_this && matches!(quad.content, QuadContent::Rect { color, .. } if color.a() > 0)
  })
}

fn is_open(side: &Side) -> bool {
  side.opened().get_untracked().is_open
}

fn now(screen: &Screen<'_>) -> Place {
  screen.desk.places.now().get_untracked()
}

fn asked_to_write(screen: &Screen<'_>) -> u64 {
  screen.desk.places.message_box().get_untracked()
}

fn has_dialog(screen: &Screen<'_>, dialog: &Dialog) -> bool {
  let open = screen.desk.dialogs.all().get_untracked();
  open.iter().any(|opened| opened.dialog() == dialog)
}

fn loses_the_runner(screen: &mut Screen<'_>) {
  screen.stage.reach(Reach::Waits);
  screen.stage.crash();
  let connection = screen.desk.known.connection().clone();
  screen.until("the runner has gone", |_| {
    connection.get_untracked() == Connection::Starting
  });
  screen.settle();
  screen.wait(Duration::from_secs(1));
  screen.until("the runner is away", |screen| screen.desk.known.is_away());
  screen.settle();
}

fn in_ferry_times() -> Place {
  Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  }
}

#[test]
fn frame_says_in_the_title_bar_what_is_shown() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let bar = screen.text("title-bar");
  assert!(bar.contains("ferry-times") && bar.contains("New chat"), "{bar}");
  assert_eq!(screen.ids("title-bar-name"), [""; 0], "a new chat has no menu");
  assert!(screen.is_there("title-bar-panes"));
  assert_eq!(screen.ids("title-bar-details"), [""; 0]);

  screen.open(CSV);
  assert_eq!(
    screen.label("title-bar-name"),
    "ferry-times · Last CSV row missing",
    "all of it is one button"
  );
  assert!(!screen.text("title-bar").contains("archived"));
  stage.chat(CSV, |chat| chat.listed.put_away = true);
  screen.until("it is archived", |screen| screen.text("title-bar").contains("archived"));

  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.settle();
  let bar = screen.text("title-bar");
  assert!(bar.contains("Settings") && !bar.contains("ferry-times"), "{bar}");
  assert_eq!(screen.ids("title-bar-panes"), [""; 0]);

  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  assert!(screen.shows("simpleharness"));
  assert!(!screen.is_there("title-bar-name") && !screen.is_there("title-bar-details"));
}

#[test]
fn frame_writes_out_what_hides_in_the_name_of_a_folder() {
  let folder = "E:\\code\\ferry\u{202e}semit";
  let mut world = scene::world();
  world.settings.projects.push(Project {
    folder: folder.to_owned(),
    ..Project::default()
  });
  world.chats.push(Conversation::new(40, folder, "Dates", 0));
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(40);
  let label = screen.label("title-bar-name");
  assert!(label.ends_with("· Dates") && !label.contains('\u{202e}'), "{label:?}");
}

#[test]
fn frame_gives_a_long_name_the_room_there_is() {
  let long = "Winter timetable of the northern line ".repeat(6);
  let stage = Stage::drawn();
  stage.chat(CSV, |chat| chat.listed.title = long.clone());
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.resize(720, 480);
  screen.settle();
  assert_eq!(screen.sticks_out_of("title-bar"), [""; 0]);
  let name = at(&mut screen, "title-bar-name").unwrap();
  let details = at(&mut screen, "title-bar-details").unwrap();
  assert!(name.1 <= details.0, "{name:?} {details:?}");
}

#[test]
fn frame_opens_the_menu_and_the_field_at_the_name() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let renaming = screen.desk.places.renaming().clone();
  let named = |chat, at| Some(Renaming { chat, at });
  for elsewhere in [named(CSV, NamedAt::Sidebar), named(PARSER, NamedAt::TitleBar)] {
    renaming.set(elsewhere);
    screen.settle();
    assert!(screen.is_there("title-bar-name"), "{elsewhere:?}");
  }
  renaming.set(named(CSV, NamedAt::TitleBar));
  screen.settle();
  assert!(!screen.is_there("title-bar-name") && screen.shows("ferry-times"));
  renaming.set(None);
  screen.settle();
  assert!(screen.is_there("title-bar-name"));
}

#[test]
fn frame_goes_on_saying_why_a_name_is_refused_when_the_focus_leaves() {
  const FULL: &str = "The chat cannot be saved: database or disk is full.";
  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Rename { .. }), FULL);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let renaming = screen.desk.places.renaming().clone();
  for at in [NamedAt::TitleBar, NamedAt::Sidebar] {
    renaming.set(Some(Renaming { chat: CSV, at }));
    screen.settle();
    screen.write("Rows");
    screen.key("Enter");
    screen.until("it is refused", |screen| screen.shows(FULL));
    for elsewhere in ["message-text", "title-bar-details", "title-bar-details"] {
      screen.click(elsewhere);
      screen.settle();
      assert!(screen.shows(FULL), "{at:?} after {elsewhere}");
      assert_eq!(screen.value("chat-name"), "Rows");
    }
    renaming.set(None);
    screen.settle();
  }
}

#[test]
fn frame_a_press_on_why_a_name_is_refused_opens_and_drags_nothing() {
  let stage = Stage::drawn();
  stage.refuses(|ask| matches!(ask, Ask::Rename { .. }), "The disk is full.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let renaming = screen.desk.places.renaming().clone();
  for at in [NamedAt::TitleBar, NamedAt::Sidebar] {
    renaming.set(Some(Renaming { chat: CSV, at }));
    screen.settle();
    screen.write("Rows");
    screen.key("Enter");
    screen.until("it is refused", |screen| screen.shows("The disk is full."));
    let field = screen.bounds("chat-name");
    // Beside its text, where the title bar or another chat lies under it.
    let note = (field.x + 30.0, field.y + field.height + 6.0);
    assert!(!screen.click_drags(note), "{at:?}");
    for button in [MouseButton::Left, MouseButton::Right] {
      screen.click_at(note.0, note.1, button, 1);
      screen.settle();
      assert_eq!(now(&screen), Place::Chat(CSV), "{at:?}, {button:?}");
      assert!(!screen.is_there("chat-rename"), "{at:?}, {button:?}");
      assert!(screen.shows("The disk is full."), "{at:?}, {button:?}");
    }
    renaming.set(None);
    screen.settle();
  }
}

#[test]
fn frame_marks_the_buttons_of_what_is_on_the_screen() {
  let (panes, details) = ("title-bar-panes", "title-bar-details");
  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  let proposes = |side: &Side| side.is_open(&Pane::Proposed { question: 0 });
  screen.until("the change is beside the chat", |_| proposes(&side));
  assert!(!is_marked(&mut screen, "title-bar-sidebar"));
  assert!(is_marked(&mut screen, panes));
  assert!(is_marked(&mut screen, details), "there is room for both");
  screen.resize(1340, 900);
  assert!(!is_marked(&mut screen, details), "the pane has their place");
  screen.click(panes);
  screen.settle();
  assert!(!is_open(&side));
  screen.click("message-text");
  assert!(is_marked(&mut screen, details) && !is_marked(&mut screen, panes));
  screen.click(panes);
  screen.settle();
  assert!(proposes(&side) && is_marked(&mut screen, panes), "as it was");

  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  screen.click(panes);
  screen.settle();
  assert!(is_open(&side) && side.opened().get_untracked().tabs.is_empty());
  assert!(is_marked(&mut screen, panes) && screen.is_there("choice-changes"));
  screen.click("choice-changes");
  screen.settle();
  assert!(side.is_open(&CHANGES) && is_marked(&mut screen, panes));
  screen.click(panes);
  screen.settle();
  assert!(!is_open(&side));
}

#[test]
fn frame_moves_the_window_wherever_no_button_is() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(PARSER);
  screen.open(CSV);
  for id in [
    "title-bar-sidebar",
    "title-bar-name",
    "title-bar-details",
    "title-bar-panes",
    "title-bar-back",
  ] {
    let middle = screen.bounds(id).center();
    assert!(!screen.click_drags(middle), "{id}");
    // The menu of the chat, once it is open, would take the next press.
    screen.key("Esc");
    screen.settle();
  }
  let name = at(&mut screen, "title-bar-name").unwrap();
  for dialog in [None, Some(Dialog::Closing)] {
    if let Some(dialog) = dialog.clone() {
      screen.desk.dialogs.open(dialog);
      screen.settle();
    }
    assert!(screen.click_drags((name.1 + 40.0, 22.0)), "{dialog:?}");
    assert!(screen.click_drags((SIZE.0 as f32 / 2.0, 1.0)), "{dialog:?}");
    for (id, control) in OF_WINDOW {
      let (x, y) = screen.bounds(id).center();
      assert_eq!(screen.window_button(x, y), Some(control), "{dialog:?}");
      if control != WindowControl::Close {
        assert!(!screen.click_drags((x, y)), "{id} {dialog:?}");
      }
    }
  }
  assert!(has_dialog(&screen, &Dialog::Closing), "no press there closes it");
}

#[test]
fn frame_has_the_buttons_of_the_window_where_the_system_has_them() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let middles = OF_WINDOW.map(|(id, _)| screen.bounds(id).center().0);
  let sidebar = screen.bounds("title-bar-sidebar").x;
  let panes = at(&mut screen, "title-bar-panes").unwrap().1;
  if IS_A_MAC {
    assert_eq!((middles, sidebar), ([45.0, 68.0, 22.0], 86.0));
    assert_eq!(panes, SIZE.0 as f32 - 8.0);
  } else {
    assert!(middles.iter().all(|middle| *middle > panes), "{middles:?}");
    assert_eq!(sidebar, 8.0);
  }
}

#[test]
fn frame_has_no_lights_in_full_screen() {
  let stage = Stage::drawn();
  let mut window = stage.desk().window.info();
  assert_eq!(HasLights::are_over(&window), IS_A_MAC);
  window.is_full_screen = true;
  assert!(!HasLights::are_over(&window));
}

#[test]
fn frame_goes_back_and_forward_by_every_way() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  for chat in [CSV, PARSER, ROUTES] {
    screen.open(chat);
  }
  let chat = Place::Chat;
  screen.click("title-bar-forward");
  assert_eq!(now(&screen), chat(ROUTES), "it leads nowhere");
  let beside = |screen: &mut Screen<'_>, button| screen.click_at(700.0, 400.0, button, 1);
  for (back, forward) in [
    (
      Box::new(|screen: &mut Screen<'_>| screen.click("title-bar-back")) as Box<dyn Fn(&mut Screen<'_>)>,
      Box::new(|screen: &mut Screen<'_>| screen.click("title-bar-forward")) as Box<dyn Fn(&mut Screen<'_>)>,
    ),
    (
      Box::new(|screen| screen.key(BACK)),
      Box::new(|screen| screen.key(FORWARD)),
    ),
    (
      Box::new(|screen| screen.key("BrowserBack")),
      Box::new(|screen| screen.key("BrowserForward")),
    ),
    (
      Box::new(move |screen| beside(screen, MouseButton::Back)),
      Box::new(move |screen| beside(screen, MouseButton::Forward)),
    ),
  ] {
    let asked = asked_to_write(&screen);
    back(&mut screen);
    assert_eq!(now(&screen), chat(PARSER), "one step, not two");
    assert!(asked_to_write(&screen) > asked, "one can write there at once");
    forward(&mut screen);
    assert_eq!(now(&screen), chat(ROUTES));
  }
  screen.hold(BACK, 3);
  assert_eq!(now(&screen), chat(PARSER), "a key that is held is one press");

  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  screen.key(BACK);
  beside(&mut screen, MouseButton::Back);
  assert_eq!(now(&screen), chat(PARSER), "behind a dialog");
  screen.desk.dialogs.close_all();
  screen.settle();
  loses_the_runner(&mut screen);
  screen.key(BACK);
  beside(&mut screen, MouseButton::Back);
  screen.click("title-bar-back");
  assert_eq!(now(&screen), chat(PARSER), "without a runner");
}

#[test]
fn frame_lets_everything_go_in_its_order() {
  let beside = |width| Some(Stands::Beside(width));
  let over = Some(Stands::Over { is_large: false });
  let large = Some(Stands::Over { is_large: true });
  let wants = |sidebar, wanted, details_give_way| Wants {
    sidebar,
    details: true,
    width: Width {
      wanted,
      details_give_way,
    },
  };
  let chat = |window, panes, wants| {
    let Fit {
      sidebar,
      details,
      panes,
      covers_details,
    } = fit(window, View::Chat, panes, wants);
    assert!(!covers_details);
    (sidebar, details, panes)
  };
  for (window, has_sidebar, panes, wide, fits) in [
    (1016.0, true, Panes::Closed, PANES, (true, true, None)),
    (1015.0, true, Panes::Closed, PANES, (true, false, None)),
    (836.0, true, Panes::Closed, PANES, (true, false, None)),
    (835.0, true, Panes::Closed, PANES, (false, true, None)),
    (756.0, false, Panes::Closed, PANES, (false, true, None)),
    (755.0, false, Panes::Closed, PANES, (false, false, None)),
    (1424.0, true, Panes::Open, PANES, (true, true, beside(400.0))),
    (1423.0, true, Panes::Open, PANES, (true, true, beside(399.0))),
    (1344.0, true, Panes::Open, PANES, (true, true, beside(320.0))),
    (1343.0, true, Panes::Open, PANES, (true, false, beside(400.0))),
    (1123.0, true, Panes::Open, PANES, (true, false, beside(399.0))),
    (1044.0, true, Panes::Open, PANES, (true, false, beside(320.0))),
    (1043.0, true, Panes::Open, PANES, (false, false, beside(400.0))),
    (1164.0, false, Panes::Open, PANES, (true, true, beside(400.0))),
    (1163.0, false, Panes::Open, PANES, (true, true, beside(399.0))),
    (1083.0, false, Panes::Open, PANES, (true, false, beside(400.0))),
    (863.0, false, Panes::Open, PANES, (false, false, beside(399.0))),
    (784.0, true, Panes::Open, PANES, (false, false, beside(320.0))),
    (783.0, true, Panes::Open, PANES, (false, false, over)),
    (1536.0, true, Panes::Open, 512.0, (true, true, beside(512.0))),
    (1440.0, true, Panes::Open, 500.0, (true, true, beside(416.0))),
    (2560.0, true, Panes::Large, PANES, (false, false, large)),
    (600.0, true, Panes::Large, PANES, (false, false, large)),
  ] {
    assert_eq!(
      chat(window, panes, wants(has_sidebar, wide, false)),
      fits,
      "{window} {has_sidebar} {panes:?} {wide}"
    );
  }
  for (wanted, details, pane) in [(512.0, true, 512.0), (513.0, false, 513.0), (2000.0, false, 812.0)] {
    let fits = chat(1536.0, Panes::Open, wants(true, wanted, true));
    assert_eq!(fits, (true, details, beside(pane)), "dragged to {wanted}");
  }
  let closed = Wants {
    details: false,
    ..wants(true, 500.0, false)
  };
  assert_eq!(
    chat(1440.0, Panes::Open, closed),
    (true, true, beside(500.0)),
    "nobody needs the room"
  );
  for (window, has_sidebar, sidebar, covers_details, panes) in [
    (784.0, true, false, false, beside(320.0)),
    (783.0, true, false, true, over),
    (756.0, false, false, true, over),
    (755.0, false, false, false, over),
  ] {
    let expected = Fit {
      sidebar,
      details: false,
      covers_details,
      panes,
    };
    let fits = fit(
      window,
      View::Chat,
      Panes::OpenedByItself,
      wants(has_sidebar, PANES, false),
    );
    assert_eq!(fits, expected, "{window} {has_sidebar}");
  }
  let new = |window, panes, wide| fit(window, View::NewChat, panes, wants(true, wide, false));
  assert_eq!(new(784.0, Panes::Open, PANES).panes, beside(320.0));
  assert_eq!(new(783.0, Panes::Open, PANES).panes, over);
  assert_eq!(new(1536.0, Panes::Large, PANES).panes, beside(952.0));
  assert_eq!(new(1064.0, Panes::Large, PANES).panes, beside(480.0));
  assert_eq!(new(1064.0, Panes::Large, 600.0).panes, beside(600.0));
  assert_eq!(new(1063.0, Panes::Large, PANES).panes, beside(339.0));
  assert_eq!(new(783.0, Panes::Large, PANES).panes, over);
  assert!(
    !new(2560.0, Panes::Closed, PANES).details,
    "a chat that has not begun has none"
  );
  for view in [View::NothingYet, View::Settings, View::NoProject] {
    let fits = fit(836.0, view, Panes::Large, wants(true, PANES, false));
    assert_eq!((fits.sidebar, fits.panes), (true, None), "{view:?}");
  }
}

#[test]
fn frame_gives_the_chat_its_room_and_gives_back_the_rest() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  for (width, page, sidebar, details, panes) in [
    (1536, (268.0, 1528.0), true, true, None),
    (1016, (268.0, 1008.0), true, true, None),
    (1000, (268.0, 992.0), true, false, None),
    (700, (8.0, 692.0), false, false, None),
    (500, (8.0, 492.0), false, false, None),
    (1536, (268.0, 1528.0), true, true, None),
    (1536, (268.0, 1120.0), true, true, Some((1128.0, 1528.0))),
    (1424, (268.0, 1008.0), true, true, Some((1016.0, 1416.0))),
    (1400, (268.0, 1008.0), true, true, Some((1016.0, 1392.0))),
    (1340, (268.0, 924.0), true, false, Some((932.0, 1332.0))),
    (1100, (268.0, 708.0), true, false, Some((716.0, 1092.0))),
    (1040, (8.0, 624.0), false, false, Some((632.0, 1032.0))),
    (800, (8.0, 448.0), false, false, Some((456.0, 792.0))),
    (760, (8.0, 752.0), false, false, Some((352.0, 752.0))),
    (390, (8.0, 382.0), false, false, Some((8.0, 382.0))),
    (1536, (268.0, 1120.0), true, true, Some((1128.0, 1528.0))),
  ] {
    match panes {
      Some(_) => side.open(CHANGES),
      None => side.close(&CHANGES),
    }
    screen.resize(width, 760);
    screen.settle();
    assert_eq!(at(&mut screen, "page"), Some(page), "{width}");
    let whole = sidebar.then_some((0.0, 268.0));
    assert_eq!(at(&mut screen, "place-of-sidebar"), whole, "{width}");
    let whole = details.then_some((page.1 - 300.0, page.1));
    assert_eq!(at(&mut screen, "place-of-details"), whole, "{width}");
    assert_eq!(at(&mut screen, "place-of-panes"), panes, "{width}");
    let room = side.room().get_untracked();
    let pane = panes.is_none() || width >= 784;
    assert_eq!(
      (room.sidebar, room.details, room.pane),
      (sidebar, details, pane),
      "{width}"
    );
  }
  assert!(side.sidebar().get_untracked() && side.details().get_untracked());
}

#[test]
fn frame_lays_a_pane_over_the_chat_and_a_proposed_change_over_the_lines() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.resize(760, 760);
  let side = screen.desk.side.clone();
  let opens = |screen: &mut Screen<'_>| {
    side.open(CHANGES);
    screen.settle();
    let (pane, page) = (screen.bounds("place-of-panes"), screen.bounds("page"));
    assert_eq!((pane.y, pane.height), (page.y, page.height));
    assert_eq!((pane.x, pane.width), (352.0, 400.0));
  };
  opens(&mut screen);
  screen.picture("frame-pane-over");
  let middle = screen.bounds("place-of-panes").center();
  screen.click_at(middle.0, middle.1, MouseButton::Left, 1);
  let button = screen.bounds("title-bar-sidebar");
  screen.click_at(button.x - 3.0, button.center().1, MouseButton::Left, 1);
  screen.settle();
  assert!(side.is_open(&CHANGES), "neither in it nor in the title bar");
  for id in ["message", "lines-in-sight"] {
    let beside = screen.bounds(id);
    screen.click_at(beside.x + 20.0, beside.y + 20.0, MouseButton::Left, 1);
    screen.settle();
    assert!(!side.is_open(&CHANGES) && !screen.is_there("place-of-panes"), "{id}");
    opens(&mut screen);
  }
  screen.click("title-bar-panes");
  screen.settle();
  assert!(!screen.is_there("place-of-panes"));

  opens(&mut screen);
  let change = sliding::wants_to_edit(&stage);
  screen.until("the change is there", |screen| screen.desk.side.is_open(&change));
  let tabs = side.opened().get_untracked().tabs;
  let proposed = tabs.iter().find(|tab| matches!(tab, Pane::Proposed { .. }));
  side.goes_to(proposed.expect("a change is proposed").clone());
  screen.settle();
  let (pane, lines) = (screen.bounds("place-of-panes"), lines(&mut screen));
  assert_eq!((pane.y, pane.height), (lines.y, lines.height));
  screen.picture("frame-pane-over-with-a-change");

  side.open(Pane::File {
    path: "src/error.rs".to_owned(),
  });
  screen.settle();
  assert_eq!(
    side.opened().get_untracked().tabs.len(),
    3,
    "one is the change to decide about"
  );
  screen.key("Esc");
  screen.settle();
  assert!(!is_open(&side));

  screen.resize(SIZE.0, SIZE.1);
  side.open(CHANGES);
  screen.settle();
  screen.click_at(600.0, 200.0, MouseButton::Left, 1);
  screen.key("Esc");
  assert!(side.is_open(&CHANGES), "beside the chat it is in nobody's way");
}

#[test]
fn frame_keeps_the_pane_that_a_press_on_the_lines_opens() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  let file = |path: &str| Pane::Changes {
    file: Some(path.to_owned()),
  };
  let steps = [
    ("Edited", file("src/import/csv.rs")),
    ("DeepSeek", Pane::Helpers { helper: Some(1) }),
  ];
  for (width, pane_begins) in [(760, 352.0), (700, 292.0)] {
    screen.resize(width, 1200);
    for (says, opens) in &steps {
      side.open(file("tests/csv_rows.rs"));
      screen.settle();
      assert_eq!(
        at(&mut screen, "place-of-panes").map(|(begins, _)| begins),
        Some(pane_begins)
      );
      let step = screen
        .ids("step-")
        .into_iter()
        .find(|id| screen.text(id).contains(says));
      let step = screen.bounds(&step.unwrap());
      let press = (step.x + 6.0, step.center().1);
      for _ in 0..2 {
        screen.click_at(press.0, press.1, MouseButton::Left, 1);
        screen.settle();
        assert!(
          side.shows(opens) && screen.is_there("place-of-panes"),
          "{width}: {opens:?}"
        );
      }
      let lines = lines(&mut screen);
      screen.click_at(lines.x + 4.0, step.center().1, MouseButton::Left, 1);
      screen.settle();
      assert!(!is_open(&side), "{width}: beside the step");
    }
  }
}

#[test]
fn frame_gives_no_press_to_what_is_covered() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.resize(700, 760);
  screen.click("title-bar-sidebar");
  screen.settle();
  let lines = screen.desk.side.lines().clone();
  let (x, y) = screen.bounds("sidebar-over").center();
  screen.hover_at(x, y);
  assert!(!lines.hovered(), "they lie below the sidebar");
  screen.key("Esc");
  screen.settle();
  screen.hover_at(x, y);
  assert!(lines.hovered());
  screen.desk.side.open(CHANGES);
  screen.settle();
  let (x, y) = screen.bounds("place-of-panes").center();
  screen.hover_at(x, y);
  assert!(!lines.hovered(), "they lie below the pane");
}

#[test]
fn frame_makes_a_pane_as_wide_as_the_window() {
  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  let mut screen = Screen::on(&stage);
  let side = screen.desk.side.clone();
  side.open(CHANGES);
  side.enlarge(true);
  screen.settle();
  assert_eq!(at(&mut screen, "page"), Some((8.0, 568.0)));
  assert_eq!(at(&mut screen, "place-of-panes"), Some((576.0, 1528.0)));

  screen.open(CSV);
  side.open(CHANGES);
  side.enlarge(true);
  screen.settle();
  assert!(!screen.is_there("place-of-sidebar") && !screen.is_there("place-of-details"));
  let (pane, lines) = (screen.bounds("place-of-panes"), lines(&mut screen));
  assert_eq!((pane.x, pane.width), (8.0, SIZE.0 as f32 - 16.0));
  assert_eq!((pane.y, pane.height), (lines.y, lines.height));
  side.enlarge(false);
  screen.settle();
  assert!(screen.is_there("place-of-sidebar") && screen.is_there("place-of-panes"));
}

#[test]
fn frame_keeps_a_large_pane_in_sight_beside_no_room_for_a_new_chat() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(760, 760);
  screen.settle();
  screen.click("title-bar-panes");
  screen.settle();
  let small = at(&mut screen, "place-of-panes");
  screen.click("enlarge-panes");
  screen.settle();
  assert!(screen.desk.side.large().get_untracked());
  assert_eq!(at(&mut screen, "place-of-panes"), small);
  screen.click("title-bar-panes");
  screen.settle();
  assert!(!screen.is_there("place-of-panes"));
  screen.click("title-bar-panes");
  screen.settle();
  assert_eq!(at(&mut screen, "place-of-panes"), small);
  screen.click("enlarge-panes");
  screen.resize(1536, 760);
  screen.settle();
  assert!(!screen.desk.side.large().get_untracked() && screen.is_there("place-of-panes"));
}

#[test]
fn frame_makes_a_large_pane_small_with_esc_before_it_closes_it() {
  let file = Pane::File {
    path: "src/error.rs".to_owned(),
  };
  let stage = Stage::drawn();
  for width in [SIZE.0, 760] {
    let mut screen = Screen::on(&stage);
    screen.resize(width, 760);
    screen.open(CSV);
    let side = screen.desk.side.clone();
    let esc = |screen: &mut Screen<'_>| {
      screen.key("Esc");
      screen.settle();
      (side.large().get_untracked(), is_open(&side))
    };
    side.open(file.clone());
    side.open(CHANGES);
    side.enlarge(true);
    screen.settle();
    assert_eq!(esc(&mut screen), (false, true), "{width}");
    assert!(screen.is_there("place-of-panes"));
    assert_eq!(esc(&mut screen), (false, false), "{width}");
  }

  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  side.open(CHANGES);
  side.enlarge(true);
  screen.settle();
  screen.key("Esc");
  screen.settle();
  screen.click("message-text");
  screen.key("Esc");
  assert!(side.is_open(&CHANGES), "one was done with it");

  screen.desk.places.go(Place::NewChat { project: None });
  side.open(CHANGES);
  side.enlarge(true);
  screen.settle();
  assert!(screen.is_there("place-of-panes"));
  screen.key("Esc");
  screen.settle();
  assert!(!side.large().get_untracked() && side.is_open(&CHANGES));
}

#[test]
fn frame_closes_no_pane_with_the_esc_that_ends_the_scrolling() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(760, 760);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  let file = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  side.open(file.clone());
  screen.awaits_id("file-text");
  screen.settle();
  screen.press_wheel("file-text");
  screen.pull(0.0, 100.0);
  assert!(screen.is_pulled());
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_pulled() && side.is_open(&file));
  screen.release_wheel();
  screen.key("Esc");
  screen.settle();
  assert!(!side.is_open(&file));
}

#[test]
fn frame_opens_and_closes_the_sidebar_and_the_details() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  for (button, place, wanted) in [
    ("title-bar-sidebar", "place-of-sidebar", side.sidebar()),
    ("title-bar-details", "place-of-details", side.details()),
  ] {
    screen.click(button);
    screen.settle();
    assert!(!screen.is_there(place) && !wanted.get_untracked(), "{button}");
    screen.click(button);
    screen.settle();
    assert!(screen.is_there(place) && wanted.get_untracked(), "{button}");
  }
}

#[test]
fn frame_lays_over_the_page_what_has_no_place_beside_it() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  screen.resize(700, 760);
  screen.settle();
  screen.hold_still();
  for (button, over) in [
    ("title-bar-sidebar", "sidebar-over"),
    ("title-bar-details", "details-over"),
  ] {
    let opens = |screen: &mut Screen<'_>| {
      screen.click(button);
      screen.rest();
      screen.settle();
      assert!(screen.is_there(over), "{over}");
      assert_eq!(at(screen, "page"), Some((8.0, 692.0)), "it moves nothing");
      screen.bounds(over)
    };
    let bounds = opens(&mut screen);
    // Beside whatever can be pressed there.
    screen.click_at(bounds.x + 3.0, bounds.center().1, MouseButton::Left, 1);
    screen.settle();
    assert!(screen.is_there(over), "{over}: a press in it");
    screen.click(button);
    screen.settle();
    assert!(!screen.is_there(over), "{over}: the button again");
    opens(&mut screen);
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there(over), "{over}: Esc");
    opens(&mut screen);
    for x in [330.0, bounds.center().0] {
      screen.click_at(x, 400.0, MouseButton::Middle, 1);
      screen.settle();
      assert!(screen.is_there(over), "{over}: the wheel is pressed to scroll");
    }
    screen.click_at(330.0, 400.0, MouseButton::Left, 1);
    screen.settle();
    assert!(!screen.is_there(over), "{over}: a press beside it");
    opens(&mut screen);
    screen.desk.places.go(now(&screen));
    screen.settle();
    assert!(!screen.is_there(over), "{over}: something chosen in it");
  }
  assert!(side.sidebar().get_untracked() && side.details().get_untracked());

  let mut screen = too_narrow(&stage, &Place::Chat(CSV));
  screen.click("title-bar-sidebar");
  screen.settle();
  assert_eq!(screen.label("title-bar-sidebar"), "Hide sidebar");
  screen.picture("frame-sidebar-over");
  let sidebar = screen.bounds("sidebar-over");
  assert_eq!((sidebar.x, sidebar.y, sidebar.width), (0.0, 44.0, 268.0));
  screen.click("title-bar-details");
  screen.settle();
  assert!(!screen.is_there("sidebar-over"), "one at a time");
  assert!(is_marked(&mut screen, "title-bar-details"));
  screen.picture("frame-details-over");
  let (details, lines) = (screen.bounds("details-over"), lines(&mut screen));
  assert_eq!((details.x + details.width, details.width), (684.0, 304.0));
  assert_eq!(details.y, lines.y + 8.0);
  assert!(
    details.y + details.height <= lines.y + lines.height - 8.0,
    "{details:?} over {lines:?}"
  );
  screen.resize(SIZE.0, SIZE.1);
  screen.settle();
  assert!(!screen.is_there("details-over") && screen.is_there("place-of-details"));
}

#[test]
fn frame_has_the_bar_of_the_sidebar_between_the_rows_and_the_page() {
  let last = format!("chat-{SEARCH}");
  for (width, sidebar) in [(SIZE.0, "place-of-sidebar"), (700, "sidebar-over")] {
    let stage = Stage::drawn();
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.resize(width, 360);
    screen.settle();
    if !screen.is_there(sidebar) {
      screen.click("title-bar-sidebar");
      screen.settle();
    }
    let (sidebar, settings) = (screen.bounds(sidebar), screen.bounds("sidebar-settings"));
    let ends = settings.x + settings.width;
    assert_eq!(sidebar.x + sidebar.width, ends + 8.0, "{width}");
    let quads = screen.painted();
    let bar = quads.iter().find(|quad| (quad.x, quad.width) == (ends + 4.0, 4.0));
    let (x, y) = bar.map(|bar| (bar.x + 2.0, bar.y + 10.0)).expect("the bar is there");
    screen.picture(&format!("frame-sidebar-scrolls-{width}"));
    assert!(!screen.in_view(&last));
    screen.drag((x, y), (x, 340.0));
    screen.settle();
    assert!(screen.in_view(&last), "{width}");
  }
}

#[test]
fn frame_lays_the_details_over_the_chat_beside_a_pane_and_over_a_pane() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  screen.resize(1340, 900);
  side.open(CHANGES);
  screen.settle();
  assert!(!is_marked(&mut screen, "title-bar-details"));
  screen.click("title-bar-details");
  screen.settle();
  assert!(is_marked(&mut screen, "title-bar-details"));
  let (details, pane) = (screen.bounds("details-over"), screen.bounds("place-of-panes"));
  assert_eq!((details.x + details.width, details.width), (pane.x - 16.0, 304.0));
  assert_eq!(details.y, pane.y + 8.0);
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("details-over") && side.is_open(&CHANGES));

  screen.resize(760, 760);
  screen.click("title-bar-details");
  screen.settle();
  assert!(screen.is_there("details-over") && screen.is_there("place-of-panes"));
  screen.key("Esc");
  screen.settle();
  assert!(
    !screen.is_there("details-over") && side.is_open(&CHANGES),
    "one after the other"
  );
  screen.key("Esc");
  screen.settle();
  assert!(!side.is_open(&CHANGES));

  screen.resize(SIZE.0, SIZE.1);
  side.open(CHANGES);
  side.enlarge(true);
  screen.settle();
  screen.click("title-bar-sidebar");
  screen.settle();
  assert!(screen.is_there("sidebar-over") && side.large().get_untracked());
}

#[test]
fn frame_closes_what_is_laid_over_with_whatever_is_chosen_in_it() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  screen.resize(1340, 900);
  side.open(CHANGES);
  screen.settle();
  screen.click("title-bar-details");
  screen.settle();
  assert!(screen.is_there("details-over"));
  side.open(CHANGES);
  screen.settle();
  assert!(!screen.is_there("details-over"), "the changes are open already");
  assert!(side.is_open(&CHANGES));

  screen.resize(700, 760);
  let page = Place::Settings(Page::Servers);
  screen.desk.places.go(page.clone());
  screen.settle();
  screen.click("title-bar-sidebar");
  screen.settle();
  assert!(screen.is_there("sidebar-over"));
  screen.desk.places.go(page);
  screen.settle();
  assert!(!screen.is_there("sidebar-over"), "the page is open already");
}

fn focus(screen: &mut Screen<'_>) -> String {
  screen.settle();
  screen.focus().unwrap_or_default()
}

fn has_focus_in(screen: &mut Screen<'_>, place: &str) -> bool {
  let stop = focus(screen);
  let (stop, place) = (screen.bounds(&stop), screen.bounds(place));
  stop.x >= place.x && stop.y >= place.y && stop.y + stop.height <= place.y + place.height
}

fn tabs_to(screen: &mut Screen<'_>, id: &str) {
  for _ in 0..100 {
    if focus(screen) == id {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab never comes to `{id}`");
}

fn tabs_into(screen: &mut Screen<'_>, place: &str) {
  for _ in 0..100 {
    if has_focus_in(screen, place) {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab never comes into `{place}`");
}

fn too_narrow<'s>(stage: &'s Stage, place: &Place) -> Screen<'s> {
  let mut screen = Screen::on(stage);
  screen.resize(700, 760);
  match place {
    Place::Chat(chat) => screen.open(*chat),
    _ => screen.desk.places.go(place.clone()),
  }
  screen.settle();
  screen
}

#[test]
fn frame_leads_the_keyboard_into_what_is_laid_over_and_back() {
  let stage = Stage::drawn();
  let button = "title-bar-sidebar";
  for (place, first, second) in [
    (Place::Chat(CSV), "sidebar-new-chat", "sidebar-search"),
    (Place::Settings(Page::General), "settings-back", "settings-general"),
  ] {
    let mut screen = too_narrow(&stage, &place);
    let asked = asked_to_write(&screen);
    tabs_to(&mut screen, button);
    screen.key("Enter");
    assert_eq!(focus(&mut screen), first);
    screen.key("Tab");
    assert_eq!(focus(&mut screen), second);
    screen.key("Esc");
    assert_eq!(focus(&mut screen), button, "{place:?}");
    assert!(!screen.is_there("sidebar-over"), "{place:?}");
    assert_eq!(asked_to_write(&screen), asked, "{place:?}");
    screen.key("Enter");
    screen.settle();
    screen.desk.places.go(Place::Settings(Page::Servers));
    assert_eq!(focus(&mut screen), button, "something chosen in it, in {place:?}");
  }

  let stage = Stage::new();
  let mut screen = too_narrow(&stage, &Place::NewChat { project: None });
  tabs_to(&mut screen, button);
  screen.key("Enter");
  assert_eq!(
    focus(&mut screen),
    "sidebar-add",
    "without a project what is before it is off"
  );
}

#[test]
fn frame_gives_the_focus_back_to_whoever_used_the_mouse() {
  let stage = Stage::drawn();
  let mut screen = too_narrow(&stage, &Place::Chat(CSV));
  let asked = asked_to_write(&screen);
  screen.click("title-bar-sidebar");
  screen.settle();
  screen.key("Esc");
  screen.settle();
  assert_eq!(asked_to_write(&screen), asked, "the focus was not in it");
  screen.click("title-bar-sidebar");
  screen.settle();
  screen.click(&format!("project-{FERRY_TIMES}"));
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "message-text");
  assert!(asked_to_write(&screen) > asked);

  let mut screen = too_narrow(&stage, &Place::Settings(Page::General));
  screen.click("title-bar-sidebar");
  tabs_to(&mut screen, "settings-back");
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "title-bar-sidebar", "there is nothing to write in");
}

#[test]
fn frame_leads_the_keyboard_on_to_what_was_chosen() {
  let stage = Stage::drawn();
  let mut screen = too_narrow(&stage, &Place::Chat(CSV));
  screen.desk.side.open(CHANGES);
  screen.desk.side.put_away();
  tabs_to(&mut screen, "title-bar-panes");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"));
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "title-bar-panes");
  assert!(!screen.desk.side.is_open(&CHANGES));

  tabs_to(&mut screen, "title-bar-details");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "details-over"));
  tabs_to(&mut screen, "changes");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"));
  assert!(!screen.is_there("details-over") && screen.desk.side.is_open(&CHANGES));
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "title-bar-details", "where it all began");
  assert!(!screen.is_there("place-of-panes"));

  screen.key("Enter");
  screen.settle();
  screen.desk.dialogs.open(Dialog::Closing);
  assert_ne!(focus(&mut screen), "title-bar-details", "the dialog has it");
  screen.desk.dialogs.close_all();
  assert_eq!(focus(&mut screen), "title-bar-details");

  screen.key("Enter");
  screen.settle();
  screen.desk.dialogs.open(Dialog::Closing);
  screen.settle();
  screen.desk.places.go(Place::Chat(PARSER));
  screen.desk.dialogs.close_all();
  assert_eq!(focus(&mut screen), "message-text");
}

#[test]
fn frame_leads_whoever_opens_a_pane_in_the_details_into_it_and_back() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  for (width, stay_beside) in [(SIZE.0, true), (1340, false), (760, false)] {
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.desk.side.sidebar().set(width > 1000);
    screen.resize(width, 760);
    let asked = asked_to_write(&screen);
    for row in ["instructions", "changes", "helpers", "helper-1", "tasks", "task-2"] {
      tabs_to(&mut screen, row);
      screen.wait(TO_SEE_IT);
      screen.key("Enter");
      assert!(has_focus_in(&mut screen, "place-of-panes"), "{row} at {width}");
      assert_eq!(screen.is_there("place-of-details"), stay_beside, "{row} at {width}");
      let covers = screen.bounds("place-of-panes").x < lines(&mut screen).x + lines(&mut screen).width;
      assert_eq!(covers, width == 760, "{row} at {width}");
      screen.key("Tab");
      assert!(has_focus_in(&mut screen, "place-of-panes"), "{row} at {width}");
      screen.key("Esc");
      assert_eq!(focus(&mut screen), row, "at {width}");
      assert!(!screen.is_there("place-of-panes"), "{row} at {width}");
    }
    assert_eq!(asked_to_write(&screen), asked);
  }
}

#[test]
fn frame_closes_a_pane_beside_the_chat_only_from_within() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.resize(1340, 900);
  screen.open(CSV);
  tabs_to(&mut screen, "changes");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"));
  screen.click("message-text");
  screen.key("Esc");
  screen.settle();
  assert!(screen.desk.side.is_open(&CHANGES), "one was done with it");

  tabs_to(&mut screen, "title-bar-details");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "details-over"));
  tabs_to(&mut screen, "helpers");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"), "also from over a pane");
  screen.open(PARSER);
  screen.settle();
  screen.desk.side.open(CHANGES);
  screen.settle();
  tabs_into(&mut screen, "place-of-panes");
  screen.key("Esc");
  screen.settle();
  assert!(screen.desk.side.is_open(&CHANGES), "nobody was led into it");
}

#[test]
fn frame_leads_back_after_a_choice_in_one_of_two_tabs() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  for (row, chosen) in [("helpers", "pane-helper-1"), ("tasks", "pane-task-2")] {
    let mut screen = Screen::on(&stage);
    screen.resize(1340, 900);
    screen.open(CSV);
    let side = screen.desk.side.clone();
    side.open(CHANGES);
    tabs_to(&mut screen, "title-bar-details");
    screen.key("Enter");
    tabs_to(&mut screen, row);
    screen.key("Enter");
    tabs_to(&mut screen, chosen);
    screen.key("Enter");
    screen.key("Esc");
    assert_eq!(focus(&mut screen), "title-bar-details", "{row}");
    assert_eq!(side.opened().get_untracked().tabs.len(), 1, "{row}");
    assert!(side.is_open(&CHANGES), "{row}");
  }
}

#[test]
fn frame_leads_to_the_message_box_where_the_details_have_no_place_any_more() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  tabs_to(&mut screen, "helpers");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"));
  screen.resize(740, 760);
  screen.settle();
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "message-text");
  assert!(!side.is_open(&HELPERS));
}

#[test]
fn frame_leaves_the_focus_to_the_settings_and_leads_back_after_them() {
  let stage = Stage::with(scene::world_with(scene::csv_server_runs()));
  let entry = "settings-general";
  for has_chosen in [false, true] {
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    tabs_to(&mut screen, "tasks");
    screen.key("Enter");
    if has_chosen {
      tabs_to(&mut screen, "pane-task-2");
      screen.key("Enter");
    }
    screen.key("Ctrl+,");
    assert_eq!(focus(&mut screen), entry, "{has_chosen}");
    screen.key(BACK);
    assert_eq!(focus(&mut screen), "message-text", "{has_chosen}");
    tabs_into(&mut screen, "place-of-panes");
    screen.key("Esc");
    assert_eq!(focus(&mut screen), "tasks", "{has_chosen}");
    assert!(!screen.is_there("place-of-panes"), "{has_chosen}");
  }

  for (goes, comes_to) in [("Ctrl+,", entry), ("servers", "settings-servers")] {
    let mut screen = Screen::on(&stage);
    screen.resize(1340, 900);
    screen.open(CSV);
    screen.desk.side.open(CHANGES);
    tabs_to(&mut screen, "title-bar-details");
    screen.key("Enter");
    match goes {
      "servers" => {
        tabs_to(&mut screen, goes);
        screen.key("Enter");
      }
      _ => {
        assert!(has_focus_in(&mut screen, "details-over"));
        screen.key(goes);
      }
    }
    assert_eq!(focus(&mut screen), comes_to, "from over a pane");
  }
}

#[test]
fn frame_leads_from_the_sidebar_over_a_chat_to_where_one_is_in_the_settings() {
  let stage = Stage::drawn();
  for (has_sidebar, comes_to) in [(true, "settings-general"), (false, "title-bar-sidebar")] {
    let mut screen = Screen::on(&stage);
    screen.resize(1000, 760);
    screen.open(CSV);
    screen.desk.side.sidebar().set(has_sidebar);
    screen.desk.side.open(CHANGES);
    tabs_to(&mut screen, "title-bar-sidebar");
    screen.key("Enter");
    assert!(has_focus_in(&mut screen, "sidebar-over"));
    tabs_to(&mut screen, "sidebar-settings");
    screen.key("Enter");
    assert_eq!(focus(&mut screen), comes_to);
    assert_eq!(screen.is_there("place-of-sidebar"), has_sidebar);
  }
}

#[test]
fn frame_forgets_who_was_led_into_a_pane_that_goes_behind_the_settings() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  tabs_to(&mut screen, "changes");
  screen.key("Enter");
  assert!(has_focus_in(&mut screen, "place-of-panes"));
  screen.key("Ctrl+,");
  screen.settle();
  screen.open(PARSER);
  screen.resize(760, 760);
  screen.desk.side.open(CHANGES);
  tabs_to(&mut screen, "close-panes");
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "message-text", "that row is in another chat");
  assert!(!screen.desk.side.is_open(&CHANGES));
}

#[test]
fn frame_gives_the_focus_back_wherever_a_pane_is_open_as_well() {
  let panes = "title-bar-panes";
  let stage = Stage::drawn();
  for goes_to in [None, Some(HEIC)] {
    let mut screen = Screen::on(&stage);
    screen.resize(760, 760);
    for chat in [HEIC, CSV] {
      screen.open(chat);
      screen.desk.side.open(CHANGES);
    }
    screen.desk.side.put_away();
    tabs_to(&mut screen, panes);
    screen.key("Enter");
    assert!(has_focus_in(&mut screen, "place-of-panes"));
    match goes_to {
      Some(chat) => screen.open(chat),
      None => screen.desk.places.to_message_box(),
    }
    screen.settle();
    assert_eq!(focus(&mut screen), "message-text");
    tabs_to(&mut screen, "close-panes");
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("place-of-panes"));
    assert_eq!(focus(&mut screen), panes, "{goes_to:?}");
  }
}

#[test]
fn frame_leaves_the_focus_where_nothing_can_be_pressed() {
  let stage = Stage::drawn();
  let mut screen = too_narrow(&stage, &Place::Chat(CSV));
  loses_the_runner(&mut screen);
  tabs_to(&mut screen, "title-bar-sidebar");
  screen.key("Enter");
  assert_eq!(focus(&mut screen), "title-bar-sidebar");
  assert!(screen.is_there("sidebar-over"));
  screen.key("Esc");
  assert_eq!(focus(&mut screen), "title-bar-sidebar");
  assert!(!screen.is_there("sidebar-over"));
}

#[test]
fn frame_has_no_stop_in_lines_that_a_large_pane_covers() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let side = screen.desk.side.clone();
  let stops_in_lines = |screen: &mut Screen<'_>| {
    screen.settle();
    let lines = lines(screen);
    let mut stops = 0;
    for _ in 0..60 {
      screen.key("Tab");
      stops += usize::from(side.lines().focus_visible_within_signal().get_untracked());
    }
    assert!(lines.height > 0.0);
    stops
  };
  assert!(stops_in_lines(&mut screen) > 0);
  side.open(CHANGES);
  side.enlarge(true);
  assert_eq!(stops_in_lines(&mut screen), 0);
  side.enlarge(false);
  assert!(stops_in_lines(&mut screen) > 0);
}

#[test]
fn frame_leaves_the_sidebar_as_the_person_had_it() {
  let mut world = scene::world();
  let archived = (300..309).map(|id| {
    let mut chat = Conversation::new(id, FERRY_TIMES, &format!("Chat {id}"), id);
    chat.listed.put_away = true;
    chat
  });
  world.chats.extend(archived);
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.resize(SIZE.0, 480);
  screen.open(CSV);
  screen.click("sidebar-filter");
  screen.settle();
  screen.click("sidebar-show-archived");
  screen.settle();
  let at_the_top = screen.bounds("chat-304").y;
  screen.scroll("chat-304", 50.0);
  screen.settle();
  let stood = screen.bounds("chat-304");
  assert!(stood.y < at_the_top);
  let stands = |screen: &mut Screen<'_>, what: &str| {
    screen.settle();
    assert!(screen.is_there("sidebar-back"), "{what}: it shows the archive");
    assert_eq!(screen.bounds("chat-304"), stood, "{what}");
  };

  screen.resize(700, 480);
  screen.settle();
  assert!(!screen.is_there("sidebar-back"));
  screen.click("title-bar-sidebar");
  stands(&mut screen, "laid over the page");
  screen.key("Esc");
  screen.settle();
  screen.click("title-bar-sidebar");
  stands(&mut screen, "laid over it again");
  screen.resize(SIZE.0, 480);
  stands(&mut screen, "wide again");
  screen.desk.side.open(CHANGES);
  screen.desk.side.enlarge(true);
  screen.settle();
  assert!(!screen.is_there("sidebar-back"));
  screen.desk.side.enlarge(false);
  stands(&mut screen, "after a large pane");
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert!(!screen.is_there("sidebar-back"));
  screen.desk.places.back();
  stands(&mut screen, "after the settings");

  screen.click("sidebar-filter");
  screen.settle();
  assert!(screen.is_there("sidebar-show-chats"));
  screen.resize(700, 480);
  screen.settle();
  assert!(!screen.is_there("sidebar-show-chats"));
  screen.key("Ctrl+K");
  assert!(has_dialog(&screen, &Dialog::Search), "the menu went with the sidebar");
}

#[test]
fn frame_has_keys_for_a_new_chat_the_search_and_the_settings() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let asked = asked_to_write(&screen);
  screen.key("Ctrl+N");
  assert_eq!(now(&screen), in_ferry_times());
  assert!(asked_to_write(&screen) > asked);
  screen.open(HEIC);
  screen.key("Ctrl+K");
  screen.settle();
  assert!(has_dialog(&screen, &Dialog::Search));
  screen.key("Ctrl+N");
  screen.key("Ctrl+,");
  assert_eq!(now(&screen), Place::Chat(HEIC), "behind a dialog");
  screen.desk.dialogs.close_all();
  screen.settle();
  screen.key("Ctrl+,");
  assert_eq!(now(&screen), Place::Settings(Page::General));
  screen.desk.places.go(Place::Settings(Page::Servers));
  screen.key("Ctrl+,");
  assert_eq!(now(&screen), Place::Settings(Page::Servers), "one is there already");

  screen.open(CSV);
  loses_the_runner(&mut screen);
  for key in ["Ctrl+N", "Ctrl+K", "Ctrl+,"] {
    screen.key(key);
  }
  screen.settle();
  assert_eq!(now(&screen), Place::Chat(CSV), "without a runner");
  assert!(!has_dialog(&screen, &Dialog::Search));
}

#[test]
fn frame_has_no_chats_without_a_project() {
  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  let begins = now(&screen);
  screen.key("Ctrl+N");
  screen.key("Ctrl+K");
  screen.settle();
  assert_eq!(now(&screen), begins);
  assert!(!has_dialog(&screen, &Dialog::Search));
  screen.key("Ctrl+,");
  assert_eq!(now(&screen), Place::Settings(Page::General));
}

#[test]
fn frame_changes_its_look_at_once() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  assert!(!screen.is_light());
  stage.change(|world| world.settings.general.theme = Theme::Light);
  screen.until("it is light", |screen| screen.is_light());
}

#[test]
fn frame_keeps_its_place() {
  let info = {
    let stage = Stage::drawn();
    stage.desk().window.info()
  };
  let info = WindowInfo {
    x: 100,
    y: 50,
    resolved_width: 1200.0,
    resolved_height: 800.0,
    ..info
  };
  let small = WindowPlace {
    x: 100,
    y: 50,
    width: 1200,
    height: 800,
    is_maximized: false,
  };
  assert_eq!(size::place(&info, None), Some(small));
  let mut large = info;
  (large.x, large.y, large.is_maximized) = (-8, -8, true);
  (large.resolved_width, large.resolved_height) = (2576.0, 1408.0);
  let kept = size::place(&large, Some(small));
  assert_eq!(
    kept,
    Some(WindowPlace {
      is_maximized: true,
      ..small
    }),
    "as it is when it gets small"
  );
  let mut away = info;
  away.is_minimized = true;
  assert_eq!(size::place(&away, Some(small)), None);
  let mut full = info;
  full.is_full_screen = true;
  assert_eq!(size::place(&full, Some(small)), None);
  (away.is_minimized, away.resolved_width) = (false, 0.0);
  assert_eq!(size::place(&away, Some(small)), None);
}

#[test]
fn frame_comes_back_where_it_was() {
  let window = |x: i32| json!({ "x": x, "y": 60, "width": 1200, "height": 800, "is_maximized": true });
  let stage = Stage::drawn();
  stage.change(|world| world.remembered = Some(json!({ "sidebar": false, "window": window(40) })));
  let mut screen = Screen::on(&stage);
  assert!(!screen.is_there("place-of-sidebar"));
  assert_eq!(at(&mut screen, "page"), Some((8.0, 1528.0)));
  let place = size::last(&screen.desk).unwrap();
  assert_eq!((place.x, place.y, place.width, place.height), (40, 60, 1200, 800));
  assert!(place.is_maximized);

  let kept = screen.desk.known.remembered().window.clone();
  screen.move_to(300, 200);
  assert_eq!(kept.get_untracked(), Some(place), "nobody has put it there");
  size::restore(&screen.desk);
  screen.settle();
  assert_eq!(kept.get_untracked(), Some(place), "it is still on its way");
  screen.move_to(500, 90);
  screen.resize(1400, 900);
  let now = WindowPlace {
    x: 500,
    y: 90,
    width: 1400,
    height: 900,
    is_maximized: false,
  };
  assert_eq!(kept.get_untracked(), Some(now));
  screen.move_to(-32000, -32000);
  assert_eq!(kept.get_untracked(), Some(now), "it is on no screen there");

  stage.change(|world| world.remembered = Some(json!({ "window": window(9000) })));
  let screen = Screen::on(&stage);
  assert_eq!(size::last(&screen.desk), None, "that screen is no longer there");
}

#[test]
fn frame_dims_what_needs_the_runner() {
  let stage = Stage::drawn();
  let mut screen = Screen::of(&stage, (300, 200), |_| {
    dimmed(quiet("Rename").id("off").into(), true).into()
  });
  let middle = screen.bounds("off").center();
  screen.click_at(middle.0, middle.1, MouseButton::Left, 1);
  screen.key("Tab");
  assert_eq!(screen.focus(), None);

  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  loses_the_runner(&mut screen);
  assert!(screen.is_there("place-of-sidebar") && screen.is_there("place-of-details"));
  assert!(
    screen.shows("Last CSV row missing") && !screen.is_there("title-bar-name"),
    "it has no menu now"
  );
  for button in ["title-bar-panes", "title-bar-sidebar"] {
    screen.click(button);
    screen.settle();
  }
  assert!(
    screen.is_there("place-of-panes") && !screen.is_there("place-of-sidebar"),
    "the window itself still works"
  );
}

#[test]
fn frame_says_below_the_settings_that_the_runner_is_gone() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  for goes_to in [Place::Settings(Page::General), Place::Settings(Page::Servers)] {
    screen.desk.places.go(goes_to);
    screen.settle();
    assert_eq!(screen.bounds("line-below").height, 0.0);
  }
  loses_the_runner(&mut screen);
  let (line, page) = (screen.bounds("line-below"), screen.bounds("page"));
  assert!(line.height > 0.0 && screen.shows("Starting it again"));
  screen.picture("frame-settings-without-a-runner");
  assert_eq!(line.width, 800.0);
  assert_eq!(line.y + line.height, page.y + page.height - (12.0 - 8.0));

  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  loses_the_runner(&mut screen);
  assert!(screen.shows("Starting it again"), "also where there is no project yet");
}

#[test]
fn frame_asks_before_it_closes_what_is_at_work() {
  let stage = Stage::drawn();
  stage.chat(PARSER, |chat| scene::stands(chat, Now::Working, None));
  let mut screen = Screen::on(&stage);
  screen.click("title-bar-close");
  screen.settle();
  assert!(has_dialog(&screen, &Dialog::Closing));
}

#[test]
fn frame_waits_for_the_first_runner() {
  let stage = Stage::drawn();
  stage.reach(Reach::Fails("access is denied".to_owned()));
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert!(screen.is_there("page") && screen.is_there("place-of-sidebar"));
  for id in ["title-bar-name", "title-bar-panes", "title-bar-details"] {
    assert!(!screen.is_there(id), "{id}");
  }
  let place = now(&screen);
  for key in ["Ctrl+N", "Ctrl+K", "Ctrl+,", BACK] {
    screen.key(key);
  }
  assert_eq!(now(&screen), place);
  assert!(!has_dialog(&screen, &Dialog::Search));
  stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the chats are there", |screen| screen.shows("New chat"));
}

#[test]
fn frame_renders_no_more_than_what_changed() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let parts = ["Frame", "Middle", "TitleBar", "Chat", "Details", "Sidebar"];
  let of = |rendered: BTreeMap<&'static str, usize>| {
    let parts = parts.into_iter().filter(|part| rendered.contains_key(part));
    parts.collect::<Vec<_>>()
  };
  let rendered = screen.renders(|screen| screen.move_to(20, 30));
  assert_eq!(of(rendered), [""; 0], "the window is moved");
  let rendered = screen.renders(|screen| screen.resize(SIZE.0 - 10, SIZE.1));
  assert_eq!(of(rendered), [""; 0], "the window is a little smaller");
  let rendered = screen.renders(|screen| screen.click("title-bar-details"));
  // Without the details the changes are a line over the message box.
  assert_eq!(of(rendered), ["Middle", "TitleBar", "Chat"]);
  let rendered = screen.renders(|screen| screen.click("title-bar-sidebar"));
  assert_eq!(of(rendered), ["Middle", "TitleBar"]);
  let used = screen.desk.known.remembered().used.clone();
  assert_eq!(of(screen.renders(|_| used.set([].into()))), [""; 0]);
}

#[test]
fn frame_is_drawn_as_in_the_design() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  assert_eq!(at(&mut screen, "page"), Some((268.0, 1528.0)));

  screen.open(CSV);
  screen.settle();
  assert_eq!(at(&mut screen, "place-of-details"), Some((1228.0, 1528.0)));

  screen.click("title-bar-panes");
  screen.settle();
  assert_eq!(at(&mut screen, "place-of-panes"), Some((1128.0, 1528.0)));
  screen.resize(NARROW.0, NARROW.1);
  screen.settle();
  assert_eq!(at(&mut screen, "place-of-panes"), Some((772.0, 1172.0)));
}

#[test]
fn frame_is_drawn_with_an_archived_chat_and_with_a_question() {
  let stage = Stage::drawn();
  stage.chat(HEIC, |chat| chat.listed.put_away = true);
  let mut screen = Screen::on(&stage);
  screen.open(HEIC);
  screen.settle();
  assert!(screen.shows("archived"));

  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  assert_eq!(at(&mut screen, "place-of-panes"), Some((1128.0, 1528.0)));
}

#[test]
fn frame_is_drawn_without_projects_and_without_a_runner() {
  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(at(&mut screen, "page"), Some((268.0, 1528.0)));

  let stage = Stage::drawn();
  stage.reach(Reach::Fails("access is denied".to_owned()));
  let mut screen = Screen::on(&stage);
  screen.until("the runner is not there", |screen| screen.desk.known.is_away());
  screen.settle();
  assert_eq!(at(&mut screen, "page"), Some((268.0, 1528.0)));
}
