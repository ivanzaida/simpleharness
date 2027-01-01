use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::{Event, Pace, begin_on};
use simpleharness_core::hands::{
  Act, Action, Aim, Allowed, App, Button, Call, Did, Done, Handle, Look, Mark, Point, Program, Runner, Seen, Since,
  Stop, Target, Trouble, Wanted, Way, Why, Window, Wish, World,
};
use simpleharness_core::question::Who;
use simpleharness_link::on_screen::Act as Told;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::UI::Accessibility::{
  IUIAutomationElement, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_NamePropertyId,
};
use windows::Win32::UI::Controls::{DTM_GETSYSTEMTIME, DTM_SETFORMATW, DTM_SETSYSTEMTIME, EM_SETPASSWORDCHAR};
use windows::Win32::UI::HiDpi::{
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetDoubleClickTime, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_S, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
  CB_ADDSTRING, CB_GETCOUNT, CB_GETCURSEL, CB_GETEDITSEL, CB_MSGMAX, CB_SETCURSEL, CBN_SELCHANGE, GetDesktopWindow,
  GetForegroundWindow, IsIconic, SW_SHOWMINNOACTIVE, ShowWindow, WM_CHAR, WM_COMMAND,
};
use windows::core::{BSTR, w};

use crate::support::windows::{HEIGHT, Listening, MadeUp, WIDTH, button};
use desk::MadeUpDesk;
use made::{Made, compile};
use own::{Child, Own, ask, ask_with, automation, element, middle, place, text};

mod behind;
mod came_out;
mod desk;
mod layout;
mod live;
mod made;
mod own;
mod reads;
mod told;

const MINUTE: Duration = Duration::from_secs(60);
const A_WHILE: Duration = Duration::from_secs(3);
const PACE: Pace = Pace {
  person_pauses: Duration::from_millis(100),
  person_may_take: Duration::from_millis(400),
  app_shows_window: Duration::from_secs(20),
  window_shows_action: Duration::from_secs(2),
};
const THEIR_POINT: Point = Point { x: 11, y: 12 };

/// A real one, for the hands ask Windows whether it is still there.
fn persons() -> Handle {
  // SAFETY: it only asks.
  unsafe { GetDesktopWindow() }.into()
}

struct Room {
  world: MadeUp,
  app: App,
  window: Window,
  listening: Rc<Listening>,
  call: Call,
  desk: MadeUpDesk,
}

impl Room {
  fn new(handle: Handle) -> Self {
    // SAFETY: it only sets how this thread counts, as our program does for all of its own.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    automation();
    let world = MadeUp::new();
    let app = world.app("Notes");
    let window = Window {
      handle,
      app: app.clone(),
      title: "Secret plans".into(),
      place: place(handle),
      scale: 1.0,
      minimized: false,
    };
    world.has_window(window.clone(), [button("focus")]);
    let listening = Rc::new(Listening::default());
    let desk = MadeUpDesk::new(persons());
    desk.person_moves_to(THEIR_POINT);
    let (looks, drawn, area) = (desk.clone(), Cell::new(None), window.place);
    world.is_drawn(&window, move || {
      let Point { x, y } = looks.is_at();
      let is_over = (area.x..area.x + area.width).contains(&x) && (area.y..area.y + area.height).contains(&y);
      let lights_up = is_over.then(|| ((x - area.x) / WIDTH, (y - area.y) / HEIGHT));
      let now = (looks.is_in_front() == Some(handle), lights_up);
      // An app comes to it only some time later.
      format!("{:?}", drawn.replace(Some(now)).unwrap_or(now))
    });
    Self {
      call: listening.call(MINUTE),
      world,
      app,
      window,
      listening,
      desk,
    }
  }

  fn hand(&self) -> Box<dyn Act> {
    self.desk.begins_anew();
    begin_on(&self.call, Box::new(self.desk.clone()), PACE).unwrap()
  }

  fn act(&self, action: Action) -> Result<Done, Trouble> {
    self.act_with(&mut *self.hand(), action)
  }

  fn act_with(&self, hand: &mut dyn Act, action: Action) -> Result<Done, Trouble> {
    hand.act(&mut *self.world.look().unwrap(), &self.window, &action)
  }

  fn is_told_all(&self) {
    let mut look = self.world.look().unwrap();
    look.look(&self.window, &Wanted::default()).unwrap();
  }

  fn aims(&self, aim: Aim) -> Target {
    thread_local!(static COUNTED: RefCell<u32> = const { RefCell::new(1000) });
    let number = COUNTED.with_borrow_mut(|counted| {
      *counted += 1;
      *counted
    });
    self.world.aims(number, aim);
    Target::Control(number)
  }

  fn at(&self, child: Handle) -> Target {
    self.aims(own::aim(self.window.handle, None, middle(child)))
  }

  fn control(&self, child: Handle) -> Target {
    self.aims(own::aim(self.window.handle, Some(element(child)), middle(child)))
  }

  fn out_of_sight(&self, child: Handle) -> Target {
    self.aims(Aim {
      is_in_sight: false,
      ..own::aim(self.window.handle, Some(element(child)), middle(child))
    })
  }

  fn did(&self) -> Vec<Did> {
    self.listening.did.borrow().clone()
  }
}

fn click(target: Target) -> Action {
  Action::Click {
    target,
    button: Button::Left,
    times: 1,
    keys: String::new(),
  }
}

fn set(target: Target, value: &str) -> Action {
  Action::Set {
    target,
    value: value.into(),
  }
}

fn scroll(target: Target, down: i32) -> Action {
  Action::Scroll { target, down, right: 0 }
}

fn key(said: &str) -> Action {
  Action::Key(said.into())
}

fn write(text: &str) -> Action {
  Action::Type(text.into())
}

fn done(way: Way, arrived: bool) -> Result<Done, Trouble> {
  Ok(Done { way, arrived })
}

#[track_caller]
fn why(refused: Result<Done, Trouble>) -> String {
  match refused {
    Err(Trouble::Refused(why)) => why,
    other => panic!("it was not refused: {other:?}"),
  }
}

fn child(name: &'static str, class: windows::core::PCWSTR, style: u32, row: i32) -> Child {
  Child {
    name,
    class,
    style,
    at: (0, row * 70, 300, 60),
  }
}

/// With a bar to scroll. Without one the wheel does nothing.
const MULTILINE: u32 = 0x0020_0044;

#[test]
fn hands_write_into_the_fields_of_windows_without_the_mouse_and_keyboard() {
  let own = Own::new(vec![
    child("line", w!("EDIT"), 0x80, 0),
    child("lines", w!("EDIT"), MULTILINE, 1),
    child("rich", w!("RICHEDIT50W"), MULTILINE, 2),
    child("old", w!("RICHEDIT20W"), MULTILINE, 3),
  ]);
  let room = Room::new(own.handle);
  let handles = ["line", "lines", "rich", "old"].map(|name| own.child(name));
  room.world.watch(&room.window, move || handles.map(text).join("/"));
  let message = done(Way::Message, true);

  // A click into a field gives it the focus, also while the window is behind others.
  for (name, written) in [
    ("line", "aé😀 c"),
    ("lines", "one\r\ntwo\tx"),
    ("rich", "one\r\ntwo\tx"),
    ("old", "one\r\ntwo\tx"),
  ] {
    let field = own.child(name);
    room.act(click(room.at(field))).unwrap();
    assert_eq!(room.act(write(&written.replace("\r\n", "\n"))), message, "{name}");
    assert_eq!(text(field), written);
    assert_eq!(room.act(key("left")).unwrap().way, Way::Message);
    assert_eq!(room.act(key("backspace")), message, "{name}");
    assert_eq!(text(field).chars().count(), written.chars().count() - 1);
  }
  let selected = |field| {
    let both = ask(field, 0xB0, 0, 0);
    (both & 0xffff, both >> 16)
  };
  let (line, lines) = (own.child("line"), own.child("lines"));
  ask_with(line, 0xC, 0, "hello");
  let twice = Action::Click {
    target: room.aims(own::aim(own.handle, None, near(line, 6))),
    button: Button::Left,
    times: 2,
    keys: String::new(),
  };
  room.act(twice).unwrap();
  assert_eq!(selected(line), (0, 5));
  ask_with(lines, 0xC, 0, "hello");
  let end = |x| room.aims(own::aim(own.handle, None, near(lines, x)));
  let (from, to) = (end(2), end(250));
  assert_eq!(room.act(Action::Drag { from, to }).unwrap().way, Way::Message);
  assert_eq!(selected(lines), (0, 5));

  let long: Vec<String> = (0..60).map(|line| line.to_string()).collect();
  for field in [lines, own.child("rich"), own.child("old")] {
    assert_eq!(room.act(set(room.control(field), "one\ntwo")), message);
    assert_eq!(text(field), "one\r\ntwo");
    ask_with(field, 0xC, 0, &long.join("\r\n"));
    assert_eq!(room.act(scroll(room.at(field), 2)).unwrap().way, Way::Message);
    assert!(ask(field, 0xCE, 0, 0) > 2, "it did not scroll");
  }
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty());
  assert!(room.listening.asked.borrow().is_empty());
}

fn near(window: Handle, x: i32) -> Point {
  let place = place(window);
  Point {
    x: place.x + x,
    y: place.y + 8,
  }
}

#[test]
fn hands_use_the_other_controls_of_windows_without_the_mouse_and_keyboard() {
  let own = Own::new(vec![
    child("check", w!("BUTTON"), 0x3, 0),
    child("list", w!("LISTBOX"), 0x0020_0001, 1),
    child("combo", w!("COMBOBOX"), 0x3, 2),
    child("track", w!("msctls_trackbar32"), 0, 3),
    child("date", w!("SysDateTimePick32"), 0, 4),
    child("rows", w!("SysListView32"), 0x3, 5),
    child("tree", w!("SysTreeView32"), 0, 6),
    child("tabs", w!("SysTabControl32"), 0, 7),
  ]);
  let [check, list, combo, track, date, rows, tree, tabs] =
    ["check", "list", "combo", "track", "date", "rows", "tree", "tabs"].map(|name| own.child(name));
  for item in 0..40 {
    let name = format!("item {item}");
    ask_with(list, 0x180, 0, &name);
    ask_with(combo, 0x143, 0, &name);
    own::insert_row(rows, &name);
    own::insert_branch(tree, &name);
    if item < 3 {
      own::insert_tab(tabs, item, &name);
    }
  }
  let states = move || {
    [
      ask(check, 0xF0, 0, 0),
      ask(list, 0x188, 0, 0),
      ask(list, 0x18E, 0, 0),
      ask(combo, 0x147, 0, 0),
      ask(combo, 0x157, 0, 0),
      ask(track, 0x400, 0, 0),
      ask(rows, 0x100C, usize::MAX, 2),
      ask(rows, 0x1027, 0, 0),
      ask(tree, 0x110A, 9, 0),
      ask(tree, 0x110A, 5, 0),
      ask(tabs, 0x130B, 0, 0),
    ]
  };
  let room = Room::new(own.handle);
  room
    .world
    .watch(&room.window, move || format!("{:?}{}", states(), text(date)));
  #[track_caller]
  fn did_it(room: &Room, action: Action, states: impl Fn() -> [isize; 11]) {
    let before = states();
    let went = room.act(action);
    assert_eq!(went, done(Way::Message, true), "{before:?} {:?}", states());
  }
  let at = |window, x| room.aims(own::aim(own.handle, None, near(window, x)));

  did_it(&room, click(at(check, 6)), states);
  assert_eq!(states()[0], 1);
  did_it(&room, key("space"), states);
  assert_eq!(states()[0], 0);
  did_it(&room, click(at(list, 6)), states);
  did_it(&room, key("down"), states);
  assert_eq!(states()[1], 1);
  did_it(&room, scroll(at(list, 6), 2), states);
  assert!(states()[2] > 1);
  did_it(&room, click(at(combo, 6)), states);
  did_it(&room, key("down"), states);
  did_it(&room, key("enter"), states);
  assert_eq!(states()[3..5], [0, 0]);
  did_it(&room, scroll(at(combo, 6), 1), states);
  assert_eq!(states()[3], 1);
  let (from, to) = (at(track, 14), at(track, 150));
  did_it(&room, Action::Drag { from, to }, states);
  let dragged = states()[5];
  assert!((20..80).contains(&dragged), "{dragged}");
  did_it(&room, key("right"), states);
  assert_eq!(states()[5], dragged + 1);
  let before = text(date);
  // It shows that it has the focus, and nothing else.
  assert_eq!(room.act(click(at(date, 8))).unwrap().way, Way::Message);
  did_it(&room, key("up"), states);
  assert_ne!(text(date), before);
  set_dates(&room, date);
  did_it(&room, click(at(rows, 8)), states);
  did_it(&room, key("down"), states);
  assert_eq!(states()[6], 1);
  did_it(&room, scroll(at(rows, 8), 3), states);
  assert!(states()[7] > 0);
  // Half a second after a key it goes back to what is chosen, so the wheel comes first.
  let first = states()[9];
  did_it(&room, scroll(at(tree, 8), 3), states);
  assert_ne!(states()[9], first);
  did_it(&room, click(at(tree, 8)), states);
  let branch = states()[8];
  did_it(&room, key("down"), states);
  assert_ne!(states()[8], branch);
  did_it(&room, click(at(tabs, 70)), states);
  assert_eq!(states()[10], 1);
  // Only the second click gives it the focus.
  room.act(click(at(tabs, 70))).unwrap();
  did_it(&room, key("right"), states);
  assert_eq!(states()[10], 2);

  // The list that has dropped down is a window of its own.
  ask(combo, 0x14F, 1, 0);
  let dropped = own::dropped(combo);
  let third = room.aims(own::aim(dropped, None, near(dropped, 10)));
  did_it(&room, click(third), states);
  assert_eq!(states()[4], 0);
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty());
}

fn set_dates(room: &Room, date: Handle) {
  // Only this test owns both ends of a message that takes a SYSTEMTIME pointer.
  let start = |format: &str, month| {
    ask_with(date, DTM_SETFORMATW, 0, format);
    let time = SYSTEMTIME {
      wYear: 2030,
      wMonth: month,
      wDay: 5,
      ..Default::default()
    };
    assert_ne!(ask(date, DTM_SETSYSTEMTIME, 0, &raw const time as isize), 0);
  };
  let native_date = || {
    let mut time = SYSTEMTIME::default();
    assert_eq!(ask(date, DTM_GETSYSTEMTIME, 0, &raw mut time as isize), 0);
    format!("{:04}-{:02}-{:02}", time.wYear, time.wMonth, time.wDay)
  };
  let enter = |value| room.act(set(room.control(date), value));
  start("yyyy-dd-MM", 4);
  assert_eq!(text(date), "2030-05-04");
  for value in ["2030-07-10", "2030-05-04"] {
    assert!(why(enter(value)).contains("month"));
    assert_eq!(native_date(), "2030-04-05");
  }
  assert!(why(enter("2031-07-21")).contains("changed in part"));
  let after = native_date();
  assert!(after.starts_with("2030-") && after.ends_with("-05"), "{after}");
  start("MM/dd/yyyy", 4);
  assert!(why(enter("2031-07-21")).contains("YYYY-MM-DD"));
  assert_eq!(native_date(), "2030-04-05");
  start("yyyy-MM-dd", 2);
  assert!(why(enter("2031-07-31")).contains("month"));
  assert_eq!(native_date(), "2030-02-05");
  start("yyyy-MM-dd", 4);
  for value in ["2032-02-29", "2033-01-31", "2033-04-30", "2033-04-30"] {
    assert_eq!(enter(value), done(Way::Message, true));
    assert_eq!(native_date(), value);
    assert_eq!(text(date), value);
  }
  for invalid in ["2033-02-29", "03/04/2033", "2033-01-01 00:00"] {
    assert!(why(enter(invalid)).contains("YYYY-MM-DD"));
    assert_eq!(native_date(), "2033-04-30");
  }
  assert_eq!(enter("2030-07-10"), done(Way::Message, true));
  assert_eq!(native_date(), "2030-07-10");
  assert_eq!(enter("2030-07-07"), done(Way::Message, true));
  assert_eq!(native_date(), "2030-07-07");
}

#[test]
fn hands_find_a_place_in_a_window_that_does_not_know_the_scale_of_the_screen() {
  let own = Own::that_counts(
    DPI_AWARENESS_CONTEXT_UNAWARE,
    vec![
      child("first", w!("BUTTON"), 0x3, 1),
      child("second", w!("BUTTON"), 0x3, 5),
    ],
  );
  let room = Room::new(own.handle);
  let second = own.child("second");
  room
    .world
    .watch(&room.window, move || ask(second, 0xF0, 0, 0).to_string());
  assert_eq!(room.act(click(room.at(second))), done(Way::Message, true));
  assert_eq!((ask(own.child("first"), 0xF0, 0, 0), ask(second, 0xF0, 0, 0)), (0, 1));
}

#[test]
fn hands_press_and_set_what_a_control_offers() {
  let made = Rc::new(Made::forms());
  let room = Room::new(made.handles["form"]);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let at = |name: &str| room.control(made.handles[name]);
  let control = done(Way::Control, true);

  // A button is pressed by its own message, also while something covers it.
  room.desk.covers(persons());
  let message = done(Way::Message, true);
  assert_eq!(room.act(Action::Press(at("button"))), message);
  made.says("clicked");
  assert_eq!(room.act(Action::Press(at("check"))), message);
  made.says("check=True");
  for (name, value, by, said) in [
    ("field", "report.txt", &message, "field=report.txt"),
    ("text", "one\ntwo", &message, "text=one|two"),
    ("combo", "Blue", &message, "combo=Blue"),
    ("list", "item 25", &message, "list=25"),
    ("many", "line 7", &message, "many=line 7"),
    ("slider", "7", &message, "slider=7"),
    ("rows", "row 20", &control, "rows=row 20"),
    ("tree", "Oak", &control, "tree=Oak"),
  ] {
    assert_eq!(room.act(set(at(name), value)), *by, "{name}");
    made.says(said);
  }
  let others = why(room.act(set(at("combo"), "Pink")));
  assert!(others.contains("Red, Green, Blue"), "{others}");
  assert!(why(room.act(set(at("many"), "same"))).contains("Several things"));
  assert!(why(room.act(set(at("slider"), "70"))).contains("from 0 to 10"));
  assert!(why(room.act(set(at("slider"), "far"))).contains("a number"));
  assert!(why(room.act(set(at("slider"), "nan"))).contains("from 0 to 10"));

  assert!(why(room.act(set(at("button"), "x"))).contains("cannot be set"));
  assert!(why(room.act(Action::Press(at("off")))).contains("switched off"));
  assert!(why(room.act(click(at("off")))).contains("switched off"));
  let word = at("word");
  for action in [set(word, "secret"), Action::Press(word), click(word)] {
    assert!(why(room.act(action)).contains("password"));
  }
  let nothing = why(room.act(Action::Press(room.at(made.handles["button"]))));
  assert!(nothing.contains("Use `click`"), "{nothing}");
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty());
  assert!(
    room.did().iter().all(|did| !did.what.contains("report")),
    "{:?}",
    room.did()
  );
}

#[test]
fn hands_press_what_stands_in_a_control_so_that_the_program_hears_of_it() {
  let made = Rc::new(Made::forms());
  let room = Room::new(made.handles["form"]);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let press = |inside: &str, name: &str| {
    // SAFETY: only calls of COM.
    let (found, place) = unsafe {
      let named = automation().CreatePropertyCondition(UIA_NamePropertyId, &BSTR::from(name).into());
      let found = element(made.handles[inside])
        .FindAll(TreeScope_Descendants, &named.unwrap())
        .unwrap();
      // The page of a tab has its name as well, and is a window.
      let mut found = (0..found.Length().unwrap()).map(|at| found.GetElement(at).unwrap());
      let found = found
        .find(|found| found.CurrentNativeWindowHandle().unwrap().is_invalid())
        .unwrap();
      let place = found.CurrentBoundingRectangle().unwrap();
      (found, place)
    };
    let point = Point {
      x: (place.left + place.right) / 2,
      y: (place.top + place.bottom) / 2,
    };
    room.act(Action::Press(room.aims(own::aim(
      room.window.handle,
      Some(found),
      point,
    ))))
  };
  let (message, control) = (done(Way::Message, true), done(Way::Control, true));
  for (inside, name, by, said) in [
    ("list", "item 1", &message, "list=1"),
    // Far below what can be seen.
    ("list", "item 24", &message, "list=24"),
    ("tabs", "Second", &message, "tabs=Second"),
    ("rows", "row 25", &control, "rows=row 25"),
    ("tree", "Oak", &control, "tree=Oak"),
    ("tools", "Run", &message, "ran"),
  ] {
    assert_eq!(press(inside, name), *by, "{name}");
    made.says(said);
  }
  assert_eq!(press("tools", "Ask"), message);
  // While it is open the app still says what it has.
  // SAFETY: only a call of COM.
  let name = unsafe { element(made.handles["field"]).CurrentName() };
  assert_eq!(name.unwrap().to_string(), "field");
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty());
}

#[test]
fn hands_go_on_when_a_press_opens_a_dialog_that_waits() {
  let made = Rc::new(Made::forms());
  let mut room = Room::new(made.handles["form"]);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let opens = room.control(made.handles["opens"]);
  let began = Instant::now();
  assert_eq!(room.act(Action::Press(opens)), done(Way::Message, true));
  assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());

  let field = room.control(made.handles["field"]);
  for action in [Action::Press(opens), click(field), write("x"), set(field, "x")] {
    assert!(why(room.act(action)).contains("dialog"));
  }
  let said = made.said();
  let dialog = said.iter().find_map(|line| line.strip_prefix("dialog ")).unwrap();
  let handles: Vec<_> = dialog
    .split(' ')
    .map(|handle| Handle(handle.parse().unwrap()))
    .collect();
  let [dialog, closes] = handles[..] else {
    panic!("{handles:?}");
  };
  room.window = Window {
    handle: dialog,
    place: place(dialog),
    ..room.window
  };
  room.world.has_window(room.window.clone(), [button("focus")]);
  assert_eq!(room.act(Action::Press(room.control(closes))), done(Way::Message, true));
  made.says("dialog closed");
  assert_eq!(room.act(key("enter")), Err(Trouble::Closed));
}

#[test]
fn hands_use_winforms_by_messages_unless_something_covers_the_place() {
  let made = Rc::new(Made::forms());
  let room = Room::new(made.handles["form"]);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let at = |name: &str| room.at(made.handles[name]);
  let message = done(Way::Message, true);

  assert_eq!(room.act(click(at("button"))), message);
  made.says("clicked");
  assert_eq!(room.act(click(at("panel"))), message);
  made.says("panel Left 100,30");
  made.says("panel clicked");
  let right = Action::Click {
    target: at("panel"),
    button: Button::Right,
    times: 1,
    keys: String::new(),
  };
  assert_eq!(room.act(right), message);
  made.says("panel Right 100,30");
  assert_eq!(room.act(scroll(at("panel"), -1)), message);
  made.says("panel wheel 120 100,30");
  // The app says nothing of a click into a field, so it is not known whether it arrived.
  assert_eq!(room.act(click(at("field"))), done(Way::Message, false));
  assert_eq!(room.act(write("ab")), message);
  made.says("field=ab");
  // The field for the password comes third.
  let into_word = why(room.act(write("c\td\tsecret")));
  assert!(
    into_word.contains("password") && into_word.contains("4 of the 10 signs"),
    "{into_word}"
  );
  assert!(!made.said().contains(&"word changed".into()));
  assert!(why(room.act(key("x"))).contains("password"));
  assert!(room.desk.sent().is_empty());

  // It would drop the click, and nobody would know.
  room.desk.covers(persons());
  let covered = why(room.act(click(at("button"))));
  assert!(covered.contains("another app"), "{covered}");
  assert_eq!(room.desk.brought(), [room.window.handle, persons()]);
  assert_eq!(room.act(click(at("list"))), Err(Trouble::Refused(covered)));
}

#[test]
fn hands_work_in_wpf_by_its_controls() {
  let made = Rc::new(Made::wpf());
  let handle = made.handles["window"];
  let room = Room::new(handle);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let at = |name: &str| {
    let element = named(handle, name);
    // SAFETY: only calls of COM.
    let place = unsafe { element.CurrentBoundingRectangle() }.unwrap();
    let point = Point {
      x: (place.left + place.right) / 2,
      y: (place.top + place.bottom) / 2,
    };
    room.aims(own::aim(handle, Some(element), point))
  };
  let control = done(Way::Control, true);
  assert_eq!(room.act(Action::Press(at("button"))), control);
  made.says("clicked");
  assert_eq!(room.act(set(at("field"), "ab")), control);
  made.says("field=ab");
  assert_eq!(room.act(set(at("slider"), "7")), control);
  made.says("slider=7");
  let too_far = why(room.act(set(at("slider"), "70")));
  assert!(too_far.contains("from 0 to 10"), "{too_far}");
  assert!(why(room.act(set(at("slider"), "far"))).contains("a number"));
  assert_eq!(room.act(set(at("combo"), "Green")), control);
  made.says("combo=Green");
  // It is not there before somebody scrolls to it.
  assert_eq!(room.act(set(at("list"), "row 400")), control);
  made.says("list=row 400");
  assert_eq!(room.act(scroll(at("list"), -2)), control);
  assert!(why(room.act(set(at("word"), "secret"))).contains("password"));
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty());

  // It takes no message for a click.
  assert_eq!(room.act(click(at("button"))).unwrap().way, Way::Real);
  let clicked = made.said().iter().filter(|line| *line == "clicked").count();
  assert_eq!((clicked, room.desk.sent().len()), (1, 3));
}

#[test]
fn hands_scroll_to_the_end_of_it_before_they_say_so() {
  let made = Rc::new(Made::wpf());
  let handle = made.handles["window"];
  let mut room = Room::new(handle);
  let hears = made.clone();
  room.world.watch(&room.window, move || hears.said().len().to_string());
  let slow = room.aims(own::aim(handle, Some(named(handle, "slow")), middle(handle)));
  let lines = || made.said().iter().filter(|line| line.starts_with("slow=")).count();

  // Longer than an app may take for one answer.
  let began = Instant::now();
  assert_eq!(room.act(scroll(slow, 80)), done(Way::Control, true));
  assert!(began.elapsed() > Duration::from_secs(5));
  made.says("slow=240");

  room.call = room.listening.call(Duration::from_secs(1));
  assert_eq!(room.act(scroll(slow, 80)), Err(Trouble::Stopped(Why::Late)));
  let stopped = lines();
  assert!((241..470).contains(&stopped), "{stopped}");
  room.call = room.listening.call(MINUTE);
  let press = room.aims(own::aim(handle, Some(named(handle, "button")), middle(handle)));
  room.act(Action::Press(press)).unwrap();
  made.says("clicked");
  // One can be on its way.
  assert!(lines() <= stopped + 1, "{stopped} {}", lines());
}

#[test]
fn hands_ask_a_slow_app_nothing_more_once_the_call_is_over() {
  let made = Made::wpf();
  let handle = made.handles["window"];
  let mut room = Room::new(handle);
  let deep = room.aims(own::aim(handle, Some(named(handle, "deep")), middle(handle)));
  // Until it is pressed it is asked more than a dozen things.
  made.takes_for_each_answer(Duration::from_millis(400));
  let limit = Duration::from_secs(1);
  room.call = room.listening.call(limit);
  let began = Instant::now();
  assert_eq!(room.act(Action::Press(deep)), Err(Trouble::Stopped(Why::Late)));
  assert!(
    began.elapsed() < limit + Duration::from_secs(2),
    "{:?}",
    began.elapsed()
  );
  assert!(room.did().is_empty() && !made.said().contains(&"deep".into()));
}

#[test]
fn hands_stop_between_two_messages_but_not_before_a_program_has_heard_of_its_choice() {
  let own = Own::new(vec![child("combo", w!("COMBOBOX"), 0x3, 0)]);
  let combo = own.child("combo");
  for item in 0..30 {
    ask_with(combo, CB_ADDSTRING, 0, &format!("item {item}"));
  }
  let room = Room::new(own.handle);
  let target = room.control(combo);
  let esc: Arc<Mutex<Option<(u32, Stop)>>> = Arc::default();
  let (last, choices) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
  let (stops, hears, counts) = (esc.clone(), last.clone(), choices.clone());
  own::when_told(combo, move |message, _| {
    let is_for_a_combobox = (CB_GETEDITSEL..CB_MSGMAX).contains(&message);
    if let (true, Some((when, stop))) = (is_for_a_combobox, &*stops.lock().unwrap()) {
      hears.store(message, Ordering::Relaxed);
      if message == *when {
        stop.now(Why::Esc);
      }
    }
  });
  own::when_told(own.handle, move |message, what| {
    if message == WM_COMMAND && (what >> 16) as u32 == CBN_SELCHANGE {
      counts.fetch_add(1, Ordering::Relaxed);
    }
  });
  let last_after_esc_at = |when: u32, value: &str| {
    let call = room.listening.call(MINUTE);
    *esc.lock().unwrap() = Some((when, call.stop.clone()));
    let mut hand = begin_on(&call, Box::new(room.desk.clone()), PACE).unwrap();
    let went = room.act_with(&mut *hand, set(target, value));
    *esc.lock().unwrap() = None;
    assert_eq!(went, Err(Trouble::Stopped(Why::Esc)));
    last.load(Ordering::Relaxed)
  };
  // It would go on with the names, to say which there are.
  assert_eq!(last_after_esc_at(CB_GETCOUNT, "Pink"), CB_GETCOUNT);
  assert_eq!(last_after_esc_at(CB_SETCURSEL, "item 7"), CB_SETCURSEL);
  assert_eq!(ask(combo, CB_GETCURSEL, 0, 0), 7);
  let began = Instant::now();
  while choices.load(Ordering::Relaxed) == 0 {
    assert!(began.elapsed() < A_WHILE, "nobody has told its program");
    thread::yield_now();
  }
}

fn named(window: Handle, name: &str) -> IUIAutomationElement {
  // SAFETY: only calls of COM.
  unsafe {
    let named = automation().CreatePropertyCondition(UIA_AutomationIdPropertyId, &BSTR::from(name).into());
    element(window)
      .FindFirst(TreeScope_Descendants, &named.unwrap())
      .unwrap()
  }
}

fn takes_only_real_input() -> (Own, Room) {
  let own = Own::new(vec![child("draws", w!("SimpleharnessTestDraws"), 0, 0)]);
  let room = Room::new(own.handle);
  room.desk.focuses(own.child("draws"), false);
  room.desk.covers(own.child("draws"));
  let desk = room.desk.clone();
  room.world.watch(&room.window, move || desk.sent().len().to_string());
  (own, room)
}

#[test]
fn hands_take_the_mouse_only_when_they_may_and_give_it_back() {
  let (own, room) = takes_only_real_input();
  let (draws, at) = (own.child("draws"), middle(own.child("draws")));
  // The person has just moved it, so it waits for them.
  let began = Instant::now();
  let mut hand = room.hand();
  let ctrl_click = Action::Click {
    target: room.at(draws),
    button: Button::Right,
    times: 2,
    keys: "ctrl+shift".into(),
  };
  assert_eq!(room.act_with(&mut *hand, ctrl_click), done(Way::Real, true));
  assert!(began.elapsed() >= PACE.person_pauses);
  assert_eq!(
    *room.listening.asked.borrow(),
    [Wish::MouseAndKeyboard(room.app.clone())]
  );
  let twice = [Event::Down(Button::Right), Event::Up(Button::Right)].repeat(2);
  let held = [Event::Press(VK_CONTROL), Event::Press(VK_SHIFT), Event::Move(at)];
  let lifted = [Event::Lift(VK_SHIFT), Event::Lift(VK_CONTROL)];
  let click = [&held[..], &twice, &lifted].concat();
  assert_eq!(room.desk.sent(), [vec![Event::Move(at)], click]);
  assert_eq!((room.desk.brought(), room.desk.is_at()), (vec![own.handle], at));

  assert_eq!(room.act_with(&mut *hand, key("ctrl+s")).unwrap().way, Way::Real);
  assert_eq!(
    room.act_with(&mut *hand, scroll(room.at(draws), 2)).unwrap().way,
    Way::Real
  );
  assert_eq!(room.act_with(&mut *hand, write("a\nb")).unwrap().way, Way::Real);
  let sent = room.desk.sent();
  assert_eq!(sent[2], [Event::Press(VK_CONTROL), Event::Press(VK_S)]);
  assert_eq!(sent[3], [Event::Lift(VK_S), Event::Lift(VK_CONTROL)]);
  let notch = vec![Event::Wheel { down: 1, right: 0 }];
  assert_eq!(sent[5..7], [notch.clone(), notch]);
  let [a, b] = ['a', 'b'].map(|sign| vec![Event::Sign(sign)]);
  let [press, lift] = [Event::Press(VK_RETURN), Event::Lift(VK_RETURN)].map(|event| vec![event]);
  assert_eq!(sent[7..], [a, press, lift, b]);
  // No window has got any of it.
  assert_eq!(ask(draws, own::COUNTS_INPUT, 0, 0), 0);
  // The window was in front already for all but the first.
  assert_eq!(room.desk.brought(), [own.handle]);
  drop(hand);
  assert_eq!(room.desk.brought(), [own.handle, persons()]);
  assert_eq!(
    (room.desk.is_at(), room.desk.is_in_front()),
    (THEIR_POINT, Some(persons()))
  );
}

#[test]
fn hands_leave_what_the_person_has_changed_meanwhile() {
  let (own, room) = takes_only_real_input();
  let (other, elsewhere) = (Own::new(Vec::new()), Point { x: 500, y: 600 });
  let mut hand = room.hand();
  room.act_with(&mut *hand, click(room.at(own.child("draws")))).unwrap();
  room.desk.person_moves_to(elsewhere);
  room.desk.person_clicks(other.handle);
  drop(hand);
  assert_eq!(room.desk.brought(), [own.handle]);
  assert_eq!(
    (room.desk.is_at(), room.desk.is_in_front()),
    (elsewhere, Some(other.handle))
  );

  // What they have changed to is what they get back.
  let mut hand = room.hand();
  room.act_with(&mut *hand, click(room.at(own.child("draws")))).unwrap();
  drop(hand);
  assert_eq!(
    (room.desk.is_at(), room.desk.is_in_front()),
    (elsewhere, Some(other.handle))
  );
}

#[test]
fn hands_leave_the_person_in_a_window_that_they_have_taken_over() {
  let takes: [(Does, bool); 4] = [
    (|desk, window| desk.person_clicks(window), true),
    (|desk, window| desk.person_switches_to(window), true),
    (|desk, _| desk.person_types_without_a_pause(), true),
    // They have not seen yet that another window has come up.
    (|desk, _| desk.person_types(), false),
  ];
  for (takes, is_theirs) in takes {
    let (own, room) = takes_only_real_input();
    let window = own.handle;
    room.desk.when_sent(move |desk, count| {
      if count == 2 {
        takes(desk, window);
      }
    });
    let _ = room.act(write("abcd"));
    let brought = room.desk.brought();
    match is_theirs {
      true => assert_eq!((brought, room.desk.is_in_front()), (vec![window], Some(window))),
      false => assert_eq!(brought, [window, persons()]),
    }
  }

  // They go on typing where they have clicked, until the hands give up.
  let (own, room) = takes_only_real_input();
  let window = own.handle;
  room.desk.when_sent(move |desk, count| {
    if count == 2 {
      desk.person_clicks(window);
      desk.person_types_without_a_pause();
    }
  });
  assert!(why(room.act(write("abcd"))).contains("The user is using"));
  assert_eq!(room.desk.brought(), [window]);

  // They click without moving the pointer away from where it was left.
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  let mut hand = room.hand();
  room.act_with(&mut *hand, click(room.at(draws))).unwrap();
  room.desk.person_clicks(draws);
  drop(hand);
  assert_eq!(
    (room.desk.is_at(), room.desk.is_in_front()),
    (middle(draws), Some(own.handle))
  );
}

#[test]
fn hands_give_back_the_other_window_of_the_same_app() {
  let (own, room) = takes_only_real_input();
  let theirs = Own::new(Vec::new());
  let other = Window {
    handle: theirs.handle,
    ..room.window.clone()
  };
  room.world.has_window(other, []);
  room.desk.comes_to_the_front(theirs.handle);
  let mut hand = room.hand();
  room.act_with(&mut *hand, click(room.at(own.child("draws")))).unwrap();
  assert_eq!(room.desk.is_in_front(), Some(own.handle));
  drop(hand);
  assert_eq!(room.desk.brought(), [own.handle, theirs.handle]);

  // Now it is the app that brings its other window forward.
  let (own, room) = ticks();
  let other = Window {
    handle: theirs.handle,
    ..room.window.clone()
  };
  room.world.has_window(other, []);
  room.desk.comes_to_the_front(theirs.handle);
  let window = own.handle;
  when_ticked(&own, &room, move |desk| desk.comes_to_the_front(window));
  let press = Action::Press(room.control(own.child("check")));
  assert_eq!(room.act(press), done(Way::Message, true));
  assert_eq!(room.desk.brought(), [theirs.handle]);
}

fn check() -> Vec<Child> {
  vec![child("check", w!("BUTTON"), 0x3, 0)]
}

fn ticks() -> (Own, Room) {
  let own = Own::new(check());
  let room = Room::new(own.handle);
  when_ticked(&own, &room, |_| {});
  (own, room)
}

fn when_ticked(own: &Own, room: &Room, happens: impl Fn(&MadeUpDesk) + 'static) {
  let (check, desk) = (own.child("check"), room.desk.clone());
  let last = Cell::new(ask(check, 0xF0, 0, 0));
  room.world.watch(&room.window, move || {
    let now = ask(check, 0xF0, 0, 0);
    if last.replace(now) != now {
      happens(&desk);
    }
    now.to_string()
  });
}

#[test]
fn hands_leave_an_app_in_front_when_the_person_has_brought_it_there() {
  for brings in GO_TO {
    let (own, room) = ticks();
    let window = own.handle;
    when_ticked(&own, &room, move |desk| brings(desk, window));
    let mut hand = room.hand();
    for _ in 0..2 {
      let press = Action::Press(room.control(own.child("check")));
      assert_eq!(room.act_with(&mut *hand, press), done(Way::Message, true));
    }
    drop(hand);
    assert_eq!((room.desk.brought(), room.desk.is_in_front()), (vec![], Some(window)));
  }
}

#[test]
fn hands_bring_no_window_back_that_was_put_away_or_waits_for_its_dialog() {
  for gets_unusable in [own::hides, own::disables] {
    let theirs = Own::new(Vec::new());
    let (own, room) = ticks();
    room.desk.comes_to_the_front(theirs.handle);
    let (window, other) = (own.handle, theirs.handle);
    when_ticked(&own, &room, move |desk| {
      gets_unusable(other);
      desk.comes_to_the_front(window);
    });
    room.act(Action::Press(room.control(own.child("check")))).unwrap();
    assert!(room.desk.brought().is_empty());

    let theirs = Own::new(Vec::new());
    let (own, room) = takes_only_real_input();
    room.desk.comes_to_the_front(theirs.handle);
    let mut hand = room.hand();
    room.act_with(&mut *hand, click(room.at(own.child("draws")))).unwrap();
    gets_unusable(theirs.handle);
    drop(hand);
    assert_eq!(room.desk.brought(), [own.handle]);
  }
}

#[test]
fn hands_put_an_app_back_that_comes_to_the_front_later() {
  let (own, room) = ticks();
  let press = Action::Press(room.control(own.child("check")));
  let mut hand = room.hand();
  room.act_with(&mut *hand, press.clone()).unwrap();
  // The person is busy, but with something else.
  room.desk.person_clicks(persons());
  room.desk.later_events_come_after(A_WHILE);
  room.desk.person_types();
  room.desk.comes_to_the_front(own.handle);
  room.act_with(&mut *hand, press).unwrap();
  assert_eq!(room.desk.brought(), [persons()]);
  room.desk.comes_to_the_front(own.handle);
  drop(hand);
  assert_eq!(room.desk.brought(), [persons(), persons()]);
}

#[test]
fn hands_put_an_app_back_that_comes_up_whenever_something_is_done_in_it() {
  // The person clicks around in their own window, before the action and during it.
  for clicks_during_it in [false, true] {
    let (own, room) = ticks();
    let window = own.handle;
    when_ticked(&own, &room, move |desk| {
      if clicks_during_it {
        desk.person_clicks(persons());
      }
      desk.comes_to_the_front(window);
    });
    let press = Action::Press(room.control(own.child("check")));
    let mut hand = room.hand();
    for _ in 0..2 {
      room.desk.person_clicks(persons());
      room.act_with(&mut *hand, press.clone()).unwrap();
    }
    assert_eq!(room.desk.brought(), [persons(), persons()], "{clicks_during_it}");
  }

  // It comes up only once the action is over.
  let (own, room) = ticks();
  let press = Action::Press(room.control(own.child("check")));
  let mut hand = room.hand();
  room.desk.person_clicks(persons());
  room.act_with(&mut *hand, press.clone()).unwrap();
  room.desk.comes_to_the_front(own.handle);
  room.act_with(&mut *hand, press).unwrap();
  assert_eq!(room.desk.brought(), [persons()]);
}

#[test]
fn hands_leave_the_person_where_they_go_on_typing() {
  // At first they have not seen yet that another window has come up.
  for (typed_after, is_theirs) in [(Duration::from_secs(1), false), (A_WHILE, true)] {
    let (own, room) = ticks();
    let press = Action::Press(room.control(own.child("check")));
    let mut hand = room.hand();
    room.act_with(&mut *hand, press.clone()).unwrap();
    room.desk.comes_to_the_front(own.handle);
    room.desk.later_events_come_after(typed_after);
    room.desk.person_types();
    room.desk.later_events_come_after(MINUTE);
    room.act_with(&mut *hand, press).unwrap();
    let back = if is_theirs { vec![] } else { vec![persons()] };
    assert_eq!(room.desk.brought(), back);
  }
}

type Does = fn(&MadeUpDesk, Handle);

const GO_TO: [Does; 2] = [
  |desk, window| desk.person_clicks(window),
  |desk, window| desk.person_switches_to(window),
];

#[test]
fn hands_give_back_the_window_that_the_person_has_gone_to_meanwhile() {
  for goes_to in GO_TO {
    let (first, other) = (Own::new(Vec::new()), Own::new(Vec::new()));
    let (of_the_same_app, of_another) = (other.handle, persons());
    for third in [of_the_same_app, of_another] {
      let (own, room) = ticks();
      let press = Action::Press(room.control(own.child("check")));
      room.desk.comes_to_the_front(first.handle);
      let mut hand = room.hand();
      room.act_with(&mut *hand, press.clone()).unwrap();
      goes_to(&room.desk, third);
      room.desk.later_events_come_after(A_WHILE);
      room.desk.comes_to_the_front(own.handle);
      room.act_with(&mut *hand, press).unwrap();
      assert_eq!(room.desk.brought(), [third]);

      // They go there from the window that the hands have brought.
      let (own, room) = takes_only_real_input();
      room.desk.comes_to_the_front(first.handle);
      let mut hand = room.hand();
      room.act_with(&mut *hand, click(room.at(own.child("draws")))).unwrap();
      goes_to(&room.desk, third);
      room.desk.later_events_come_after(A_WHILE);
      room.desk.comes_to_the_front(own.handle);
      drop(hand);
      assert_eq!(room.desk.brought(), [own.handle, third]);
    }
  }
}

#[test]
fn hands_leave_a_dialog_of_the_persons_window() {
  let theirs = Own::new(Vec::new());
  let dialog = Own::owned_by(theirs.handle, Vec::new());
  let (own, room) = ticks();
  let press = Action::Press(room.control(own.child("check")));
  room.desk.comes_to_the_front(theirs.handle);
  let mut hand = room.hand();
  room.act_with(&mut *hand, press.clone()).unwrap();
  // Nobody has to guess, so it does not matter what they have done and when.
  room.desk.later_events_come_after(MINUTE);
  room.desk.comes_to_the_front(dialog.handle);
  for _ in 0..2 {
    room.act_with(&mut *hand, press.clone()).unwrap();
  }
  drop(hand);
  assert_eq!(
    (room.desk.brought(), room.desk.is_in_front()),
    (vec![], Some(dialog.handle))
  );

  let (own, room) = takes_only_real_input();
  let click = click(room.at(own.child("draws")));
  room.desk.comes_to_the_front(theirs.handle);
  let mut hand = room.hand();
  room.act_with(&mut *hand, click.clone()).unwrap();
  room.desk.person_clicks(theirs.handle);
  room.desk.comes_to_the_front(dialog.handle);
  own::disables(theirs.handle);
  room.act_with(&mut *hand, click.clone()).unwrap();
  drop(hand);
  assert_eq!(room.desk.brought(), [own.handle, own.handle, dialog.handle]);

  // It closes while the hands work.
  let mut hand = room.hand();
  room.act_with(&mut *hand, click).unwrap();
  own::enables(theirs.handle);
  drop(dialog);
  drop(hand);
  assert_eq!(room.desk.brought()[3..], [own.handle, theirs.handle]);
}

#[test]
fn hands_put_back_what_their_own_doing_has_brought_up() {
  let theirs = Own::new(Vec::new());
  let own = Own::owned_by(theirs.handle, check());
  let dialog = Own::owned_by(own.handle, Vec::new());
  let message = Own::owned_by(own.handle, check());
  let next_to_own = Own::owned_by(theirs.handle, Vec::new());
  let elsewhere = Own::new(Vec::new());
  let main = Own::new(Vec::new());
  let their_form = Own::owned_by(main.handle, Vec::new());
  let own_form = Own::owned_by(main.handle, check());
  let new_form = Own::owned_by(main.handle, Vec::new());
  for (theirs, own, comes, also_when_they_click) in [
    (&theirs, &own, dialog.handle, true),
    (&theirs, &own, own.handle, true),
    (&their_form, &own_form, own_form.handle, true),
    // As Windows does when the message closes.
    (&theirs, &message, own.handle, true),
    (&theirs, &message, dialog.handle, true),
    (&elsewhere, &message, own.handle, true),
    // Nobody can tell whether their click has brought these up or ours.
    (&their_form, &own_form, main.handle, false),
    (&their_form, &own_form, new_form.handle, false),
    (&elsewhere, &own_form, new_form.handle, false),
    (&theirs, &own, next_to_own.handle, false),
    (&own, &own, dialog.handle, false),
  ] {
    for they_click in [false, true] {
      let room = Room::new(own.handle);
      let theirs = theirs.handle;
      when_ticked(own, &room, move |desk| {
        if they_click {
          desk.person_clicks(theirs);
        }
        desk.comes_to_the_front(comes);
      });
      room.desk.comes_to_the_front(theirs);
      room.act(Action::Press(room.control(own.child("check")))).unwrap();
      let back = if they_click && !also_when_they_click {
        vec![]
      } else {
        vec![theirs]
      };
      assert_eq!(room.desk.brought(), back, "{comes:?} {they_click}");
    }
  }
}

/// The person has it in front already, so the hands do not bring it there.
fn takes_input_and_ticks_in_front() -> (Own, Room, Action) {
  let own = Own::new(vec![
    child("check", w!("BUTTON"), 0x3, 0),
    child("draws", w!("SimpleharnessTestDraws"), 0, 1),
  ]);
  let room = Room::new(own.handle);
  let draws = own.child("draws");
  room.desk.focuses(draws, false);
  room.desk.covers(draws);
  room.desk.comes_to_the_front(own.handle);
  let desk = room.desk.clone();
  room.world.watch(&room.window, move || desk.sent().len().to_string());
  let click = click(room.at(draws));
  (own, room, click)
}

fn is_only_moved(events: &[Event]) -> bool {
  events.iter().all(|event| matches!(event, Event::Move(_)))
}

#[test]
fn hands_leave_what_their_own_input_opens_in_front_until_they_are_done() {
  let (own, room, click) = takes_input_and_ticks_in_front();
  let popup = Own::owned_by(own.handle, Vec::new());
  let without_owner = Own::new(Vec::new());
  for opened in [popup.handle, without_owner.handle] {
    for action in [click.clone(), key("ctrl+e"), write("x")] {
      room.desk.comes_to_the_front(own.handle);
      room.desk.when_sent(move |desk, _| {
        if !is_only_moved(desk.sent().last().unwrap()) {
          desk.comes_to_the_front(opened);
        }
      });
      let brought = room.desk.brought().len();
      let mut hand = room.hand();
      assert_eq!(room.act_with(&mut *hand, action.clone()).unwrap().way, Way::Real);
      assert_eq!(room.desk.is_in_front(), Some(opened), "{action}");
      assert_eq!(room.desk.brought().len(), brought, "{action}");
      drop(hand);
      assert_eq!(room.desk.brought()[brought..], [own.handle], "{action}");
    }
  }
}

#[test]
fn hands_put_back_what_comes_long_after_their_input_or_by_a_message() {
  let (soon, late) = (Duration::from_millis(500), A_WHILE);
  for (after, stays) in [(Some(soon), true), (Some(late), false), (None, false)] {
    let (own, room, click) = takes_input_and_ticks_in_front();
    let popup = Own::owned_by(own.handle, Vec::new());
    let (press, opened) = (Action::Press(room.control(own.child("check"))), popup.handle);
    let clicked = Rc::new(Cell::new(None));
    let when = clicked.clone();
    room.desk.when_sent(move |_, _| when.set(Some(Instant::now())));
    let mut hand = room.hand();
    room.act_with(&mut *hand, click).unwrap();
    match after {
      Some(after) => {
        let when = clicked.get().unwrap() + after;
        room.desk.has_come_to_the_front_at(when, opened);
      }
      None => when_ticked(&own, &room, move |desk| desk.comes_to_the_front(opened)),
    }
    assert_eq!(room.act_with(&mut *hand, press).unwrap().way, Way::Message);
    let back = if stays { vec![] } else { vec![own.handle] };
    assert_eq!(room.desk.brought(), back, "{after:?}");
  }
}

#[test]
fn hands_leave_the_window_that_they_work_in_only_if_the_person_has_brought_it_up() {
  let theirs = Own::new(Vec::new());
  let own = Own::owned_by(theirs.handle, check());
  let message = Own::owned_by(own.handle, check());
  let brought_after = |does: Does, used: &Own| {
    let room = Room::new(used.handle);
    when_ticked(used, &room, |_| {});
    let press = Action::Press(room.control(used.child("check")));
    room.desk.comes_to_the_front(theirs.handle);
    let mut hand = room.hand();
    room.act_with(&mut *hand, press.clone()).unwrap();
    does(&room.desk, theirs.handle);
    room.desk.comes_to_the_front(own.handle);
    room.act_with(&mut *hand, press).unwrap();
    drop(hand);
    room.desk.brought()
  };
  for used in [&own, &message] {
    assert_eq!(brought_after(|desk, _| desk.person_presses_ctrl_n(), used), []);
    assert_eq!(brought_after(|_, _| {}, used), [theirs.handle]);
  }
}

#[test]
fn hands_leave_a_dialog_that_the_person_has_clicked_on_the_window_of() {
  let (own, room) = ticks();
  let dialog = Own::owned_by(own.handle, Vec::new());
  let press = Action::Press(room.control(own.child("check")));
  let mut hand = room.hand();
  room.act_with(&mut *hand, press.clone()).unwrap();
  // Windows brings the dialog that the window waits for.
  room.desk.person_clicks_and_nothing_comes(own.handle);
  room.desk.comes_to_the_front(dialog.handle);
  room.act_with(&mut *hand, press).unwrap();
  drop(hand);
  assert_eq!(
    (room.desk.brought(), room.desk.is_in_front()),
    (vec![], Some(dialog.handle))
  );
}

#[test]
fn hands_leave_a_window_that_the_person_has_opened() {
  let theirs = Own::new(Vec::new());
  let opens = |room: &Room, press: &Action, opened: Handle, does: Does, takes: Duration| {
    room.desk.comes_to_the_front(theirs.handle);
    let mut hand = room.hand();
    room.act_with(&mut *hand, press.clone()).unwrap();
    does(&room.desk, theirs.handle);
    room.desk.later_events_come_after(takes);
    room.desk.comes_to_the_front(opened);
    // The hands may look only long after it.
    room.desk.later_events_come_after(MINUTE);
    room.act_with(&mut *hand, press.clone()).unwrap();
    drop(hand);
    match &room.desk.brought()[..] {
      [] => true,
      [back, ..] if *back == theirs.handle => false,
      other => panic!("{other:?}"),
    }
  };
  let does: [(Does, bool, bool); 4] = [
    (|desk, theirs| desk.person_clicks(theirs), true, true),
    // In another app it does something else, such as a line of a text.
    (|desk, _| desk.person_presses_ctrl_n(), true, false),
    (|desk, _| desk.person_types(), false, false),
    (|_, _| {}, false, false),
  ];
  for (does, in_the_same_app, from_another) in does {
    for (takes, is_soon) in [(Duration::from_millis(500), true), (A_WHILE, false)] {
      let second = Own::new(Vec::new());
      let (own, room) = ticks();
      let press = Action::Press(room.control(own.child("check")));
      assert_eq!(
        opens(&room, &press, second.handle, does, takes),
        in_the_same_app && is_soon
      );

      let made = Rc::new(Made::forms());
      let form = made.handles["form"];
      let room = Room::new(form);
      let hears = made.clone();
      room.world.watch(&room.window, move || hears.said().len().to_string());
      let press = Action::Press(room.control(made.handles["check"]));
      assert_eq!(opens(&room, &press, form, does, takes), from_another && is_soon);
    }
  }
}

#[test]
fn hands_give_an_app_time_that_the_person_starts() {
  let theirs = Own::new(Vec::new());
  let comes = |does: &dyn Fn(&Room, &mut dyn Act, &Action), takes: Duration| {
    let (own, room) = ticks();
    let press = Action::Press(room.control(own.child("check")));
    room.desk.comes_to_the_front(theirs.handle);
    let mut hand = room.hand();
    room.act_with(&mut *hand, press.clone()).unwrap();
    does(&room, &mut *hand, &press);
    room.desk.later_events_come_after(takes);
    room.desk.comes_to_the_front(own.handle);
    room.act_with(&mut *hand, press).unwrap();
    room.desk.brought()
  };
  let (desktop, taskbar) = (own::desktop(), own::taskbar());
  assert_eq!(comes(&|room, _, _| room.desk.person_clicks(desktop), A_WHILE), []);
  assert_eq!(comes(&|room, _, _| room.desk.person_clicks(desktop), MINUTE), [desktop]);
  let types = |room: &Room, _: &mut dyn Act, _: &Action| {
    room.desk.person_clicks(desktop);
    room.desk.person_types();
  };
  assert_eq!(comes(&types, A_WHILE), [desktop]);
  let act = |room: &Room, hand: &mut dyn Act, press: &Action| {
    room.desk.person_clicks(desktop);
    room.act_with(hand, press.clone()).unwrap();
  };
  assert_eq!(comes(&act, A_WHILE), [desktop]);

  // Their window comes back until the app is there.
  let from_the_taskbar = |room: &Room, _: &mut dyn Act, _: &Action| {
    room.desk.person_clicks(taskbar);
    room.desk.comes_to_the_front(theirs.handle);
  };
  assert_eq!(comes(&from_the_taskbar, A_WHILE), []);
  // The click has brought another one already.
  let to_another = |room: &Room, _: &mut dyn Act, _: &Action| {
    room.desk.person_clicks(taskbar);
    room.desk.comes_to_the_front(persons());
  };
  assert_eq!(comes(&to_another, A_WHILE), [persons()]);
}

#[test]
fn hands_know_the_windows_that_only_lead_to_others() {
  let theirs = Own::new(Vec::new());
  for types in [false, true] {
    let (own, room) = ticks();
    let press = Action::Press(room.control(own.child("check")));
    room.desk.comes_to_the_front(theirs.handle);
    let mut hand = room.hand();
    room.act_with(&mut *hand, press.clone()).unwrap();
    // As with alt+tab they look at it for as long as they like.
    room.desk.comes_to_the_front(own::taskbar());
    room.act_with(&mut *hand, press.clone()).unwrap();
    room.desk.later_events_come_after(MINUTE);
    if types {
      room.desk.person_types();
    }
    room.desk.comes_to_the_front(own.handle);
    room.act_with(&mut *hand, press).unwrap();
    let back = if types { vec![theirs.handle] } else { vec![] };
    assert_eq!(room.desk.brought(), back);
  }
}

#[test]
fn hands_send_nothing_if_they_may_not() {
  let (own, room) = takes_only_real_input();
  room
    .listening
    .refuses
    .borrow_mut()
    .push(Wish::MouseAndKeyboard(room.app.clone()));
  let target = room.at(own.child("draws"));
  let drag = Action::Drag {
    from: target,
    to: target,
  };
  for action in [click(target), write("x"), key("x"), scroll(target, 1), drag] {
    assert_eq!(why(room.act(action)), "The user has said no.");
  }
  assert!(room.desk.sent().is_empty() && room.desk.brought().is_empty() && room.did().is_empty());
}

/// While the person thinks about the question the window goes on.
struct Thinks {
  world: MadeUp,
  window: Window,
}

impl Runner for Thinks {
  fn may(&self, _wish: &Wish) -> Result<(), Trouble> {
    self.world.removes(&self.window, "focus");
    Ok(())
  }

  fn did(&self, did: &Did) {
    panic!("{did:?}");
  }

  fn does(&self, _: &Told) {}

  fn is_watched(&self) -> bool {
    false
  }

  fn has_lost_sight(&self) -> bool {
    false
  }
}

#[test]
fn hands_do_nothing_where_something_else_is_by_now() {
  let (_own, room) = takes_only_real_input();
  let target = Target::Control(room.world.number("focus"));
  let thinks = Thinks {
    world: room.world.clone(),
    window: room.window.clone(),
  };
  let call = Call::new(Stop::after(MINUTE), Rc::new(thinks));
  let mut hand = begin_on(&call, Box::new(room.desk.clone()), PACE).unwrap();
  let drag = Action::Drag {
    from: target,
    to: target,
  };
  for action in [
    click(target),
    Action::Press(target),
    set(target, "x"),
    scroll(target, 1),
    drag,
  ] {
    let went = room.act_with(&mut *hand, action);
    assert!(
      matches!(&went, Err(Trouble::Renumbered(why)) if why.contains("it is gone")),
      "{went:?}"
    );
  }
  assert!(room.desk.sent().is_empty());
}

#[test]
fn hands_wait_for_the_person_between_two_keys() {
  let (own, room) = takes_only_real_input();
  room.desk.when_sent(|desk, count| {
    if count == 2 {
      desk.person_touches();
      desk.comes_to_the_front(persons());
    }
  });
  let began = Instant::now();
  assert_eq!(room.act(write("abcd")), done(Way::Real, true));
  assert!(began.elapsed() >= PACE.person_pauses * 2);
  assert_eq!(room.desk.typed(), "abcd");
  assert_eq!(room.desk.brought(), [own.handle, own.handle, persons()]);

  let (_own, room) = takes_only_real_input();
  room.desk.when_sent(|desk, count| {
    if count == 3 {
      desk.person_types_without_a_pause();
    }
  });
  let busy = why(room.act(write("abcd")));
  assert!(
    busy.contains("The user is using") && busy.contains("3 of the 4 signs"),
    "{busy}"
  );
  assert_eq!(room.desk.typed(), "abc");
  assert_eq!(
    room.did()[0].done,
    Some(Done {
      way: Way::Real,
      arrived: false
    })
  );

  // They have clicked into another field, and the rest is not for that one.
  let (_own, room) = takes_only_real_input();
  let (world, window) = (room.world.clone(), room.window.clone());
  room.desk.when_sent(move |desk, count| {
    if count == 1 {
      desk.person_clicks(window.handle);
      world.removes(&window, "focus");
    }
  });
  let moved = why(room.act(write("abcd")));
  assert!(moved.contains("another place"), "{moved}");
  assert_eq!(room.desk.typed(), "a");
}

#[test]
fn hands_look_for_the_person_right_before_a_key_and_a_drag() {
  let (_own, room) = takes_only_real_input();
  let touched = Rc::new(Cell::new(None));
  let (touches, sends) = (touched.clone(), touched.clone());
  room.desk.when_brought(move |desk, count| {
    if count == 1 {
      desk.person_touches();
      touches.set(Some(Instant::now()));
    }
  });
  room.desk.when_sent(move |_, _| {
    let touched: Instant = sends.get().unwrap();
    assert!(touched.elapsed() >= PACE.person_pauses);
  });
  assert_eq!(room.act(key("ctrl+s")), done(Way::Real, true));
  assert_eq!(room.desk.sent().len(), 2);

  let (_own, room) = takes_only_real_input();
  room.desk.when_brought(|desk, count| {
    if count == 1 {
      desk.person_types_without_a_pause();
    }
  });
  assert!(why(room.act(key("ctrl+s"))).contains("The user is using"));
  assert!(room.desk.sent().is_empty());

  // They begin while it looks where to drag from and to.
  let (own, room) = takes_only_real_input();
  let (action, ..) = drag(&own, &room);
  let desk = room.desk.clone();
  room.world.watch(&room.window, move || {
    if desk.sent().len() == 2 {
      desk.person_types_without_a_pause();
    }
    desk.sent().len().to_string()
  });
  assert!(why(room.act(action)).contains("The user is using"));
  assert!(!room.desk.sent().concat().contains(&Event::Down(Button::Left)));
}

#[test]
fn hands_go_on_where_the_app_has_led_them() {
  // Enter leads to the next field, and the person moves the mouse, at once or later.
  for moves_at in [2, 4] {
    let (_own, room) = takes_only_real_input();
    let (world, window) = (room.world.clone(), room.window.clone());
    room.desk.when_sent(move |desk, count| {
      if count == 2 {
        world.closes(&window);
        world.has_window(window.clone(), [button("next")]);
      }
      if count == moves_at {
        desk.person_moves_to(THEIR_POINT);
      }
    });
    room.act(write("a\nbc")).unwrap();
    assert_eq!(room.desk.typed(), "abc");
  }

  // The next field is for a password, and the app does not answer when it is asked what has the focus.
  let (own, room) = takes_only_real_input();
  room.desk.does_not_say_what_has_the_focus_in(own.child("draws"));
  let (world, window) = (room.world.clone(), room.window.clone());
  room.desk.when_sent(move |_, count| {
    if count == 3 {
      world.closes(&window);
      world.has_window(window.clone(), [crate::support::windows::password("word")]);
    }
  });
  let refused = why(room.act(write("me\nsecret")));
  assert!(
    refused.contains("password") && refused.contains("3 of the 9 signs"),
    "{refused}"
  );
  assert_eq!(room.desk.typed(), "me");
}

#[test]
fn hands_scroll_on_after_the_person() {
  let (own, room) = takes_only_real_input();
  let target = Target::Point {
    at: Point { x: 10, y: 10 },
    seen: room.world.look().unwrap().mark(&room.window).unwrap(),
  };
  let (world, window) = (room.world.clone(), room.window.clone());
  room.desk.when_sent(move |desk, count| {
    if count == 3 {
      // By then it has scrolled, so that something else is in that place.
      world.sets(&window, "focus", "scrolled");
      desk.person_moves_to(THEIR_POINT);
    }
  });
  let wheels = |room: &Room| {
    let sent = room.desk.sent().concat();
    sent
      .into_iter()
      .filter(|event| matches!(event, Event::Wheel { .. }))
      .count()
  };
  assert_eq!(room.act(scroll(target, 4)), done(Way::Real, true));
  assert_eq!(wheels(&room), 4);

  // They have moved the window meanwhile.
  let (_own, room) = {
    drop(own);
    takes_only_real_input()
  };
  let target = Target::Point {
    at: Point { x: 10, y: 10 },
    seen: room.world.look().unwrap().mark(&room.window).unwrap(),
  };
  let handle = room.window.handle;
  room.desk.when_sent(move |desk, count| {
    if count == 3 {
      own::moves(handle);
      desk.person_touches();
    }
  });
  assert_eq!(room.act(scroll(target, 4)), Err(Trouble::Changed));
  assert_eq!(wheels(&room), 2);
}

#[test]
fn hands_aim_again_once_the_person_has_let_go_of_a_key() {
  let own = Own::new(vec![
    child("first", w!("BUTTON"), 0x3, 0),
    child("second", w!("BUTTON"), 0x3, 1),
    child("one", w!("EDIT"), MULTILINE, 2),
    child("other", w!("EDIT"), MULTILINE, 3),
  ]);
  let [first, second, one, other] = ["first", "second", "one", "other"].map(|name| own.child(name));
  let long: Vec<String> = (0..60).map(|line| line.to_string()).collect();
  for field in [one, other] {
    ask_with(field, 0xC, 0, &long.join("\r\n"));
  }
  let state = move |window: Handle| match window == first || window == second {
    true => ask(window, 0xF0, 0, 0),
    false => ask(window, 0xCE, 0, 0) + ask(window, 0xB0, 0, 0),
  };
  let [place, control] = [1, 2].map(Target::Control);
  let drag = Action::Drag {
    from: place,
    to: control,
  };
  for (action, before, after) in [
    (Action::Press(control), first, second),
    (click(control), first, second),
    (scroll(place, 1), one, other),
    (drag, one, other),
  ] {
    let room = Room::new(own.handle);
    room.world.watch(&room.window, move || {
      [first, second, one, other]
        .map(state)
        .map(|state| state.to_string())
        .join("/")
    });
    let root = own.handle;
    let aims = move |world: &MadeUp, window: Handle| {
      world.aims(1, own::aim(root, None, near(window, 2)));
      world.aims(2, own::aim(root, Some(element(window)), near(window, 40)));
    };
    aims(&room.world, before);
    let world = room.world.clone();
    room
      .desk
      .person_holds_ctrl(PACE.person_may_take / 2, move || aims(&world, after));
    let states = [state(before), state(after)];
    assert_eq!(room.act(action).unwrap().way, Way::Message);
    let now = [state(before), state(after)];
    assert!(now[0] == states[0] && now[1] != states[1], "{states:?} {now:?}");
  }

  let while_it_goes = |action: fn(Target) -> Action| {
    let room = Room::new(own.handle);
    let target = Target::Control(room.world.number("focus"));
    let (world, window) = (room.world.clone(), room.window.clone());
    let held = PACE.person_may_take / 2;
    room
      .desk
      .person_holds_ctrl(held, move || world.removes(&window, "focus"));
    room.act(action(target))
  };
  let before = [first, other].map(state);
  assert!(matches!(while_it_goes(click), Err(Trouble::Renumbered(_))));
  assert!(why(while_it_goes(|_| write("x"))).contains("another place"));
  assert!(why(while_it_goes(|_| key("delete"))).contains("another place"));
  assert_eq!([first, other].map(state), before);
}

#[test]
fn hands_send_no_key_while_the_person_holds_one() {
  let own = Own::new(vec![child("line", w!("EDIT"), 0x80, 0)]);
  let room = Room::new(own.handle);
  let line = own.child("line");
  room.world.watch(&room.window, move || text(line));
  room.act(click(room.at(line))).unwrap();
  let (began, held) = (Instant::now(), PACE.person_may_take / 2);
  room.desk.person_holds_ctrl(held, || {});
  assert_eq!(room.act(write("ab")), done(Way::Message, true));
  assert!(began.elapsed() >= held);

  room.desk.person_holds_ctrl(MINUTE, || {});
  for action in [write("c"), key("delete"), click(room.at(line))] {
    assert!(why(room.act(action)).contains("The user is using"));
  }
  assert_eq!(text(line), "ab");
}

#[test]
fn hands_stop_before_the_next_key_when_the_person_presses_esc() {
  let (_own, room) = takes_only_real_input();
  let stop = room.call.stop.clone();
  room.desk.when_sent(move |_, count| {
    if count == 2 {
      stop.now(Why::Esc);
    }
  });
  assert_eq!(room.act(write("abcd")), Err(Trouble::Stopped(Why::Esc)));
  assert_eq!(room.desk.typed(), "ab");
  assert_eq!(
    (room.desk.is_at(), room.desk.is_in_front()),
    (THEIR_POINT, Some(persons()))
  );
  let typed = Did {
    app: "Notes".into(),
    what: "type".into(),
    done: Some(Done {
      way: Way::Real,
      arrived: false,
    }),
  };
  assert_eq!(room.did(), [typed]);
  assert_eq!(room.act(key("x")), Err(Trouble::Stopped(Why::Esc)));
  assert_eq!(room.did().len(), 1);
}

fn drag(own: &Own, room: &Room) -> (Action, Point, Point) {
  let [start, end] = [5, 200].map(|x| near(own.child("draws"), x));
  let [from, to] = [start, end].map(|point| room.aims(own::aim(own.handle, None, point)));
  (Action::Drag { from, to }, start, end)
}

#[test]
fn hands_drag_and_lift_the_button_whatever_happens() {
  let (own, room) = takes_only_real_input();
  let (action, start, end) = drag(&own, &room);
  assert_eq!(room.act(action), done(Way::Real, true));
  let sent = room.desk.sent();
  // It has seen how each of them looks with the mouse over it.
  assert_eq!(sent[..2], [end, start].map(|at| vec![Event::Move(at)]));
  assert_eq!(sent[2], [Event::Move(start), Event::Down(Button::Left)]);
  let last = sent
    .iter()
    .position(|events| events.contains(&Event::Up(Button::Left)))
    .unwrap();
  assert_eq!(sent[last], [Event::Move(end), Event::Up(Button::Left)]);
  assert_eq!(room.desk.is_at(), THEIR_POINT);

  type Happens = fn(&MadeUpDesk, &Call);
  let happens: [(Happens, &str); 4] = [
    (|desk, _| desk.person_touches(), "let go where it was taken"),
    (|desk, _| desk.covers(persons()), "another app"),
    (
      |desk, _| desk.has_a_screen_that_begins_at(Point { x: 0, y: 0 }),
      "not on the screen",
    ),
    (|_, call| call.stop.now(Why::Gone), ""),
  ];
  for (happens, said) in happens {
    let (own, room) = takes_only_real_input();
    let (action, start, _) = drag(&own, &room);
    let call = room.call.clone();
    room.desk.when_sent(move |desk, count| {
      if count == 5 {
        happens(desk, &call);
      }
    });
    match said {
      "" => assert_eq!(room.act(action), Err(Trouble::Stopped(Why::Gone))),
      said => {
        let refused = why(room.act(action));
        assert!(refused.contains(said), "{refused}");
      }
    }
    assert_eq!(room.desk.is_at(), THEIR_POINT, "{said}");
    // Where it was taken, so that nothing is dropped into a place on the way.
    let sent: Vec<_> = room.desk.sent().into_iter().flatten().collect();
    let up = sent.iter().position(|event| *event == Event::Up(Button::Left)).unwrap();
    assert_eq!(sent[up - 1], Event::Move(start));
    assert_eq!(
      sent
        .iter()
        .filter(|event| matches!(event, Event::Up(_) | Event::Down(_)))
        .count(),
      2
    );
    assert_eq!(
      room.did()[0].done,
      Some(Done {
        way: Way::Real,
        arrived: false
      })
    );
  }
}

#[test]
fn hands_send_input_only_where_the_app_is() {
  let (own, room) = takes_only_real_input();
  let at = |room: &Room, own: &Own| room.at(own.child("draws"));
  room.desk.covers(persons());
  let covered = why(room.act(click(at(&room, &own))));
  assert!(
    covered.contains("another app") && !covered.contains("Secret"),
    "{covered}"
  );
  assert_eq!(why(room.act(scroll(at(&room, &own), 1))), covered);

  // Another window comes up while it types.
  let (_own, room) = takes_only_real_input();
  room.desk.when_sent(|desk, count| {
    if count == 2 {
      desk.focuses(persons(), false);
    }
  });
  let elsewhere = why(room.act(write("abcd")));
  assert!(
    elsewhere.contains("another app") && !elsewhere.contains("Secret"),
    "{elsewhere}"
  );
  assert_eq!(room.desk.typed(), "ab");
  assert!(why(room.act(key("ctrl+s"))).contains("another app"));

  let (own, room) = takes_only_real_input();
  room.desk.has_a_screen_that_begins_at(Point { x: 0, y: 0 });
  assert!(why(room.act(click(at(&room, &own)))).contains("not on the screen"));
  assert_eq!(room.desk.is_at(), THEIR_POINT);
  let (own, room) = takes_only_real_input();
  room.desk.lets_nobody_to_the_front();
  assert!(why(room.act(click(at(&room, &own)))).contains("come to the front"));
  let pressed = room.desk.sent().into_iter().flatten();
  assert_eq!(pressed.filter(|event| !matches!(event, Event::Move(_))).count(), 0);
}

#[test]
fn hands_use_the_mouse_only_where_it_reaches_what_is_meant() {
  let drag = |from, to| Action::Drag { from, to };
  let point = |room: &Room| Target::Point {
    at: Point { x: 10, y: 10 },
    seen: room.world.look().unwrap().mark(&room.window).unwrap(),
  };
  let (own, room) = takes_only_real_input();
  let (hidden, there) = (room.out_of_sight(own.child("draws")), room.at(own.child("draws")));
  let point_in_it = point(&room);
  room.act(click(point_in_it)).unwrap();
  let sent = room.desk.sent().len();
  room.world.is_out_of_reach_of_the_mouse(&room.window);
  for action in [
    click(hidden),
    scroll(hidden, 1),
    drag(hidden, there),
    drag(there, hidden),
    click(point_in_it),
    scroll(point_in_it, 1),
    drag(there, point_in_it),
  ] {
    let refused = why(room.act(action.clone()));
    assert!(refused.contains("lies over it"), "{action}: {refused}");
  }
  let pressed = room.desk.sent().split_off(sent).into_iter().flatten();
  assert_eq!(pressed.filter(|event| !matches!(event, Event::Move(_))).count(), 0);

  let (own, room) = takes_only_real_input();
  let there = room.at(own.child("draws"));
  let with_a_button = room.aims(Aim {
    gets_its_click: Some("button \"Buy\"".into()),
    ..own::aim(own.handle, None, middle(own.child("draws")))
  });
  for action in [
    click(with_a_button),
    drag(with_a_button, there),
    drag(there, with_a_button),
  ] {
    let refused = why(room.act(action.clone()));
    assert!(
      refused.contains("would get the click: button \"Buy\". If"),
      "{action}: {refused}"
    );
  }
  assert!(room.desk.sent().is_empty());
  // The wheel goes on from the button to what contains it.
  assert_eq!(room.act(scroll(with_a_button, 1)).unwrap().way, Way::Real);

  // A message is for the control, whatever lies over its window, but by number it is for no other one.
  let (own, room) = ticks();
  let hidden = room.out_of_sight(own.child("check"));
  let refused = why(room.act(click(hidden)));
  assert!(refused.contains("lies over it"), "{refused}");
  assert_eq!(room.act(Action::Press(hidden)), done(Way::Message, true));
  let point = point(&room);
  room.world.is_out_of_reach_of_the_mouse(&room.window);
  assert_eq!(room.act(click(point)), done(Way::Message, true));
  assert!(room.desk.sent().is_empty());
}

#[test]
fn hands_type_no_password() {
  let (own, room) = takes_only_real_input();
  room.desk.focuses(own.child("draws"), true);
  for action in [write("secret"), key("enter")] {
    assert!(why(room.act(action)).contains("password"));
  }
  assert!(room.desk.sent().is_empty() && room.did().is_empty());

  // The tab leads into it.
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  room.desk.when_sent(move |desk, count| {
    if count == 3 {
      desk.focuses(draws, true);
    }
  });
  assert!(why(room.act(write("me\tsecret"))).contains("3 of the 9 signs"));
  assert_eq!(room.desk.typed(), "me");

  let (_own, room) = takes_only_real_input();
  room
    .world
    .has_window(room.window.clone(), [crate::support::windows::password("word")]);
  for action in [write("secret"), key("enter")] {
    assert!(why(room.act(action)).contains("password"));
  }
  assert!(room.desk.sent().is_empty());
}

#[test]
fn hands_write_nothing_more_into_a_field_that_has_become_one_for_a_password() {
  // An emoji goes there in two halves.
  for (typed, says) in [("1234", "1 of the 4 signs"), ("😀", "field for a password")] {
    let own = Own::new(vec![child("field", w!("EDIT"), 0, 0)]);
    let (room, field) = (Room::new(own.handle), own.child("field"));
    room
      .world
      .focuses(own::aim(own.handle, Some(element(field)), middle(field)));
    let came = Arc::new(AtomicU32::new(0));
    let counts = came.clone();
    own::when_told(field, move |message, _| {
      if message == WM_CHAR {
        counts.fetch_add(1, Ordering::SeqCst);
        ask(field, EM_SETPASSWORDCHAR, usize::from(b'*'), 0);
      }
    });
    let refused = why(room.act(write(typed)));
    assert!(refused.contains("password") && refused.contains(says), "{refused}");
    assert_eq!(came.load(Ordering::SeqCst), 1, "{typed}");
  }
}

#[test]
fn hands_do_not_take_it_for_an_answer_how_a_window_looks_in_front_and_under_the_mouse() {
  let pace = Pace {
    window_shows_action: Duration::from_millis(100),
    ..PACE
  };
  let actions: [fn(&Room, Target, Target) -> Action; 6] = [
    |_, at, _| click(at),
    |room, _, _| {
      click(Target::Point {
        at: Point { x: 10, y: 10 },
        seen: room.world.look().unwrap().mark(&room.window).unwrap(),
      })
    },
    |_, _, _| key("ctrl+s"),
    |_, _, _| write("ab"),
    |_, at, _| scroll(at, 2),
    |_, from, to| Action::Drag { from, to },
  ];
  for answers in [false, true] {
    for action in actions {
      let (own, room) = takes_only_real_input();
      let desk = room.desk.clone();
      room.world.watch(&room.window, move || {
        let sent = desk.sent();
        let does = sent.iter().filter(|events| answers && !is_only_moved(events));
        does.count().to_string()
      });
      let [from, to] = [5, 200].map(|x| room.aims(own::aim(own.handle, None, near(own.child("draws"), x))));
      let action = action(&room, from, to);
      let mut hand = begin_on(&room.call, Box::new(room.desk.clone()), pace).unwrap();
      let went = room.act_with(&mut *hand, action.clone());
      assert_eq!(went, done(Way::Real, answers), "{action}");
    }
  }
}

const COMES_WITH_THE_MOUSE: &str = "comes up in that place as soon as the mouse is over it";

fn focus(room: &Room, is_by_number: bool) -> (Target, Point) {
  room.is_told_all();
  let target = match is_by_number {
    true => Target::Control(room.world.number("focus")),
    false => Target::Point {
      at: Point { x: 10, y: 10 },
      seen: room.world.look().unwrap().mark(&room.window).unwrap(),
    },
  };
  let aim = room.world.look().unwrap().aim(&room.window, target).unwrap();
  (target, aim.point)
}

/// As a button that a row shows only under the mouse.
fn comes_only_with_the_mouse(room: &Room, over: Point) {
  let (world, window, is_there) = (room.world.clone(), room.window.clone(), Cell::new(false));
  room.desk.when_sent(move |desk, _| {
    let is_over = desk.is_at() == over;
    match (is_there.replace(is_over), is_over) {
      (false, true) => world.comes_over_all(&window, button("Delete")),
      (true, false) => world.removes(&window, "Delete"),
      _ => {}
    }
  });
}

#[test]
fn hands_click_only_what_is_still_there_once_the_mouse_is_over_it() {
  type Happens = fn(&MadeUp, &Window);
  let (something_else, other, dialog) = (
    "what stands near it is something else by now",
    "has changed in that place",
    "while a dialog of it is open",
  );
  let happens: [(Happens, [&str; 2]); 4] = [
    (
      |world, window| world.renames(window, "focus", "Delete"),
      [something_else, other],
    ),
    (|_, window| own::disables(window.handle), [dialog; 2]),
    (
      |world, window| world.comes_over_all(window, button("Close")),
      [something_else, other],
    ),
    (
      |world, window| world.comes_above(window, button("Delete")),
      [something_else, other],
    ),
  ];
  for (happens, said) in happens {
    for (is_by_number, said) in [true, false].into_iter().zip(said) {
      let (_own, room) = takes_only_real_input();
      let (target, _) = focus(&room, is_by_number);
      let (world, window) = (room.world.clone(), room.window.clone());
      room.desk.when_sent(move |_, count| {
        if count == 1 {
          happens(&world, &window);
        }
      });
      let refused = room.act(click(target)).unwrap_err().to_string();
      assert!(refused.contains(said), "{is_by_number}: {refused}");
      assert!(room.desk.sent().iter().all(|events| is_only_moved(events)));
    }
  }

  for is_by_number in [true, false] {
    let (_own, room) = takes_only_real_input();
    let (target, at) = focus(&room, is_by_number);
    comes_only_with_the_mouse(&room, at);
    let refused = why(room.act(click(target)));
    assert!(refused.contains(COMES_WITH_THE_MOUSE), "{is_by_number}: {refused}");
    assert!(room.desk.sent().iter().all(|events| is_only_moved(events)));

    // By another name it can be another one. A point is meant whatever stands there.
    let (_own, room) = takes_only_real_input();
    let (target, at) = focus(&room, is_by_number);
    let (world, window, is_there) = (room.world.clone(), room.window.clone(), Cell::new(false));
    room.desk.when_sent(move |desk, _| {
      let is_over = desk.is_at() == at;
      match (is_there.replace(is_over), is_over) {
        (false, true) => world.renames(&window, "focus", "focus Delete"),
        (true, false) => world.renames(&window, "focus Delete", "focus"),
        _ => {}
      }
    });
    let went = room.act(click(target));
    let sent = room.desk.sent();
    if is_by_number {
      let refused = why(went);
      assert!(refused.contains(COMES_WITH_THE_MOUSE), "{refused}");
      assert!(sent.iter().all(|events| is_only_moved(events)));
      continue;
    }
    assert_eq!(went.unwrap().way, Way::Real);
    assert_eq!(sent[..3], [at, THEIR_POINT, at].map(|at| vec![Event::Move(at)]));
    assert!(sent[3].contains(&Event::Down(Button::Left)), "{sent:?}");
  }
}

#[test]
fn hands_click_what_the_mouse_only_adds_something_to() {
  let (_own, room) = takes_only_real_input();
  let (target, at) = focus(&room, true);
  let (world, window, is_there) = (room.world.clone(), room.window.clone(), Cell::new(false));
  room.desk.when_sent(move |desk, _| {
    let is_over = desk.is_at() == at;
    match (is_there.replace(is_over), is_over) {
      (false, true) => world.comes_below(&window, button("Delete")),
      (true, false) => world.removes(&window, "Delete"),
      _ => {}
    }
  });
  assert_eq!(room.act(click(target)).unwrap().way, Way::Real);
}

#[test]
fn hands_do_not_click_what_only_the_mouse_brings_up_in_a_control() {
  let (own, room) = takes_only_real_input();
  let at = middle(own.child("draws"));
  let target = room.at(own.child("draws"));
  let Target::Control(number) = target else {
    panic!("{target:?}");
  };
  let (world, handle) = (room.world.clone(), own.handle);
  room.desk.when_sent(move |desk, _| {
    let gets_its_click = (desk.is_at() == at).then(|| "button \"Buy\"".into());
    world.aims(
      number,
      Aim {
        gets_its_click,
        ..own::aim(handle, None, at)
      },
    );
  });
  let refused = why(room.act(click(target)));
  assert!(refused.contains(COMES_WITH_THE_MOUSE), "{refused}");
  let sent = room.desk.sent();
  assert!(sent.contains(&vec![Event::Move(at)]) && sent.iter().all(|events| is_only_moved(events)));
}

#[test]
fn hands_drag_only_what_is_still_there_once_the_mouse_is_over_it() {
  let drag = |from, to| Action::Drag { from, to };
  for is_by_number in [true, false] {
    for is_the_start in [true, false] {
      let (own, room) = takes_only_real_input();
      let (target, at) = focus(&room, is_by_number);
      let other = room.aims(own::aim(own.handle, None, near(own.child("draws"), 200)));
      comes_only_with_the_mouse(&room, at);
      let refused = why(room.act(match is_the_start {
        true => drag(target, other),
        false => drag(other, target),
      }));
      assert!(
        refused.contains(COMES_WITH_THE_MOUSE),
        "{is_by_number} {is_the_start}: {refused}"
      );
      let sent = room.desk.sent();
      assert!(sent.contains(&vec![Event::Move(at)]) && sent.iter().all(|events| is_only_moved(events)));
    }
  }

  // What the mouse over the start brings up over the end is gone once the mouse is there.
  let (own, room) = takes_only_real_input();
  let [start, end] = [5, 200].map(|x| near(own.child("draws"), x));
  let [from, to] = [start, end].map(|point| room.aims(own::aim(own.handle, None, point)));
  let Target::Control(number) = to else {
    panic!("{to:?}");
  };
  let (world, handle) = (room.world.clone(), own.handle);
  room.desk.when_sent(move |desk, _| {
    let is_in_sight = desk.is_at() != start;
    world.aims(
      number,
      Aim {
        is_in_sight,
        ..own::aim(handle, None, end)
      },
    );
  });
  assert_eq!(room.act(drag(from, to)).unwrap().way, Way::Real);
  let sent = room.desk.sent();
  assert_eq!(
    sent[..4],
    [end, start, THEIR_POINT, start].map(|at| vec![Event::Move(at)])
  );
  assert_eq!(sent[4], [Event::Move(start), Event::Down(Button::Left)]);
}

#[test]
fn hands_follow_a_control_that_has_moved_since_the_mouse_is_over_it() {
  let (own, room) = takes_only_real_input();
  let [before, now] = [5, 200].map(|x| near(own.child("draws"), x));
  let target = room.aims(own::aim(own.handle, None, before));
  let Target::Control(number) = target else {
    panic!("{target:?}");
  };
  let (world, handle) = (room.world.clone(), own.handle);
  room.desk.when_sent(move |_, count| {
    if count == 1 {
      world.aims(number, own::aim(handle, None, now));
    }
  });
  // What lights up at the other place is no answer either.
  room.world.watch(&room.window, String::new);
  assert_eq!(room.act(click(target)), done(Way::Real, false));
  let sent = room.desk.sent();
  let [first, second, clicked, _] = &sent[..] else {
    panic!("{sent:?}");
  };
  assert_eq!(
    (&first[..], &second[..]),
    (&[Event::Move(before)][..], &[Event::Move(now)][..])
  );
  assert_eq!(clicked[0], Event::Move(now));
}

#[test]
fn hands_click_on_nothing_that_never_comes_to_rest() {
  let (own, room) = takes_only_real_input();
  let draws = own.child("draws");
  let target = room.aims(own::aim(own.handle, None, near(draws, 5)));
  let Target::Control(number) = target else {
    panic!("{target:?}");
  };
  let (world, handle) = (room.world.clone(), own.handle);
  room.desk.when_sent(move |_, count| {
    let further = near(draws, 5 + 10 * count as i32);
    world.aims(number, own::aim(handle, None, further));
  });
  let to = room.at(draws);
  for action in [click(target), Action::Drag { from: to, to: target }] {
    assert_eq!(room.act(action), Err(Trouble::Changed));
  }
  assert!(room.desk.sent().iter().all(|events| is_only_moved(events)));
}

#[test]
fn hands_go_by_the_colours_of_a_place_only_without_the_mouse_over_it() {
  let pace = Pace {
    window_shows_action: Duration::from_millis(100),
    ..PACE
  };
  let when = [(None, true), (Some(0), false), (Some(1), false)];
  // A drag is over its end first.
  let actions = [(false, 0), (true, 1)];
  let all = actions.into_iter().flat_map(|action| when.map(|when| (action, when)));
  for ((is_drag, before), (changes_after, is_done)) in all {
    let (own, room) = takes_only_real_input();
    // Nothing that the app would tell of is there.
    let place = Point { x: 300, y: 300 };
    let at = Point {
      x: room.window.place.x + place.x,
      y: room.window.place.y + place.y,
    };
    let (desk, drawn) = (room.desk.clone(), Rc::new(Cell::new("a map")));
    let shown = drawn.clone();
    room
      .world
      .is_drawn(&room.window, move || format!("{} {}", shown.get(), desk.is_at() == at));
    room.world.watch(&room.window, String::new);
    let seen = room.world.look().unwrap().mark(&room.window).unwrap();
    let from = Target::Point { at: place, seen };
    let action = match is_drag {
      true => Action::Drag {
        from,
        to: room.at(own.child("draws")),
      },
      false => click(from),
    };
    room.desk.when_sent(move |_, count| {
      if changes_after.is_some_and(|after| count == before + 1 + after) {
        drawn.set("another map");
      }
    });
    let mut hand = begin_on(&room.call, Box::new(room.desk.clone()), pace).unwrap();
    let went = room.act_with(&mut *hand, action.clone());
    let sent = room.desk.sent();
    match is_done {
      true => {
        assert_eq!(went, done(Way::Real, false), "{action}");
        let looks = [at, THEIR_POINT, at].map(|at| vec![Event::Move(at)]);
        assert_eq!(sent[before..before + 3], looks);
        let does = &sent[before + 3];
        assert!(
          does.starts_with(&[Event::Move(at), Event::Down(Button::Left)]),
          "{sent:?}"
        );
      }
      false => {
        let why = went.unwrap_err().to_string();
        assert_eq!(why, Trouble::Changed.to_string(), "{action} {changes_after:?}");
        assert!(sent.iter().all(|events| is_only_moved(events)));
      }
    }
  }
}

#[test]
fn hands_know_what_was_before_also_in_a_window_that_moves_for_a_long_time() {
  let (own, room) = ticks();
  let check = own.child("check");
  let began = Instant::now();
  room.world.watch(&room.window, move || {
    let moves = began.elapsed().min(Duration::from_secs(1)).as_nanos();
    format!("{moves} {}", ask(check, 0xF0, 0, 0))
  });
  room.world.keeps_only_so_many_marks(1);
  let press = Action::Press(room.control(check));
  assert_eq!(room.act(press), done(Way::Message, true));
}

#[test]
fn hands_do_not_make_a_double_click_of_two() {
  let (own, room) = takes_only_real_input();
  let target = room.at(own.child("draws"));
  let when = Rc::new(RefCell::new(Vec::new()));
  let notes = when.clone();
  room.desk.when_sent(move |desk, _| {
    if desk.sent().last().unwrap().contains(&Event::Down(Button::Left)) {
      notes.borrow_mut().push(Instant::now());
    }
  });
  let mut hand = room.hand();
  for _ in 0..2 {
    room.act_with(&mut *hand, click(target)).unwrap();
  }
  // SAFETY: it only asks for a setting.
  let longest = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
  assert!(when.borrow()[1] - when.borrow()[0] >= longest);
}

#[test]
fn hands_press_no_key_that_belongs_to_windows() {
  let (own, room) = takes_only_real_input();
  for said in [
    "win+r",
    "win",
    "Meta+Tab",
    "ctrl+win+d",
    "alt+tab",
    "alt+shift+tab",
    "alt+esc",
    "ctrl+esc",
    "ctrl+shift+escape",
    "ctrl+alt+del",
    "alt+ctrl+delete",
  ] {
    assert!(why(room.act(key(said))).contains("belongs to Windows"), "{said}");
  }
  for (said, names) in [
    ("ctrl+shift", "Name the one to press"),
    ("printscreen", "`ctrl+shift+s`"),
    ("f25", "f1 to f24"),
    ("", "Known are"),
    ("enter+s", "cannot be held"),
  ] {
    let refused = why(room.act(key(said)));
    assert!(refused.contains(names), "{said}: {refused}");
  }
  let held = |keys: &str| Action::Click {
    target: room.at(own.child("draws")),
    button: Button::Left,
    times: 1,
    keys: keys.into(),
  };
  assert!(why(room.act(held("win"))).contains("belongs to Windows"));
  assert!(why(room.act(held("ctrl+s"))).contains("cannot be held"));
  assert!(why(room.act(write("a\u{3}"))).contains("cannot be seen"));
  assert!(room.desk.sent().is_empty() && room.did().is_empty());

  let mut hand = room.hand();
  for (said, held, pressed) in [
    ("esc", vec![], VK_ESCAPE),
    ("Ctrl + Shift + Left", vec![VK_CONTROL, VK_SHIFT], VK_LEFT),
    ("shift+tab", vec![VK_SHIFT], VK_TAB),
    ("ctrl+7", vec![VK_CONTROL], VIRTUAL_KEY(0x37)),
    ("f12", vec![], VIRTUAL_KEY(0x7B)),
  ] {
    room.act_with(&mut *hand, key(said)).unwrap();
    let press: Vec<_> = held.iter().copied().chain([pressed]).map(Event::Press).collect();
    let lift = [pressed].into_iter().chain(held.iter().rev().copied());
    let lift: Vec<_> = lift.map(Event::Lift).collect();
    assert!(room.desk.sent().ends_with(&[press, lift]), "{said}");
  }
}

#[test]
fn hands_refuse_a_window_that_cannot_be_used() {
  let (own, room) = takes_only_real_input();
  let target = room.at(own.child("draws"));
  assert!(
    why(room.act(Action::Click {
      target,
      button: Button::Left,
      times: 9,
      keys: String::new()
    }))
    .contains("three")
  );
  assert!(why(room.act(write(""))).contains("nothing to do"));
  room.desk.refuses(Trouble::Refused("The screen is locked.".into()));
  for action in [click(target), Action::Press(target), key("x")] {
    assert_eq!(why(room.act(action)), "The screen is locked.");
  }
  assert!(room.desk.sent().is_empty() && room.did().is_empty());

  let (own, room) = takes_only_real_input();
  let target = room.at(own.child("draws"));
  own.hangs();
  let began = Instant::now();
  assert_eq!(room.act(click(target)), Err(Trouble::Hangs { app: "Notes".into() }));
  assert!(began.elapsed() < Duration::from_secs(9), "{:?}", began.elapsed());

  let (own, room) = takes_only_real_input();
  let target = room.at(own.child("draws"));
  own.holds_up();
  assert_eq!(room.act(click(target)), done(Way::Real, true));
  drop(own);
  assert_eq!(room.act(click(target)), Err(Trouble::Closed));
}

#[test]
fn hands_bring_a_minimized_window_back_and_not_to_the_front() {
  let own = Own::new(vec![child("check", w!("BUTTON"), 0x3, 0)]);
  let room = Room::new(own.handle);
  let (window, check) = (own.handle, own.child("check"));
  room
    .world
    .watch(&room.window, move || ask(check, 0xF0, 0, 0).to_string());
  // SAFETY: the window is of this test.
  let minimize = || unsafe { ShowWindow(window.into(), SW_SHOWMINNOACTIVE) }.as_bool();
  // SAFETY: as above, and the second only asks.
  let state = || unsafe {
    (
      IsIconic(window.into()).as_bool(),
      GetForegroundWindow() == window.into(),
    )
  };
  let target = room.control(check);
  minimize();
  assert_eq!(state(), (true, false));
  room.hand().restore(&room.window).unwrap();
  assert_eq!(state(), (false, false));
  minimize();
  assert_eq!(room.act(Action::Press(target)), done(Way::Message, true));
  assert_eq!((state(), ask(check, 0xF0, 0, 0)), ((false, false), 1));
  let did = room.did();
  let did: Vec<_> = did.iter().map(|did| &*did.what).collect();
  assert!(matches!(did[..], ["restore", "restore", _]), "{did:?}");
}

#[test]
fn hands_wait_until_a_window_has_settled_but_not_for_good() {
  let (_own, room) = takes_only_real_input();
  let (world, window) = (room.world.clone(), room.window.clone());
  let mut look = room.world.look().unwrap();
  let began = Instant::now();
  let settles = began + Duration::from_millis(400);
  world.watch(&window, move || {
    Instant::now()
      .min(settles)
      .duration_since(began)
      .as_millis()
      .to_string()
  });
  room.hand().settle(&mut *look, &window).unwrap();
  let took = began.elapsed();
  assert!((500..3000).contains(&took.as_millis()), "{took:?}");

  let began = Instant::now();
  world.watch(&window, move || began.elapsed().as_nanos().to_string());
  room.hand().settle(&mut *look, &window).unwrap();
  let took = began.elapsed().as_secs();
  assert!((4..9).contains(&took), "{took}");
  world.closes(&window);
  assert_eq!(room.hand().settle(&mut *look, &window), Err(Trouble::Closed));
}

#[test]
fn hands_see_a_window_quiet_for_long_enough_also_if_the_first_picture_was_slow() {
  let (_own, room) = takes_only_real_input();
  let mut look = room.world.look().unwrap();
  let taken: Rc<RefCell<Vec<Instant>>> = Rc::default();
  let takes = taken.clone();
  room.world.watch(&room.window, move || {
    if takes.borrow().is_empty() {
      thread::sleep(Duration::from_millis(300));
    }
    takes.borrow_mut().push(Instant::now());
    String::new()
  });
  room.hand().settle(&mut *look, &room.window).unwrap();
  let taken = taken.borrow();
  let quiet = *taken.last().unwrap() - taken[0];
  assert!(quiet >= Duration::from_millis(200), "{quiet:?}");
}

#[test]
fn hands_rest_after_a_choice_until_an_app_has_filled_in_what_belongs_to_it() {
  let own = Own::new(vec![child("combo", w!("COMBOBOX"), 0x3, 0)]);
  let combo = own.child("combo");
  for item in ["Dahl", "Zeck"] {
    ask_with(combo, CB_ADDSTRING, 0, item);
  }
  let room = Room::new(own.handle);
  let since_chosen: Rc<RefCell<Vec<Instant>>> = Rc::default();
  let seen = since_chosen.clone();
  room.world.watch(&room.window, move || {
    let chosen = ask(combo, CB_GETCURSEL, 0, 0);
    if chosen == 1 {
      seen.borrow_mut().push(Instant::now());
    }
    chosen.to_string()
  });
  let zeck = Action::Set {
    target: room.control(combo),
    value: "Zeck".into(),
  };
  assert_eq!(room.act(zeck), done(Way::Message, true));
  let seen = since_chosen.borrow();
  let quiet = *seen.last().unwrap() - seen[0];
  assert!(quiet >= Duration::from_millis(200), "{quiet:?}");
}

#[test]
fn hands_put_an_app_back_that_comes_to_the_front_by_itself() {
  let made = Rc::new(Made::forms());
  let room = Room::new(made.handles["form"]);
  let (desk, form, hears) = (room.desk.clone(), room.window.handle, made.clone());
  room.world.watch(&room.window, move || {
    if hears.said().contains(&"clicked".into()) && desk.brought().is_empty() {
      desk.comes_to_the_front(form);
    }
    hears.said().len().to_string()
  });
  room.act(Action::Press(room.control(made.handles["button"]))).unwrap();
  assert_eq!(
    (room.desk.brought(), room.desk.is_in_front()),
    (vec![persons()], Some(persons()))
  );
}

struct Finds {
  world: MadeUp,
  finds: Box<dyn Fn() -> Option<Handle>>,
  when_watched: Box<dyn Fn(Handle)>,
}

impl Look for Finds {
  fn works_for(&mut self, who: &Who, stop: &Stop, sees: bool) {
    self.world.works_for(who, stop, sees);
  }

  fn go_on_after(&mut self, last: u32) {
    self.world.go_on_after(last);
  }

  fn hold(&mut self, marks: HashSet<Mark>) {
    self.world.hold(marks);
  }

  fn windows(&mut self, app: &Allowed) -> Result<Vec<Window>, Trouble> {
    let handle = (self.finds)();
    let known = self.world.windows(app)?;
    if let (Some(handle), []) = (handle, &known[..]) {
      let window = Window {
        handle,
        app: (**app).clone(),
        title: String::new(),
        place: place(handle),
        scale: 1.0,
        minimized: false,
      };
      self.world.has_window(window, []);
    }
    self.world.windows(app)
  }

  fn is_of(&mut self, app: &App, window: Handle) -> Result<bool, Trouble> {
    self.world.is_of(app, window)
  }

  fn apps(&mut self) -> Result<Vec<App>, Trouble> {
    self.world.apps()
  }

  fn app(&mut self, name: &str) -> Result<App, Trouble> {
    Look::app(&mut self.world, name)
  }

  fn look(&mut self, window: &Window, wanted: &Wanted) -> Result<Seen, Trouble> {
    Look::look(&mut self.world, window, wanted)
  }

  fn knows(&self, window: &Window, number: u32) -> Result<(), Trouble> {
    self.world.knows(window, number)
  }

  fn since(&mut self, window: &Window, seen: Option<Mark>) -> Result<Since, Trouble> {
    self.world.since(window, seen)
  }

  fn mark(&mut self, window: &Window) -> Result<Mark, Trouble> {
    self.world.mark(window)
  }

  fn has_moved(&mut self, window: &Window) -> Result<bool, Trouble> {
    (self.when_watched)(window.handle);
    self.world.has_moved(window)
  }

  fn has_changed(&mut self, window: &Window, since: Mark) -> Result<bool, Trouble> {
    self.world.has_changed(window, since)
  }

  fn will_write(&mut self, window: &Window, target: Target) -> Result<Option<u32>, Trouble> {
    self.world.will_write(window, target)
  }

  fn has_written(&mut self, window: &Window, field: u32, text: &str, replaces_all: bool) -> Result<(), Trouble> {
    self.world.has_written(window, field, text, replaces_all)
  }

  fn last_place(&self, window: &Window, target: Target) -> Option<(Handle, Point)> {
    self.world.last_place(window, target)
  }

  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    self.world.aim(window, target)
  }
}

#[test]
fn hands_start_an_app_that_does_not_end_with_them() {
  let own = Own::new(Vec::new());
  let room = Room::new(own.handle);
  let folder = tempfile::tempdir().unwrap();
  let title = format!("simpleharness test {}", std::process::id());
  let shows = include_str!("hands_act/starts.cs").replace("TITLE", &title);
  let nothing = "static class Nothing { static void Main() { System.Threading.Thread.Sleep(3000); } }";
  let app = |program: &Path| {
    let program = Program::File(program.to_str().unwrap().into());
    let app = App {
      name: "Starts".into(),
      program,
      signer: None,
    };
    room.call.app(app).unwrap()
  };
  let mut look = Finds {
    world: room.world.clone(),
    finds: Box::new(move || own::titled(&title)),
    when_watched: Box::new(|_| {}),
  };

  let gone = room.hand().start(&mut look, &app(Path::new(r"C:\gone\gone.exe")));
  assert!(matches!(gone, Err(Trouble::Refused(why)) if why.contains("not installed any more")));
  assert!(room.did().is_empty());
  let starts = Told::Starts { app: "Starts".into() };
  assert_eq!(room.listening.told.take(), [starts.clone(), Told::Rests]);

  let shows = app(&compile(folder.path(), "shows", &shows, &[]));
  // It comes to the front only some time after its window is there.
  let desk = room.desk.clone();
  look.when_watched = Box::new(move |window| {
    if desk.brought().is_empty() {
      desk.person_clicks(persons());
      desk.comes_to_the_front(window);
    }
  });
  room.hand().start(&mut look, &shows).unwrap();
  assert_eq!(room.desk.brought(), [persons()]);
  let window = look.windows(&shows).unwrap().remove(0);
  let ends = own::Ends(window.handle);
  let uses = Told::Uses {
    window: window.handle.0 as i64,
    app: "Starts".into(),
  };
  assert_eq!(room.listening.told.take(), [starts.clone(), uses]);
  assert_eq!(own::program_of_the_parent(window.handle), "explorer.exe");
  let start = Did {
    app: "Starts".into(),
    what: "start".into(),
    done: None,
  };
  assert_eq!(room.did(), [start]);
  drop(ends);

  let nothing = app(&compile(folder.path(), "nothing", nothing, &[]));
  let pace = Pace {
    app_shows_window: Duration::from_secs(2),
    ..PACE
  };
  let mut hand = begin_on(&room.call, Box::new(room.desk.clone()), pace).unwrap();
  look.world = MadeUp::new();
  let none = hand.start(&mut look, &nothing);
  assert!(matches!(none, Err(Trouble::Refused(why)) if why.contains("no window for 2 seconds")));
  assert_eq!(room.listening.told.take(), [starts, Told::Rests]);
}
