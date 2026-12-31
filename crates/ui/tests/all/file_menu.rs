use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, MouseButton};
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::project::Named;
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::file_menu::Names;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::message_box::{Edits, MessageBox, Press, State};
use simpleharness_ui::screen::{DELETES_WORD_AFTER, DELETES_WORD_BEFORE, REDO};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use crate::coloured::painted_in;
use crate::parts::alone;
use crate::support::Screen;

const BESIDE: f32 = 40.0;
const LONG: &str = r"E:\shared\harbour-office\timetables\2026\winter\checked-by-hand\winter-2026.csv";

#[derive(Clone)]
struct Writes {
  text: Signal<String>,
  names: Signal<Option<Names>>,
  files: Signal<Vec<&'static str>>,
  is_slow: Signal<bool>,
  edits: Signal<Option<Edits>>,
  names_files: Signal<bool>,
  state: Signal<State>,
  pressed: Arc<Mutex<Vec<Press>>>,
}

struct Agent {
  handle: Handle,
}

impl Component for Agent {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let button = self.handle.on(menu_button("Claude Code")).id("agent").mount(ctx);
    let agents = menu(&self.handle).id("agents").item(item("Codex").id("codex"));
    Row::new().child(button).child(agents)
  }
}

/// The menu comes a frame after the letter.
struct Settled(Screen);

impl Settled {
  fn write(&mut self, text: &str) {
    self.0.write(text);
    self.0.settle();
  }

  fn key(&mut self, key: &str) {
    self.0.key(key);
    self.0.settle();
  }
}

impl Deref for Settled {
  type Target = Screen;

  fn deref(&self) -> &Screen {
    &self.0
  }
}

impl DerefMut for Settled {
  fn deref_mut(&mut self) -> &mut Screen {
    &mut self.0
  }
}

fn names(letters: &str, files: &[&str]) -> Names {
  let named = files.iter().map(|path| Named {
    path: path.trim_end_matches('/').to_owned(),
    is_folder: path.ends_with('/'),
  });
  Names {
    letters: letters.into(),
    files: named.filter(|named| named.path.contains(letters)).collect(),
    is_reading: false,
  }
}

impl Writes {
  fn new(text: &str, files: &[&'static str]) -> Self {
    Self {
      text: Signal::new(text.to_owned()),
      names: Signal::new(None),
      files: Signal::new(files.to_vec()),
      is_slow: Signal::new(false),
      edits: Signal::new(None),
      names_files: Signal::new(true),
      state: Signal::new(State::Ready),
      pressed: Arc::default(),
    }
  }

  fn shown(&self, (width, height): (u32, u32)) -> Settled {
    let own = self.clone();
    let on_press = {
      let own = self.clone();
      Arc::new(move |press: Press| own.hears(press))
    };
    let agent = Arc::new(|_: &mut _| Element::component_keyed::<Agent>("agent", ()));
    let mut screen = Screen::of((width, height), move |_| {
      let message = MessageBox {
        id: "message".into(),
        text: own.text.clone(),
        hint: "Ask for a follow-up".to_owned(),
        suggestion: None,
        edits: own.edits.get(),
        pictures: Arc::default(),
        sees_no_pictures: false,
        state: own.state.get(),
        delivery: Default::default(),
        agent_works: false,
        focus: Signal::new(0),
        caret: Signal::new(None),
        names_files: own.names_files.get(),
        names: own.names.clone(),
        agent: agent.clone(),
        on_press: on_press.clone(),
      };
      let below = Column::new()
        .width(Dimension::Pct(100.0))
        .padding_horizontal(BESIDE)
        .child(Element::from(message));
      Column::new()
        .size(Dimension::Pct(100.0), Dimension::Pct(100.0))
        .child(Column::new().flex(1.0))
        .child(below)
        .into()
    });
    screen.settle();
    screen.click("message-text");
    screen.key("Ctrl+End");
    Settled(screen)
  }

  fn screen(&self) -> Settled {
    self.shown((760, 500))
  }

  fn hears(&self, press: Press) {
    let Press::LooksFor(letters) = &press else {
      return self.pressed.lock().unwrap().push(press);
    };
    self.pressed.lock().unwrap().push(press.clone());
    if letters.is_none() || !self.is_slow.get_untracked() {
      let files = self.files.get_untracked();
      set(&self.names, letters.as_ref().map(|letters| names(letters, &files)));
    }
  }

  fn looked_for(&self) -> Vec<Option<String>> {
    let pressed = std::mem::take(&mut *self.pressed.lock().unwrap());
    let looked = pressed.into_iter().map(|press| match press {
      Press::LooksFor(letters) => letters.map(|letters| letters.to_string()),
      other => panic!("{other:?}"),
    });
    looked.collect()
  }

  fn has_sent(&self) -> bool {
    let pressed = std::mem::take(&mut *self.pressed.lock().unwrap());
    pressed.contains(&Press::Send)
  }

  fn written(&self) -> String {
    self.text.get_untracked()
  }
}

fn rows(screen: &mut Screen) -> Vec<String> {
  let is_symbol = |sign| ('\u{e000}'..='\u{f8ff}').contains(&sign);
  let mut rows = Vec::new();
  while screen.is_there(&format!("message-files-{}", rows.len())) {
    let says = screen
      .text(&format!("message-files-{}", rows.len()))
      .replace(is_symbol, "");
    rows.push(says.split_whitespace().collect::<Vec<_>>().join(" "));
  }
  rows
}

fn marked(screen: &mut Screen) -> Vec<usize> {
  let is_marked = |screen: &mut Screen, at: &usize| {
    let said = screen.said(&format!("message-files-{at}"), "a11y_selected");
    said.as_deref() == Some("true")
  };
  let count = rows(screen).len();
  (0..count).filter(|at| is_marked(screen, at)).collect()
}

const FILES: [&str; 6] = [
  "src/import/csv.rs",
  "tests/csv_rows.rs",
  "tests/csv-samples/",
  "tests/csv-samples/two words.csv",
  LONG,
  "README.md",
];

#[test]
fn file_menu_stands_above_the_box_as_drawn() {
  let _alone = alone();
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("Does @csv");
  let (whole, menu) = (screen.bounds("message"), screen.bounds("message-files"));
  assert_eq!((menu.x, menu.width), (whole.x, 400.0));
  assert_eq!(menu.y + menu.height, whole.y - 8.0);
  let (first, second) = (screen.bounds("message-files-0"), screen.bounds("message-files-1"));
  assert_eq!((first.height, second.y - first.y), (28.0, 30.0));
  let found = rows(&mut screen);
  assert_eq!(
    found[..4],
    [
      "csv.rs · src/import",
      "csv_rows.rs · tests",
      "csv-samples · tests",
      "two words.csv · tests/csv-samples",
    ]
  );
  let (begins, ends) = (r"winter-2026.csv · E:\…\", r"\checked-by-hand");
  assert!(found[4].starts_with(begins) && found[4].ends_with(ends), "{}", found[4]);
  assert_eq!(screen.sticks_out_of("message-files"), [""; 0]);
  assert_eq!(marked(&mut screen), [0]);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.picture("file-menu-found");
  screen.write("x");
  assert_eq!(rows(&mut screen), [""; 0]);
  assert!(screen.shows("No file or folder found"));
  assert_eq!(screen.bounds("message-files").width, 400.0);
  screen.picture("file-menu-nothing");
}

#[test]
fn file_menu_opens_where_a_name_can_begin() {
  for (before, opens) in [
    ("", true),
    ("a ", true),
    ("a\n", true),
    ("(", true),
    ("[", true),
    ("anna", false),
    ("`", false),
  ] {
    let writes = Writes::new(before, &FILES);
    let mut screen = writes.screen();
    screen.write("@");
    assert_eq!(screen.is_there("message-files-0"), opens, "{before:?}");
    screen.write("c");
    assert_eq!(screen.is_there("message-files-0"), opens, "{before:?}");
    let looked = if opens {
      vec![Some(String::new()), Some("c".to_owned())]
    } else {
      vec![]
    };
    assert_eq!(writes.looked_for(), looked, "{before:?}");
    screen.write(" ");
    assert!(!screen.is_there("message-files-0"));
    assert_eq!(writes.looked_for(), if opens { vec![None] } else { vec![] });
  }
}

#[test]
fn file_menu_opens_only_for_what_is_typed() {
  let writes = Writes::new("See @src/import/csv.rs and @src", &FILES);
  let mut screen = writes.screen();
  for key in ["Left", "Left", "Backspace", "Ctrl+Z", "Ctrl+End", "."] {
    screen.key(key);
    assert!(!screen.is_there("message-files"), "{key}");
  }
  screen.key("Backspace");
  screen.paste(ClipboardContent::text(" @csv"));
  assert!(writes.written().ends_with("@src @csv"));
  assert_eq!(writes.looked_for(), []);
  screen.write("_");
  assert_eq!(rows(&mut screen), ["csv_rows.rs · tests"]);

  let writes = Writes::new("", &FILES);
  writes.names_files.set(false);
  let mut screen = writes.screen();
  screen.write("@csv");
  assert_eq!(writes.looked_for(), [], "there is no project");
  screen.key("Enter");
  assert!(writes.has_sent());
}

#[test]
fn file_menu_gives_the_marked_row_to_enter_tab_and_a_press() {
  for (keys, chosen) in [
    (&["Enter"][..], "@src/import/csv.rs"),
    (&["Down", "Tab"], "@tests/csv_rows.rs"),
    (&["Down", "Down", "Enter"], "@tests/csv-samples/"),
    (&["Up", "Up", "Enter"], "@\"tests/csv-samples/two words.csv\""),
    (&["click"], "@tests/csv_rows.rs"),
  ] {
    let writes = Writes::new("", &FILES);
    let mut screen = writes.screen();
    screen.write("Does @csv");
    for key in keys {
      match *key {
        "click" => screen.click("message-files-1"),
        key => screen.key(key),
      }
    }
    assert_eq!(writes.written(), format!("Does {chosen} "), "{keys:?}");
    assert!(!screen.is_there("message-files"), "{keys:?}");
    assert_eq!(screen.focus().as_deref(), Some("message-text"), "{keys:?}");
    assert!(!writes.has_sent(), "{keys:?}");
    screen.write("keep it?");
    assert_eq!(writes.written(), format!("Does {chosen} keep it?"));
    assert!(!screen.is_there("message-files"));
    screen.key("Enter");
    assert!(writes.has_sent(), "{keys:?}");
  }
}

#[test]
fn file_menu_choice_is_taken_back_at_once() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("Does @csv");
  screen.key("Enter");
  assert_eq!(writes.written(), "Does @src/import/csv.rs ");
  screen.key("Ctrl+Z");
  assert_eq!(writes.written(), "Does @csv");
  assert!(!screen.is_there("message-files"));
  screen.key(REDO);
  assert_eq!(writes.written(), "Does @src/import/csv.rs ");
}

#[test]
fn file_menu_replaces_the_whole_word_and_no_other() {
  let writes = Writes::new("Compare @csv with (it).", &FILES);
  let mut screen = writes.screen();
  for _ in 0.."sv with (it).".len() {
    screen.key("Left");
  }
  screen.write("_");
  assert_eq!(writes.written(), "Compare @c_sv with (it).");
  screen.key("Backspace");
  assert_eq!(rows(&mut screen).len(), 5, "it stays while one corrects the word");
  screen.key("Right");
  assert!(screen.is_there("message-files"), "the caret is in the word still");
  screen.key("Enter");
  assert_eq!(writes.written(), "Compare @src/import/csv.rs with (it).");
  screen.write("|");
  assert_eq!(writes.written(), "Compare @src/import/csv.rs |with (it).");
}

#[test]
fn file_menu_goes_with_a_name_that_is_deleted_as_a_word() {
  let writes = Writes::new("Compare ", &FILES);
  let mut screen = writes.screen();
  screen.write("@csv");
  assert!(screen.is_there("message-files"));
  screen.key(DELETES_WORD_BEFORE);
  assert_eq!(writes.written(), "Compare ");
  assert!(!screen.is_there("message-files"));
  assert_eq!(writes.looked_for(), [Some("csv".to_owned()), None]);
  screen.key("Ctrl+Z");
  assert_eq!(writes.written(), "Compare @csv");
  assert!(!screen.is_there("message-files"), "nothing was typed");

  let writes = Writes::new("Compare @src/import/csv.rs with it", &FILES);
  let mut screen = writes.screen();
  for (key, written) in [
    (DELETES_WORD_BEFORE, "Compare @src/import/csv.rs with "),
    (DELETES_WORD_BEFORE, "Compare @src/import/csv.rs "),
    (DELETES_WORD_BEFORE, "Compare "),
    ("Ctrl+Z", "Compare @src/import/csv.rs "),
    ("Ctrl+Home", "Compare @src/import/csv.rs "),
    (DELETES_WORD_AFTER, "@src/import/csv.rs "),
    (DELETES_WORD_AFTER, ""),
  ] {
    screen.key(key);
    assert_eq!(writes.written(), written, "{key}");
    assert!(!screen.is_there("message-files"), "{key}");
  }
  assert_eq!(writes.looked_for(), []);
}

#[test]
fn file_menu_goes_on_with_what_is_left_of_a_name_after_its_end_is_deleted() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("@csv");
  screen.key("Left");
  assert_eq!(rows(&mut screen).len(), 5);
  screen.key(DELETES_WORD_AFTER);
  assert_eq!(writes.written(), "@cs");
  assert!(screen.is_there("message-files"));
  assert_eq!(writes.looked_for(), [Some("csv".to_owned()), Some("cs".to_owned())]);
  screen.key("Enter");
  assert_eq!(writes.written(), "@src/import/csv.rs ");
}

#[test]
fn file_menu_closes_with_esc_until_the_next_sign() {
  let writes = Writes::new("", &FILES);
  writes.edits.set(Some(Edits::Earlier));
  let mut screen = writes.screen();
  screen.write("@c");
  assert!(screen.is_there("message-files"));
  screen.key("Escape");
  assert!(!screen.is_there("message-files"));
  assert_eq!(
    writes.looked_for(),
    [Some("c".to_owned()), None],
    "nor does it end the editing"
  );
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.write("sv");
  assert!(!screen.is_there("message-files"));
  screen.write(" @csv");
  assert!(screen.is_there("message-files"));
  screen.key("Escape");
  screen.key("Escape");
  assert!(writes.pressed.lock().unwrap().contains(&Press::StopsEditing));

  writes.is_slow.set(true);
  writes.pressed.lock().unwrap().clear();
  screen.write(" @csv");
  screen.key("Escape");
  let looked = [Press::LooksFor(Some("csv".into())), Press::LooksFor(None)];
  let ended = [&looked[..], &[Press::StopsEditing]].concat();
  assert_eq!(*writes.pressed.lock().unwrap(), ended, "nothing was to be seen yet");
  set(&writes.names, Some(names("csv", &FILES)));
  screen.settle();
  assert!(!screen.is_there("message-files"));
}

#[test]
fn file_menu_closes_for_a_press_beside_it_and_where_the_caret_leaves() {
  let writes = Writes::new("First ", &FILES);
  let mut screen = writes.screen();
  screen.write("@csv");
  screen.key("Home");
  screen.settle();
  assert!(!screen.is_there("message-files"));
  screen.key("End");
  screen.settle();
  assert!(!screen.is_there("message-files"), "nothing was typed");
  screen.write("_");
  assert!(screen.is_there("message-files"));
  screen.click_at(20.0, 20.0, MouseButton::Left, 1);
  assert!(!screen.is_there("message-files"));
  assert_eq!(writes.looked_for().last(), Some(&None));

  screen.click("message-text");
  screen.key("End");
  screen.key("Backspace");
  screen.write("_");
  screen.key("Shift+Left");
  screen.settle();
  assert!(!screen.is_there("message-files"), "part of it is selected");
  screen.key("Enter");
  assert!(writes.has_sent());
}

#[test]
fn file_menu_does_not_send_where_nothing_was_found() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("Ask @anna");
  assert!(screen.shows("No file or folder found"));
  screen.key("Enter");
  assert!(!screen.is_there("message-files") && !writes.has_sent());
  assert_eq!(writes.written(), "Ask @anna");
  screen.key("Enter");
  assert!(writes.has_sent());
}

#[test]
fn file_menu_waits_with_enter_for_the_answer_to_the_last_letters() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("@c");
  writes.is_slow.set(true);
  screen.write("sv_");
  assert_eq!(
    rows(&mut screen)[0],
    "csv.rs · src/import",
    "what was found before stays there"
  );
  screen.key("Enter");
  assert_eq!(writes.written(), "@csv_");
  set(&writes.names, Some(names("csv", &FILES)));
  screen.settle();
  assert_eq!(writes.written(), "@csv_", "an answer to other letters");
  set(&writes.names, Some(names("csv_", &FILES)));
  assert_eq!(writes.written(), "@csv_", "the thread of the answer writes nothing");
  screen.settle();
  assert_eq!(writes.written(), "@tests/csv_rows.rs ");
  assert!(!writes.has_sent() && !screen.is_there("message-files"));
}

#[test]
fn file_menu_shows_nothing_while_nothing_was_read() {
  let writes = Writes::new("", &FILES);
  writes.is_slow.set(true);
  let mut screen = writes.screen();
  screen.write("@csv");
  assert!(!screen.is_there("message-files"));
  let reading = |files: &[&str]| Names {
    is_reading: true,
    ..names("csv", files)
  };
  set(&writes.names, Some(reading(&[])));
  screen.settle();
  assert!(!screen.is_there("message-files"), "more can come");
  set(&writes.names, Some(reading(&["tests/csv_rows.rs", "a/csv.md"])));
  screen.settle();
  assert_eq!(rows(&mut screen).len(), 2);
  screen.key("Down");
  set(
    &writes.names,
    Some(reading(&["src/csv.rs", "tests/csv_rows.rs", "a/csv.md"])),
  );
  screen.settle();
  assert_eq!(marked(&mut screen), [2], "the marked file stays marked");
  screen.write(".");
  set(&writes.names, Some(names("csv.", &["src/csv.rs", "a/csv.md"])));
  screen.settle();
  assert_eq!(marked(&mut screen), [0], "with other letters the best is");
  writes.text.set(String::new());
  screen.settle();
  assert!(!screen.is_there("message-files"), "the box was emptied");
  set(&writes.names, Some(names("csv.", &FILES)));
  screen.settle();
  assert!(!screen.is_there("message-files"), "an answer that comes too late");
}

#[test]
fn file_menu_leaves_alone_what_was_opened_before_its_answer() {
  let still_reading = Names {
    is_reading: true,
    ..names("csv", &FILES)
  };
  for answer in [still_reading, names("csv", &FILES), names("csv", &[])] {
    let writes = Writes::new("", &FILES);
    writes.is_slow.set(true);
    let mut screen = writes.screen();
    screen.write("@csv");
    screen.click("agent");
    screen.settle();
    assert_eq!(
      writes.looked_for(),
      [Some("csv".to_owned()), None],
      "nobody looks any more"
    );
    set(&writes.names, Some(answer.clone()));
    screen.settle();
    assert!(
      screen.is_there("agents") && !screen.is_there("message-files"),
      "{answer:?}"
    );

    let writes = Writes::new("", &FILES);
    writes.is_slow.set(true);
    let mut screen = writes.screen();
    screen.write("@csv");
    screen.before_the_next_frame(|screen| {
      screen.click("agent");
      set(&writes.names, Some(answer.clone()));
      screen.hover_at(1.0, 1.0);
    });
    screen.settle();
    assert!(
      screen.is_there("agents") && !screen.is_there("message-files"),
      "before the other menu is drawn: {answer:?}"
    );
    assert_eq!(writes.looked_for().last(), Some(&None));
  }
}

#[test]
fn file_menu_closes_where_the_box_loses_the_focus() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("@csv");
  assert!(screen.is_there("message-files"));
  screen.key("Shift+Tab");
  assert_ne!(screen.focus().as_deref(), Some("message-text"));
  assert!(!screen.is_there("message-files"));
  assert_eq!(writes.looked_for(), [Some("csv".to_owned()), None]);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  assert!(!screen.is_there("message-files"), "nothing was typed");
  screen.write("_");
  assert_eq!(rows(&mut screen), ["csv_rows.rs · tests"]);
}

#[test]
fn file_menu_stays_for_a_press_in_it_that_is_on_no_row() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("@csv");
  let menu = screen.bounds("message-files");
  screen.click_at(menu.x + 2.0, menu.y + 2.0, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(rows(&mut screen).len(), 5);
  screen.write("x");
  let menu = screen.bounds("message-files");
  screen.click_at(
    menu.x + menu.width / 2.0,
    menu.y + menu.height / 2.0,
    MouseButton::Left,
    1,
  );
  screen.settle();
  assert!(screen.shows("No file or folder found"));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn file_menu_does_not_open_over_a_message_that_is_on_its_way() {
  let writes = Writes::new("", &FILES);
  writes.is_slow.set(true);
  let mut screen = writes.screen();
  screen.write("@csv");
  screen.key("Enter");
  assert!(writes.has_sent());
  writes.state.set(State::OnItsWay);
  screen.settle();
  set(&writes.names, Some(names("csv", &FILES)));
  screen.settle();
  assert!(!screen.is_there("message-files"));
  assert_eq!(writes.looked_for(), [None]);
  writes.state.set(State::Ready);
  screen.settle();
  assert!(!screen.is_there("message-files"), "it was refused");
}

#[test]
fn file_menu_scrolls_where_there_is_little_room() {
  let many: Vec<&str> = vec!["a/c1", "a/c2", "a/c3", "a/c4", "a/c5", "a/c6", "a/c7", "a/c8"];
  let writes = Writes::new("one\ntwo\nthree\nfour\n", &many);
  let mut screen = writes.shown((420, 300));
  screen.write("@");
  let (menu, whole) = (screen.bounds("message-files"), screen.bounds("message"));
  assert!(
    menu.y >= 0.0 && menu.y + menu.height <= whole.y,
    "{menu:?} above {whole:?}"
  );
  assert!(screen.in_view("message-files-0") && !screen.in_view("message-files-7"));
  screen.key("Up");
  assert!(screen.in_view("message-files-7"));
  screen.key("Enter");
  assert!(writes.written().ends_with("@a/c8 "), "{}", writes.written());
}

#[test]
fn file_menu_renders_nothing_of_the_box_for_a_letter() {
  let writes = Writes::new("", &FILES);
  let mut screen = writes.screen();
  screen.write("a @c");
  let renders = screen.renders(|screen| screen.write("s"));
  assert_eq!(renders.get("Whole"), None, "{renders:?}");
}

#[test]
fn message_box_shows_names_in_blue() {
  let _alone = alone();
  for (text, blue) in [
    ("Test it in @tests/csv_rows.rs well", "@tests/csv_rows.rs"),
    ("Ask @anna or anna@ferry.example", ""),
    ("Read @\"two words.csv\" and @src/", "@\"twowords.csv\"@src/"),
  ] {
    let writes = Writes::new(text, &FILES);
    let mut screen = writes.screen();
    screen.hold_still();
    assert_eq!(painted_in(&screen, Shade::Link), blue.len(), "{text}");
  }
  let mut screen = Writes::new("Test it in @tests/csv_rows.rs", &FILES).screen();
  screen.picture("message-box-names");
}
