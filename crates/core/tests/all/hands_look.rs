use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use image::RgbImage;
use simpleharness_core::hands::look::Tree;
use simpleharness_core::hands::look::text::{changes, numbered, only_the_pixels_differ};
use simpleharness_core::hands::{
  Aim, Allowed, App, Area, Call, Control, Handle, Largest, Look, Mark, Offer, Picture, Point, Program, Seen, Stands,
  Stop, Target, Tells, Trouble, Wanted, Window, look,
};
use simpleharness_core::question::Who;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::UI::Accessibility::{IUIAutomationSelectionItemPattern, UIA_SelectionItemPatternId};
use windows::Win32::UI::Controls::{
  DTM_SETFORMATW, DTS_SHOWNONE, EM_LINESCROLL, ICC_DATE_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
  TBM_SETPOS, TBM_SETRANGEMAX, TRACKBAR_CLASS,
};
use windows::Win32::UI::HiDpi::{
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_UNAWARE, SetProcessDpiAwarenessContext,
  SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
  CB_SHOWDROPDOWN, ES_MULTILINE, FindWindowW, GetShellWindow, LB_DELETESTRING, LB_INSERTSTRING, LB_SETTOPINDEX,
  WM_SETTEXT, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

use crate::support::windows::{Listening, marks_as_showing_an_agent};

mod apart;
mod covered;
mod made;

const MINUTE: Duration = Duration::from_secs(60);
const LARGEST: Largest = Largest {
  side: 4000,
  pixels: 16_000_000,
};
const CORNER: Point = Point { x: 100, y: 100 };

struct Stage {
  look: Box<dyn Look>,
  call: Call,
  sees: bool,
  read: HashMap<Mark, Rc<Tree>>,
}

struct Changed {
  text: String,
  mark: Mark,
}

impl Stage {
  fn new() -> Self {
    // SAFETY: this process has asked nothing of Windows yet that would depend on it.
    unsafe {
      SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap();
      CoIncrementMTAUsage().unwrap();
    }
    Self {
      look: look::begin().unwrap(),
      call: Rc::new(Listening::default()).call(MINUTE),
      sees: true,
      read: HashMap::new(),
    }
  }

  fn windows(&mut self, app: &App) -> Vec<Window> {
    let app: Allowed = self.call.app(app.clone()).unwrap();
    self.look.windows(&app).unwrap()
  }

  fn window(&mut self, app: &App, handle: Handle) -> Window {
    let mut windows = self.windows(app).into_iter();
    windows.find(|window| window.handle == handle).unwrap()
  }

  fn own(&mut self, handle: Handle) -> Window {
    self.window(&own(), handle)
  }

  fn look_at(&mut self, window: &Window, wanted: &Wanted) -> Seen {
    let began = Instant::now();
    loop {
      match self.look.look(window, wanted) {
        // On a busy computer an app is slow for a moment.
        Err(Trouble::Hangs { .. }) if began.elapsed() < MINUTE => {}
        seen => {
          let seen = seen.unwrap();
          self.read.insert(seen.mark, seen.tree.clone());
          return seen;
        }
      }
    }
  }

  /// On a busy computer the first look at an app comes back with half of it.
  fn look_until_all_is_read(&mut self, window: &Window, wanted: &Wanted) -> Seen {
    let began = Instant::now();
    loop {
      let seen = self.look_at(window, wanted);
      if seen.tells != Tells::Part {
        return seen;
      }
      assert!(began.elapsed() < MINUTE, "it is never read to its end:\n{}", seen.text);
    }
  }

  fn see(&mut self, window: &Window) -> Seen {
    self.look_until_all_is_read(window, &Wanted::default())
  }

  fn see_inside(&mut self, window: &Window, number: u32) -> Seen {
    let wanted = Wanted {
      inside: Some(number),
      ..Wanted::default()
    };
    self.look_until_all_is_read(window, &wanted)
  }

  fn aim(&mut self, window: &Window, target: Target) -> Result<Aim, Trouble> {
    let began = Instant::now();
    loop {
      match self.look.aim(window, target) {
        // A busy computer can have had no time for all of it.
        Err(Trouble::Refused(why) | Trouble::Renumbered(why)) if !has_all(&why) && began.elapsed() < MINUTE => {}
        aim => return aim,
      }
    }
  }

  fn picture(&mut self, window: &Window, largest: Largest) -> (Seen, RgbImage) {
    let wanted = Wanted {
      picture: Some(largest),
      ..Wanted::default()
    };
    let seen = self.look_until_all_is_read(window, &wanted);
    let Picture { image, width, height } = seen.picture.as_ref().unwrap();
    let image = image::load_from_memory(&image.bytes).unwrap().into_rgb8();
    assert_eq!(image.dimensions(), (*width, *height));
    (seen, image)
  }

  fn since(&mut self, window: &Window, seen: Mark) -> String {
    let began = Instant::now();
    loop {
      let since = self.changed(window, seen).text;
      if has_all(&since) {
        return since;
      }
      assert!(began.elapsed() < MINUTE, "it is never read to its end:\n{since}");
    }
  }

  /// What an app tells of itself comes before it is drawn, and one that has just started can take too long for all of it.
  fn settle(&mut self, window: &Window) -> Seen {
    self.settle_when(window, |_| true)
  }

  fn settle_when(&mut self, window: &Window, ready: impl Fn(&Seen) -> bool) -> Seen {
    let began = Instant::now();
    loop {
      let seen = self.see(window);
      thread::sleep(Duration::from_millis(100));
      if ready(&seen) && has_all(&seen.text) && !self.look.has_changed(window, seen.mark).unwrap() {
        return seen;
      }
      assert!(began.elapsed() < MINUTE, "it does not come to rest:\n{}", seen.text);
    }
  }

  fn until(&mut self, window: &Window, seen: Mark, text: &str) -> String {
    let began = Instant::now();
    loop {
      let since = self.since_until(window, seen, text).text;
      if has_all(&since) {
        return since;
      }
      assert!(began.elapsed() < MINUTE, "it is never read to its end:\n{since}");
    }
  }

  /// The button of a list fades back after the list has closed.
  fn is_again_as(&mut self, window: &Window, seen: Mark) {
    let began = Instant::now();
    loop {
      let since = self.since(window, seen);
      if since.is_empty() {
        return;
      }
      assert!(began.elapsed() < MINUTE, "it does not become what it was:\n{since}");
      thread::sleep(Duration::from_millis(20));
    }
  }

  fn changed(&mut self, window: &Window, seen: Mark) -> Changed {
    let since = self.look.since(window, Some(seen)).unwrap();
    let mut text = changes(&self.read[&seen], &since.tree, &HashMap::new(), 6000);
    if text.is_empty() && since.looks_different {
      text = only_the_pixels_differ(self.sees);
    }
    self.read.insert(since.mark, since.tree);
    Changed { text, mark: since.mark }
  }

  fn since_until(&mut self, window: &Window, seen: Mark, text: &str) -> Changed {
    let began = Instant::now();
    loop {
      let since = self.changed(window, seen);
      if since.text.contains(text) {
        return since;
      }
      assert!(began.elapsed() < MINUTE, "{text} does not come:\n{}", since.text);
      thread::sleep(Duration::from_millis(20));
    }
  }
}

fn has_all(text: &str) -> bool {
  ![
    "missing",
    "could not be read",
    "ot read to its end",
    "what could be read",
  ]
  .iter()
  .any(|note| text.contains(note))
}

fn own() -> App {
  let file = env::current_exe().unwrap();
  App {
    name: "Test".into(),
    program: Program::File(file.to_string_lossy().into_owned()),
    signer: None,
  }
}

fn power_shell() -> App {
  let system = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");
  let file = system
    .join(r"WindowsPowerShell\v1.0\powershell.exe")
    .canonicalize()
    .unwrap();
  App {
    name: "Windows PowerShell".into(),
    program: Program::File(file.to_string_lossy().trim_start_matches(r"\\?\").into()),
    signer: None,
  }
}

fn number(seen: &Seen, name: &str) -> u32 {
  let mut controls = seen.controls.iter();
  let found = controls.find(|control| control.name == name);
  found
    .unwrap_or_else(|| panic!("there is no {name}:\n{}", seen.text))
    .number
}

fn has_lines(text: &str, lines: &[&str]) {
  // A busy computer makes every app slow, and then any line can end with this.
  let of_a_quick_app = text
    .replace(" (not read to its end)", "")
    .replace(", not read to its end", "");
  let mut all = of_a_quick_app.lines().map(|line| {
    let line = line.trim_start();
    let line = line.trim_start_matches(|sign: char| sign.is_ascii_digit()).trim_start();
    let (body, suffix) = line
      .strip_suffix(" out of sight")
      .map_or((line, ""), |body| (body, " out of sight"));
    let body = body
      .rsplit_once(" [")
      .filter(|(_, hint)| hint.ends_with(']'))
      .map_or(body, |(text, _)| text);
    format!("{body}{suffix}")
  });
  for line in lines {
    assert!(
      all.any(|other| other == *line),
      "{line} is not there, or too early:\n{text}"
    );
  }
}

#[test]
fn look_lists_the_controls_of_a_window() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_lists_the_controls_of_a_window") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  assert_eq!(window.title, "a.txt");
  let seen = stage.see(&window);
  assert!(seen.text.contains("button \"Save\" [press]"), "{}", seen.text);
  assert!(!seen.text.contains("button \"Send\" (disabled) ["), "{}", seen.text);
  has_lines(
    &seen.text,
    &[
      "window \"a.txt\"",
      "field \"Name\" = \"Ada\"",
      "field \"Password\" (password)",
      "button \"Save\"",
      "checkbox \"Remember\" (not ticked)",
      "button \"Send\" (disabled)",
      "combobox \"Colour\" = \"Green\" (closed)",
      "list \"Rows\" (scrolls, at 0 %)",
      "list item \"Row 1\"",
      "list item \"Row 5\"",
    ],
  );
  assert!(
    !seen.text.contains("Row 20") && !seen.text.contains("text \"Name\""),
    "{}",
    seen.text
  );
  let rows = number(&seen, "Rows");
  assert!(
    seen.text.contains(&format!("more out of sight, look inside {rows}")),
    "{}",
    seen.text
  );
  let inside = stage.see_inside(&window, rows);
  has_lines(
    &inside.text,
    &["list item \"Row 1\"", "list item \"Row 40\" out of sight"],
  );
  // It only stands near the list.
  let is_numbered = numbered(&inside.text).any(|(_, line)| line.contains("\"Send\""));
  assert!(inside.text.contains("\"Send\"") && !is_numbered, "{}", inside.text);
  assert!(!inside.text.contains("\"Save\""), "{}", inside.text);

  let dates = made::made(|| {
    // SAFETY: the settings live until Windows registers the class.
    assert!(
      unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
          dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
          dwICC: ICC_DATE_CLASSES,
        })
      }
      .as_bool()
    );
    let window = made::window("Dates", CORNER, (400, 250), None);
    for (y, format, style) in [
      (10, "yyyy-MM-dd", 0),
      (60, "MM/dd/yyyy", 0),
      (110, "yyyy-MM-dd", DTS_SHOWNONE),
    ] {
      let date = made::child(window, "SysDateTimePick32", "", style as i32, [10, y, 250, 32]);
      made::send_text(date, DTM_SETFORMATW, 0, format);
    }
    window
  });
  let window = stage.own(dates);
  let seen = stage.see(&window);
  let dates: Vec<_> = seen.controls.iter().filter(|c| c.kind == "date").collect();
  assert_eq!(dates.len(), 1, "{}", seen.text);
  assert!(dates[0].offers.contains(&Offer::Set));
  assert!(dates[0].value.as_ref().unwrap().parse::<jiff::civil::Date>().is_ok());
}

#[test]
fn look_counts_no_window_that_shows_an_agent() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_counts_no_window_that_shows_an_agent") {
    return;
  }
  let mut stage = Stage::new();
  let [window, sign] =
    [100, 500].map(|x| made::made(move || made::window("a.txt", Point { x, y: 100 }, (300, 200), None)));
  let handles = |stage: &mut Stage| -> HashSet<Handle> {
    let windows = stage.windows(&own());
    windows.iter().map(|window| window.handle).collect()
  };
  assert_eq!(handles(&mut stage), [window, sign].into());
  marks_as_showing_an_agent(sign);
  assert_eq!(handles(&mut stage), [window].into());
}

#[test]
fn look_knows_where_something_was_without_a_word_to_the_app() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_knows_where_something_was_without_a_word_to_the_app") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.see(&window);
  let save = Target::Control(number(&seen, "Save"));
  let aim = stage.aim(&window, save).unwrap();
  assert_eq!(stage.look.last_place(&window, save), Some((aim.handle, aim.point)));
  let rows = number(&seen, "Rows");
  let inside = stage.see_inside(&window, rows);
  let hidden = numbered(&inside.text).find(|(_, line)| line.contains("\"Row 40\""));
  let hidden = hidden.unwrap_or_else(|| panic!("{}", inside.text)).0;
  assert_eq!(stage.look.last_place(&window, Target::Control(hidden)), None);
  assert_eq!(stage.look.last_place(&window, Target::Focus), None);

  let (seen, picture) = stage.picture(&window, LARGEST);
  let point = Target::Point {
    at: Point {
      x: picture.width() as i32 / 2,
      y: picture.height() as i32 / 2,
    },
    seen: seen.mark,
  };
  let aim = stage.aim(&window, point).unwrap();
  assert_eq!(stage.look.last_place(&window, point).unwrap().1, aim.point);
}

#[test]
fn look_never_reads_a_password() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_never_reads_a_password") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.see(&window);
  let number = number(&seen, "Password");
  let field = seen.controls.iter().find(|control| control.number == number).unwrap();
  assert!(field.is_password && field.value.is_none());
  let inside = stage.see_inside(&window, number);
  let aim = stage.aim(&window, Target::Control(number)).unwrap();
  let said = format!("{seen:?} {inside:?} {:?}", aim.control);
  assert!(!said.contains("secret") && said.contains("Ada"), "{said}");
}

#[test]
fn look_keeps_the_number_of_a_control() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_keeps_the_number_of_a_control") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let before = stage.see(&window);
  made::send(made.rows, LB_DELETESTRING, 1, 0);
  made::send_text(made.rows, LB_INSERTSTRING, 0, "Row 0");
  let after = stage.see(&window);
  for name in ["a.txt", "Name", "Save", "Row 3", "Row 4"] {
    assert_eq!(number(&before, name), number(&after, name), "{name}:\n{}", after.text);
  }
  let since = stage.since(&window, before.mark);
  // By their IDs these are the first and the second row and nothing else.
  for (was, is) in [("Row 1", "Row 0"), ("Row 2", "Row 1")] {
    let (was, new) = (number(&before, was), number(&after, is));
    assert!(before.controls.iter().all(|control| control.number != new));
    assert!(since.contains(&format!("{new} list item \"{is}\"")), "{since}");
    let other = stage.aim(&window, Target::Control(was)).unwrap_err();
    assert!(
      matches!(&other, Trouble::Renumbered(why) if why.contains(&format!("So {was} is {new} now"))),
      "{other}"
    );
  }
  assert!(!since.contains("Row 3") && !since.contains("Gone"), "{since}");
}

#[test]
fn look_seeks_a_text_also_where_it_does_not_show_it() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_seeks_a_text_also_where_it_does_not_show_it") {
    return;
  }
  let mut stage = Stage::new();
  let lines = |count: usize, end: &str| "a line of the text\r\n".repeat(count) + end;
  let longer_than_is_kept = 10_000;
  let [text, rich] = ["the old name", "the rich end"].map(|end| lines(longer_than_is_kept, end));
  let (handle, [field, rich, ready, below, _]) = made::made(move || {
    // SAFETY: it only makes a class of windows known.
    unsafe { LoadLibraryW(w!("riched20.dll")) }.unwrap();
    let window = made::window("form", CORNER, (400, 300), None);
    let add = |class, text, style, place| made::child(window, class, text, style, place);
    let controls = [
      add("EDIT", "", ES_MULTILINE, [10, 80, 150, 100]),
      add("RICHEDIT20W", "", ES_MULTILINE, [170, 80, 150, 100]),
      add("STATIC", "Ready", 0, [10, 10, 100, 24]),
      add("STATIC", "Uploading 3 files", 0, [10, 700, 200, 24]),
      add("STATIC", "Without a size", 0, [10, 40, 0, 0]),
    ];
    made::send_text(controls[0], WM_SETTEXT, 0, &text);
    made::send_text(controls[1], WM_SETTEXT, 0, &rich);
    (window, controls)
  });
  let window = stage.own(handle);
  let mut seek = |text: &str| {
    let wanted = Wanted {
      sought: Some(text.into()),
      ..Wanted::default()
    };
    let seen = stage.look_until_all_is_read(&window, &wanted);
    let has = |control: &Control| {
      let texts = [Some(&control.name), control.value.as_ref()];
      texts.into_iter().flatten().any(|said| said.contains(text))
    };
    (seen.sought.unwrap(), seen.controls.iter().any(has))
  };
  assert_eq!(seek("Ready"), (Stands::InSight, true));
  assert_eq!(seek("ready").0, Stands::InSight);
  assert_eq!(seek("a line of"), (Stands::InSight, true));
  assert_eq!(seek("Uploading"), (Stands::OutOfSight, false));
  assert_eq!(seek("old name"), (Stands::OutOfSight, false));
  assert_eq!(seek("OLD NAME").0, Stands::OutOfSight);
  assert_eq!(seek("rich end"), (Stands::OutOfSight, false));
  assert_eq!(seek("Without a size").0, Stands::Nowhere);
  assert_eq!(seek("nothing like it").0, Stands::Nowhere);
  made::send_text(below, WM_SETTEXT, 0, "Done");
  made::send_text(field, WM_SETTEXT, 0, &lines(longer_than_is_kept, "the new name"));
  made::send_text(ready, WM_SETTEXT, 0, "Busy");
  for gone in ["Uploading", "old name", "Ready"] {
    assert_eq!(seek(gone), (Stands::Nowhere, false), "{gone}");
  }
  assert_eq!(seek("new name"), (Stands::OutOfSight, false));
  // UI Automation gives only some 4,096 characters of it as its value.
  for field in [field, rich] {
    made::send_text(field, WM_SETTEXT, 0, &lines(1000, "the short name"));
    assert_eq!(seek("short name"), (Stands::InSight, true));
    made::send_text(field, WM_SETTEXT, 0, "");
    assert_eq!(seek("short name"), (Stands::Nowhere, false));
  }
}

#[test]
fn look_compares_two_looks() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_compares_two_looks") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let began = Instant::now();
  let seen = loop {
    let seen = stage.settle(&window);
    // One that lacks something, as on a busy computer, gets a mark of its own.
    if stage.look.mark(&window) == Ok(seen.mark) {
      break seen;
    }
    assert!(
      began.elapsed() < MINUTE,
      "it gets another mark each time:\n{}",
      seen.text
    );
  };
  assert_eq!(stage.since(&window, seen.mark), "");
  assert_eq!(stage.look.has_changed(&window, seen.mark), Ok(false));
  made::send_text(made.name, WM_SETTEXT, 0, "Grace");
  stage.settle_when(&window, |seen| seen.text.contains("field \"Name\" = \"Grace\""));
  let since = stage.since_until(&window, seen.mark, "field \"Name\" = \"Grace\" [set]\n");
  assert_eq!(stage.look.has_changed(&window, seen.mark), Ok(true));
  assert_eq!(stage.since(&window, since.mark), "");
  // An old mark is as good as a new one.
  assert_eq!(stage.since(&window, seen.mark), since.text);
}

#[test]
fn look_sees_menus_and_dropped_lists() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_sees_menus_and_dropped_lists") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.settle(&window);
  made::send(made.colours, CB_SHOWDROPDOWN, 1, 0);
  let since = stage.until(&window, seen.mark, "\"Blue\"");
  has_lines(
    &since,
    &[
      "combobox \"Colour\" = \"Green\" (open)",
      "list item \"Red\"",
      "list item \"Blue\"",
    ],
  );
  let open = stage.settle(&window);
  let blue = Target::Control(number(&open, "Blue"));
  let aim = stage.aim(&window, blue).unwrap();
  assert!(aim.handle != made.window && stage.look.is_of(&own(), aim.handle).unwrap());
  made::send(made.colours, CB_SHOWDROPDOWN, 0, 0);
  let since = stage.since(&window, open.mark);
  assert!(since.contains("Gone: "), "{since}");
  let gone = stage.aim(&window, blue).unwrap_err();
  assert!(
    matches!(&gone, Trouble::Renumbered(why) if why.contains("it is gone")),
    "{gone}"
  );
  stage.is_again_as(&window, seen.mark);

  let (_, before) = stage.picture(&window, LARGEST);
  made::open_a_menu(made.window);
  let since = stage.until(&window, seen.mark, "Open");
  has_lines(&since, &["menu item \"Open\"", "menu item \"Close\""]);
  let (open, picture) = stage.picture(&window, LARGEST);
  let close = Target::Control(number(&open, "Close"));
  let aim = stage.aim(&window, close).unwrap();
  assert!(aim.handle != made.window && stage.look.is_of(&own(), aim.handle).unwrap());
  let place = open
    .controls
    .iter()
    .find(|control| control.name == "Close")
    .unwrap()
    .place;
  let middle = ((place.x + 5) as u32, (place.y + place.height / 2) as u32);
  assert_ne!(
    before.get_pixel(middle.0, middle.1),
    picture.get_pixel(middle.0, middle.1)
  );
}

#[test]
fn look_tells_of_a_dialog() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_tells_of_a_dialog") {
    return;
  }
  let mut stage = Stage::new();
  let first = made::ordinary(CORNER);
  let window = stage.own(first.window);
  let seen = stage.see(&window);
  let dialog = made::made(move || {
    let dialog = made::window("Save as", Point { x: 200, y: 200 }, (400, 300), Some(first.window));
    made::child(dialog, "BUTTON", "Replace", 0, [10, 10, 100, 30]);
    dialog
  });
  let since = stage.since(&window, seen.mark);
  assert_eq!(since, "In front of it is another window of the app now: \"Save as\".\n");
  let seen = stage.see(&window);
  assert!(
    seen
      .text
      .starts_with("In front of it is another window of the app: \"Save as\".\n")
  );
  assert!(!seen.text.contains("Replace"));
  let [free, covered] = ["Save", "Rows"].map(|name| {
    let [aim, _] = aims(&mut stage, &window, &seen, control(&seen, name));
    aim.unwrap().is_in_sight
  });
  assert!(free && !covered);
  let own = stage.own(dialog);
  assert!(stage.see(&own).text.contains("button \"Replace\""));
}

#[test]
fn look_shows_what_an_app_draws_itself() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_shows_what_an_app_draws_itself") {
    return;
  }
  let mut stage = Stage::new();
  let size = (600, 400);
  let handle = made::made(move || made::window("drawn", CORNER, size, None));
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  stage.settle(&window);
  let (seen, picture) = stage.picture(&window, LARGEST);
  assert!(seen.text.contains("Only a picture shows it"), "{}", seen.text);
  assert_eq!(seen.tells, Tells::Nothing);
  assert_eq!(
    (window.place.width as u32, window.place.height as u32),
    picture.dimensions()
  );
  let colours = |picture: &RgbImage| {
    let (width, height) = picture.dimensions();
    [1, 3].map(|quarter| picture.get_pixel(width * quarter / 4, height * 3 / 4).0)
  };
  assert_eq!(colours(&picture), [[255, 0, 0], [255, 255, 255]]);

  let (again, _) = stage.picture(&window, LARGEST);
  assert!(stage.look.same_view(seen.mark, again.mark));
  assert_eq!(seen.picture, again.picture);

  // Something else lies over it.
  let over = made::made(move || made::window("over", CORNER, size, None));
  made::colour(over, made::BLUE);
  let (_, covered) = stage.picture(&window, LARGEST);
  assert!(covered == picture);
  let small = Largest {
    side: 300,
    pixels: 1_000_000,
  };
  let (seen, picture) = stage.picture(&window, small);
  assert!(!stage.look.same_view(again.mark, seen.mark));
  assert_eq!(picture.width().max(picture.height()), 300);
  assert_eq!(colours(&picture), [[255, 0, 0], [255, 255, 255]]);

  let point = |x: u32, y: u32| Target::Point {
    at: Point {
      x: x as i32,
      y: y as i32,
    },
    seen: seen.mark,
  };
  let (width, height) = picture.dimensions();
  let (drawn, white) = (point(width / 4, height * 3 / 4), point(width * 3 / 4, height * 3 / 4));
  let aim = stage.aim(&window, drawn).unwrap();
  assert!((aim.point.x - (window.place.x + window.place.width / 4)).abs() <= 2);
  assert!((aim.point.y - (window.place.y + window.place.height * 3 / 4)).abs() <= 2);
  assert_eq!(aim.handle, handle);
  assert!(matches!(stage.aim(&window, point(width, 0)), Err(Trouble::Refused(_))));

  let area = Area {
    x: width as i32 / 8,
    y: height as i32 * 5 / 8,
    width: width as i32 * 3 / 4,
    height: height as i32 / 4,
  };
  let detail = stage.look_at(
    &window,
    &Wanted {
      picture: Some(LARGEST),
      detail: Some((seen.mark, area)),
      ..Wanted::default()
    },
  );
  let image = image::load_from_memory(&detail.picture.unwrap().image.bytes)
    .unwrap()
    .into_rgb8();
  assert!(image.width() > area.width as u32);
  assert!(!stage.look.same_view(seen.mark, detail.mark));
  assert_eq!(colours(&image), [[255, 0, 0], [255, 255, 255]]);
  let in_detail = Target::Point {
    at: Point {
      x: image.width() as i32 / 6,
      y: image.height() as i32 / 2,
    },
    seen: detail.mark,
  };
  let aimed = stage.aim(&window, in_detail).unwrap().point;
  assert!((aimed.x - aim.point.x).abs() <= 3 && (aimed.y - aim.point.y).abs() <= 3);

  made::keep_from_pictures(over);
  let over = stage.own(over);
  let wanted = Wanted {
    picture: Some(LARGEST),
    ..Wanted::default()
  };
  let kept = stage.look.look(&over, &wanted).unwrap();
  assert!(kept.picture.is_none() && kept.text.starts_with("There is no picture: the app does not let"));

  made::colour(handle, made::GREEN);
  let since = stage.until(&window, seen.mark, "the window looks different");
  assert!(since.contains("Only a picture shows it"), "{since}");
  let (green, _) = stage.picture(&window, small);
  assert!(!stage.look.same_view(seen.mark, green.mark));
  let nobody = Who {
    agent: String::new(),
    helper_of: None,
    helper: None,
    script: None,
  };
  stage.look.works_for(&nobody, &Stop::never(), false);
  stage.sees = false;
  let since = stage.since(&window, seen.mark);
  assert!(
    since.contains("the window looks different") && !since.contains("picture"),
    "{since}"
  );
  let blind = stage.see(&window).text;
  assert!(
    blind.contains("The app tells nothing") && !blind.contains("picture"),
    "{blind}"
  );
  assert_eq!(stage.aim(&window, drawn).unwrap_err(), looks_different());
  assert_eq!(stage.aim(&window, in_detail).unwrap_err(), looks_different());
  assert!(stage.aim(&window, white).is_ok());
}

#[test]
fn look_shows_an_app_that_windows_enlarges() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_shows_an_app_that_windows_enlarges") {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| {
    // SAFETY: it only says how the windows of this thread want to see the monitors.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) };
    let window = made::window("old", CORNER, (400, 300), None);
    made::child(window, "BUTTON", "Save", 0, [250, 100, 100, 100]);
    window
  });
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  stage.settle(&window);
  let (seen, picture) = stage.picture(&window, LARGEST);
  let (width, height) = picture.dimensions();
  assert_eq!((window.place.width as u32, window.place.height as u32), (width, height));
  assert_eq!(picture.get_pixel(width / 4, height - height / 8).0, [255, 0, 0]);
  assert_eq!(picture.get_pixel(width * 7 / 16, height - height / 8).0, [255, 0, 0]);
  assert_eq!(
    picture.get_pixel(width * 9 / 16, height - height / 8).0,
    [255, 255, 255]
  );
  let save = seen.controls.iter().find(|control| control.name == "Save").unwrap();
  let inside = picture.get_pixel(
    (save.place.x + save.place.width / 8) as u32,
    (save.place.y + save.place.height / 2) as u32,
  );
  assert!(inside.0 != [255, 255, 255] && inside.0 != [255, 0, 0], "{inside:?}");
}

#[test]
fn look_aims_at_what_is_still_there() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_aims_at_what_is_still_there") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.see(&window);
  let at = |name: &str| Target::Control(number(&seen, name));
  let aim = stage.aim(&window, at("Save")).unwrap();
  let place = aim.control.unwrap().place;
  let middle = Point {
    x: window.place.x + place.x + place.width / 2,
    y: window.place.y + place.y + place.height / 2,
  };
  assert!(aim.element.is_some());
  assert_eq!((aim.handle, aim.point), (made.window, middle));
  // SAFETY: the element is of a window that is there.
  assert_eq!(
    unsafe { aim.element.unwrap().CurrentName() }.unwrap().to_string(),
    "Save"
  );

  let nothing = stage.aim(&window, Target::Focus).unwrap();
  assert!(nothing.control.is_none_or(|control| control.name == "a.txt"));
  made::focus(made.window, made.name);
  let focus = stage.aim(&window, Target::Focus).unwrap();
  assert_eq!(focus.control.unwrap().name, "Name");

  assert!(stage.aim(&window, at("Save")).is_ok());
  made::send_text(made.name, WM_SETTEXT, 0, "Grace");
  let other = stage.aim(&window, at("Save")).unwrap_err();
  assert!(
    matches!(&other, Trouble::Renumbered(why) if why.contains("button \"Save\"") && why.contains("\"Grace\"")),
    "{other}"
  );
  let save = Target::Control(number(&stage.see(&window), "Save"));
  assert!(stage.aim(&window, save).is_ok());
  made::send_text(made.save, WM_SETTEXT, 0, "Delete");
  let other = stage.aim(&window, save).unwrap_err();
  assert!(
    matches!(&other, Trouble::Renumbered(why) if why.contains("button \"Delete\"")),
    "{other}"
  );

  assert!(stage.aim(&window, at("Row 2")).unwrap().is_in_sight);
  made::send(made.rows, LB_SETTOPINDEX, 20, 0);
  let hidden = stage.aim(&window, at("Row 2")).unwrap();
  assert!(!hidden.is_in_sight);
  // SAFETY: the element is of a window that is there.
  let is_chosen = unsafe {
    let row = hidden.element.unwrap();
    let row: IUIAutomationSelectionItemPattern = row.GetCurrentPatternAs(UIA_SelectionItemPatternId).unwrap();
    row.Select().unwrap();
    row.CurrentIsSelected().unwrap().as_bool()
  };
  assert!(is_chosen);

  let other = Target::Point {
    at: Point { x: 10, y: 10 },
    seen: Mark(u64::MAX),
  };
  assert_eq!(stage.aim(&window, other).unwrap_err(), Trouble::Changed);
}

#[test]
fn look_goes_by_the_picture_where_a_point_was_taken_from_it() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_goes_by_the_picture_where_a_point_was_taken_from_it") {
    return;
  }
  let mut stage = Stage::new();
  let lines = |from: u32| -> String { (from..60).map(|line| format!("This is line {line}\r\n")).collect() };
  let text = lines(1);
  let (handle, field) = made::made(move || {
    let window = made::window("notes", CORNER, (600, 400), None);
    let style = ES_MULTILINE | WS_VSCROLL.0 as i32;
    (window, made::child(window, "EDIT", &text, style, [0, 0, 580, 360]))
  });
  let window = stage.own(handle);
  stage.settle(&window);
  let (seen, _) = stage.picture(&window, LARGEST);
  let field_seen = seen
    .controls
    .iter()
    .find(|control| control.offers.contains(&Offer::Set));
  let place = field_seen.unwrap().place;
  let point = Target::Point {
    at: Point {
      x: place.x + 60,
      y: place.y + 100,
    },
    seen: seen.mark,
  };
  let aim = stage.aim(&window, point).unwrap();
  assert_eq!(
    aim.control.as_ref().map(|control| control.number),
    field_seen.map(|control| control.number)
  );

  made::send(field, EM_LINESCROLL, 0, 3);
  stage.settle(&window);
  assert_eq!(stage.aim(&window, point).unwrap_err(), looks_different());
  made::send(field, EM_LINESCROLL, 0, -3);
  stage.settle(&window);
  assert!(stage.aim(&window, point).is_ok());
  made::send_text(field, WM_SETTEXT, 0, &lines(0));
  stage.settle(&window);
  assert_eq!(stage.aim(&window, point).unwrap_err(), looks_different());
}

fn looks_different() -> Trouble {
  Trouble::LooksDifferent(Trouble::Changed.to_string())
}

fn aims(stage: &mut Stage, window: &Window, seen: &Seen, control: &Control) -> [Result<Aim, Trouble>; 2] {
  let by_number = Target::Control(control.number);
  let by_point = Target::Point {
    at: middle(control.place),
    seen: seen.mark,
  };
  [by_number, by_point].map(|target| stage.aim(window, target))
}

#[test]
fn look_notices_what_has_come_over_a_control() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_notices_what_has_come_over_a_control") {
    return;
  }
  let mut stage = Stage::new();
  let is_covered = |stage: &mut Stage, window: &Window, seen: &Seen, next: &Control| {
    let [by_number, by_point] = aims(stage, window, seen, next);
    match by_number {
      // Nothing near it says that a layer lies over it.
      Ok(aim) => assert!(!aim.is_in_sight),
      Err(other) => assert!(other.to_string().contains("\"Delete\""), "{other}"),
    }
    assert_eq!(by_point.unwrap_err(), Trouble::Changed);
    stage.settle(window);
    let now = stage.picture(window, LARGEST).0;
    let [by_number, by_point] = aims(stage, window, &now, control(&now, "Next"));
    assert_eq!(by_point.unwrap().control.unwrap().name, "Delete");
    // It is no news any more, and a click would still go to the other one.
    let by_number = by_number.unwrap();
    assert!(!by_number.is_in_sight && by_number.element.is_some());
    let [on_top, _] = aims(stage, window, &now, control(&now, "Delete"));
    assert!(on_top.unwrap().is_in_sight);
  };

  let script = made::script(made::OF_WPF_WITH_A_LAYER);
  let window = stage.window(&power_shell(), script.window);
  stage.settle(&window);
  let (seen, _) = stage.picture(&window, LARGEST);
  let next = control(&seen, "Next").clone();
  for aim in aims(&mut stage, &window, &seen, &next) {
    let aim = aim.unwrap();
    assert!(aim.is_in_sight && aim.control.unwrap().name == "Next");
  }
  let [show, _] = aims(&mut stage, &window, &seen, control(&seen, "Show"));
  made::press(&show.unwrap());
  stage.until(&window, seen.mark, "\"Delete\"");
  is_covered(&mut stage, &window, &seen, &next);

  let place = [20, 20, 200, 60];
  let handle = made::made(move || {
    let window = made::window("layers", CORNER, (400, 300), None);
    made::child(window, "BUTTON", "Next", 0, place);
    window
  });
  let window = stage.own(handle);
  let (seen, _) = stage.picture(&window, LARGEST);
  let next = control(&seen, "Next").clone();
  made::add_in_front(handle, "Delete", place);
  is_covered(&mut stage, &window, &seen, &next);
}

#[test]
fn look_follows_a_control_by_its_number_and_not_by_a_point() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_follows_a_control_by_its_number_and_not_by_a_point") {
    return;
  }
  let mut stage = Stage::new();
  let (handle, keep) = made::made(|| {
    let window = made::window("shop", CORNER, (400, 300), None);
    (window, made::child(window, "BUTTON", "Keep", 0, [20, 20, 200, 30]))
  });
  let window = stage.own(handle);
  stage.settle(&window);
  let (seen, _) = stage.picture(&window, LARGEST);
  let before = control(&seen, "Keep").clone();
  let [was, _] = aims(&mut stage, &window, &seen, &before).map(Result::unwrap);
  made::move_to(keep, 20, 60);
  stage.settle(&window);
  let [by_number, by_point] = aims(&mut stage, &window, &seen, &before);
  let by_number = by_number.unwrap();
  assert!(by_number.is_in_sight && by_number.control.unwrap().name == "Keep");
  assert_eq!((by_number.point.x, by_number.point.y), (was.point.x, was.point.y + 40));
  assert_eq!(by_point.unwrap_err(), Trouble::Changed);
  made::add_in_front(handle, "Delete", [20, 20, 200, 30]);
  stage.until(&window, seen.mark, "\"Delete\"");
  let [by_number, by_point] = aims(&mut stage, &window, &seen, &before);
  assert!(matches!(by_number.unwrap_err(), Trouble::LooksDifferent(why) if why.contains("\"Delete\"")));
  assert_eq!(by_point.unwrap_err(), Trouble::Changed);
}

#[test]
fn look_says_which_values_did_not_come_in_time() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_says_which_values_did_not_come_in_time") {
    return;
  }
  let mut stage = Stage::new();
  let (handle, field, slider) = made::made(|| {
    let window = made::window("slow", CORNER, (400, 300), None);
    made::child(window, "STATIC", "Name", 0, [10, 10, 100, 24]);
    let field = made::child(window, "EDIT", "Ada", 0, [120, 10, 200, 24]);
    // SAFETY: it is a constant that ends with a zero.
    let class = String::from_utf16(unsafe { TRACKBAR_CLASS.as_wide() }).unwrap();
    let slider = made::child(window, &class, "", 0, [10, 60, 300, 40]);
    (window, field, slider)
  });
  made::send(slider, TBM_SETRANGEMAX, 1, 100);
  made::send(slider, TBM_SETPOS, 1, 40);
  let window = stage.own(handle);
  let seen = stage.settle(&window);
  has_lines(
    &seen.text,
    &["field \"Name\" = \"Ada\"", "slider \"Name\" = \"40\" (from 0 to 100)"],
  );
  made::tell_the_text_slowly(field, Duration::from_millis(2500));
  let slow = stage.look_at(&window, &Wanted::default());
  assert!(slow.text.contains("its value could not be read"), "{}", slow.text);
  assert_eq!((seen.tells, slow.tells), (Tells::All, Tells::Part));
  let since = stage.since_until(
    &window,
    seen.mark,
    "field \"Name\" (its value could not be read, look inside",
  );
  assert_eq!(stage.look.has_changed(&window, seen.mark), Ok(false));
  // Whoever goes on from there has to hear of it once it can be read, also if it is what it was before.
  made::tell_the_text_slowly(field, Duration::ZERO);
  for name in ["Grace", "Ada"] {
    made::send_text(field, WM_SETTEXT, 0, name);
    let read = format!("field \"Name\" = \"{name}\" [set]\n");
    stage.until(&window, since.mark, &read);
  }
  let again = stage.see(&window);
  assert!(
    again.text.contains("= \"Ada\"") && again.text.contains("= \"40\""),
    "{}",
    again.text
  );
}

#[test]
fn look_says_that_an_app_hangs() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_says_that_an_app_hangs") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.see(&window);
  made::hang(made.window, 60);
  let began = Instant::now();
  let hangs = Trouble::Hangs { app: own().name };
  assert_eq!(stage.look.look(&window, &Wanted::default()).unwrap_err(), hangs);
  assert_eq!(stage.look.since(&window, Some(seen.mark)).unwrap_err(), hangs);
  assert!(began.elapsed() < Duration::from_secs(12), "{:?}", began.elapsed());
  // What does not ask the app itself still works.
  assert!(stage.look.is_of(&own(), made.window).unwrap());
  assert_eq!(stage.own(made.window).title, "a.txt");
}

#[test]
fn look_knows_a_minimized_and_a_closed_window() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_knows_a_minimized_and_a_closed_window") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let window = stage.own(made.window);
  let seen = stage.see(&window);
  made::minimize(made.window);
  let wanted = Wanted {
    picture: Some(LARGEST),
    ..Wanted::default()
  };
  let minimized = stage.look.look(&window, &wanted).unwrap();
  assert!(minimized.window.minimized && minimized.picture.is_none());
  assert!(minimized.text.starts_with("It is minimized"), "{}", minimized.text);
  assert!(minimized.text.contains("button \"Save\""), "{}", minimized.text);
  let since = stage.since(&window, seen.mark);
  assert!(since.contains("It is minimized now."), "{since}");

  made::close(made.window);
  assert_eq!(stage.look.look(&window, &wanted).unwrap_err(), Trouble::Closed);
  assert_eq!(stage.look.mark(&window).unwrap_err(), Trouble::Closed);
}

#[test]
fn look_reads_a_window_of_wpf() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_reads_a_window_of_wpf") {
    return;
  }
  let mut stage = Stage::new();
  let script = made::script(made::OF_WPF);
  let app = power_shell();
  let window = stage.window(&app, script.window);
  let seen = stage.settle(&window);
  has_lines(
    &seen.text,
    &[
      "window \"People\"",
      "field = \"Ada\" (id \"name\")",
      "field (password, id \"word\")",
      "button \"Save\"",
      "checkbox \"Remember\" (ticked)",
      "list (scrolls, at 0 %, id \"rows\")",
      "list item \"Row 1\"",
      "slider = \"4\" (from 0 to 10)",
      "group \"More\" (closed)",
    ],
  );
  assert!(!format!("{seen:?}").contains("secret") && !seen.text.contains("deep"));
  // The text on a button is not a control of its own.
  assert_eq!(seen.text.matches("\"Save\"").count(), 1);

  // Neither the program of the test nor its windows are of this app, and the other way round.
  let other = made::ordinary(CORNER);
  assert!(!stage.look.is_of(&app, other.window).unwrap());
  assert!(!stage.look.is_of(&own(), script.window).unwrap());
  let stranger = Window {
    app: own(),
    ..window.clone()
  };
  assert_eq!(
    stage.look.look(&stranger, &Wanted::default()).unwrap_err(),
    Trouble::Closed
  );
  let mut apps = stage.look.apps().unwrap();
  apps.sort_by(|one, other| one.name.cmp(&other.name));
  assert_eq!(apps.len(), 2, "{apps:?}");
  assert!(
    apps
      .iter()
      .any(|one| one.program == app.program && one.signer.is_some())
  );
  assert!(
    apps
      .iter()
      .all(|one| !one.name.contains("People") && !one.name.contains("a.txt"))
  );
}

#[test]
fn look_reads_a_window_of_windows_forms() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_reads_a_window_of_windows_forms") {
    return;
  }
  let mut stage = Stage::new();
  let script = made::script(made::OF_FORMS);
  let window = stage.window(&power_shell(), script.window);
  stage.settle_when(&window, |seen| {
    seen
      .controls
      .iter()
      .any(|control| control.kind == "menu item" && control.name == "Exit")
  });
  let (seen, _) = stage.picture(&window, LARGEST);
  has_lines(
    &seen.text,
    &[
      "menu item \"Open...\"",
      "menu item \"Exit\"",
      "field = \"Ada\" (id \"name\")",
      "table \"DataGridView\"",
      "row \"Row 0\"",
    ],
  );
  let exit = seen.tree.nodes.iter().find(|node| node.name == "Exit").unwrap();
  assert_ne!(exit.handle, window.handle, "Exit belongs to the drop-down window");
  assert!(!format!("{seen:?}").contains("secret"));
  assert!(seen.text.contains("= \"Person 3\""), "{}", seen.text);
  // The menu and a cell of the table have the same ID.
  assert!(!seen.text.contains("\"File\" = "), "{}", seen.text);
}

#[test]
fn look_tells_quickly_whose_a_window_is() {
  if !apart::on_a_desktop_of_its_own("hands_look::look_tells_quickly_whose_a_window_is") {
    return;
  }
  let mut stage = Stage::new();
  let made = made::ordinary(CORNER);
  let (own, times) = (own(), 100);
  let began = Instant::now();
  for _ in 0..times {
    assert!(stage.look.is_of(&own, made.name).unwrap());
  }
  assert!(
    began.elapsed() / times < Duration::from_millis(5),
    "{:?}",
    began.elapsed()
  );
  assert!(!stage.look.is_of(&own, Handle(0)).unwrap());
}

#[test]
fn look_finds_explorer_but_not_the_desktop() {
  if !apart::in_a_process_of_its_own("hands_look::look_finds_explorer_but_not_the_desktop") {
    return;
  }
  let mut stage = Stage::new();
  let explorer = stage.look.app("Explorer").unwrap();
  for name in ["File Explorer", "explorer", "EXPLORER.EXE"] {
    assert_eq!(stage.look.app(name), Ok(explorer.clone()));
  }
  assert_eq!(explorer.signer.as_deref(), Some("Microsoft Windows"));
  let none = stage.look.app("no app is called like this").unwrap_err();
  assert!(none.to_string().starts_with("There is no app"), "{none}");
  // SAFETY: it only finds windows of Windows itself.
  let (desktop, taskbar) = unsafe {
    (
      GetShellWindow(),
      FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default(),
    )
  };
  for window in [desktop, taskbar] {
    assert!(!stage.look.is_of(&explorer, window.into()).unwrap());
  }
}

fn control<'a>(seen: &'a Seen, name: &str) -> &'a Control {
  let mut controls = seen.controls.iter();
  let found = controls.find(|control| control.name == name);
  found.unwrap_or_else(|| panic!("there is no {name}:\n{}", seen.text))
}

fn middle(Area { x, y, width, height }: Area) -> Point {
  Point {
    x: x + width / 2,
    y: y + height / 2,
  }
}

/// Those that were there before are somebody else's.
fn new_window(stage: &mut Stage, app: &App, start: impl FnOnce()) -> Window {
  let before: Vec<_> = stage.windows(app).iter().map(|window| window.handle).collect();
  start();
  let began = Instant::now();
  loop {
    let mut windows = stage.windows(app).into_iter();
    if let Some(window) = windows.find(|window| !before.contains(&window.handle) && !window.title.is_empty()) {
      return window;
    }
    assert!(began.elapsed() < MINUTE, "{} opens no window", app.name);
    thread::sleep(Duration::from_millis(50));
  }
}

fn explorer(what: impl AsRef<OsStr>) {
  // It ends with 1 also when all went well.
  Command::new("explorer.exe").arg(what).status().unwrap();
}

fn colours(picture: &RgbImage) -> usize {
  picture.pixels().collect::<HashSet<_>>().len()
}

/// Edge has a profile of its own, and nobody sees its window.
#[test]
#[ignore = "starts Edge"]
fn live_look_waits_until_a_page_of_edge_tells_of_its_controls() {
  let name = "hands_look::live_look_waits_until_a_page_of_edge_tells_of_its_controls";
  if !apart::on_a_desktop_of_its_own(name) {
    return;
  }
  let mut stage = Stage::new();
  let folder = tempfile::tempdir().unwrap();
  let page = folder.path().join("page.html");
  let form = "<h1>Hello</h1><label>Word <input type=password value=secret></label><button>Send</button>";
  fs::write(&page, format!("<title>Page</title>{form}")).unwrap();
  let edge = stage.look.app("Edge").unwrap();
  let Program::File(file) = &edge.program else {
    panic!("{edge:?}");
  };
  let mut command = Command::new(file);
  command
    .args(["--no-first-run", "--disable-sync", "--inprivate"])
    .arg(format!("--user-data-dir={}", folder.path().join("profile").display()))
    .arg(format!("--app={}", page.display()));
  let mut child = None;
  let window = new_window(&mut stage, &edge, || child = command.spawn().ok());
  let (seen, picture) = stage.picture(&window, LARGEST);
  has_lines(
    &seen.text,
    &["text \"Hello\"", "field \"Word\" (password)", "button \"Send\""],
  );
  assert!(!format!("{seen:?}").contains("secret"));
  assert!(colours(&picture) > 10);
  let mut child = child.unwrap();
  child.kill().unwrap();
  child.wait().unwrap();
}

#[test]
#[ignore = "opens a folder on the screen of the person"]
fn live_look_sees_a_folder_of_explorer() {
  if !apart::in_a_process_of_its_own("hands_look::live_look_sees_a_folder_of_explorer") {
    return;
  }
  let mut stage = Stage::new();
  let folder = tempfile::tempdir().unwrap();
  fs::write(folder.path().join("hello.txt"), "hello").unwrap();
  let app = stage.look.app("Explorer").unwrap();
  let window = new_window(&mut stage, &app, || explorer(folder.path()));
  let first = stage.see(&window);
  if !first.text.contains("hello") {
    stage.until(&window, first.mark, "hello");
  }
  let (_, picture) = stage.picture(&window, LARGEST);
  made::ask_to_close(window.handle);
  assert!(colours(&picture) > 100);
}

#[test]
#[ignore = "opens the calculator on the screen of the person"]
fn live_look_sees_a_packaged_app_in_its_frame() {
  if !apart::in_a_process_of_its_own("hands_look::live_look_sees_a_packaged_app_in_its_frame") {
    return;
  }
  let mut stage = Stage::new();
  let app = stage.look.app("Calculator").unwrap();
  let Program::AppId(id) = &app.program else {
    panic!("{app:?}");
  };
  let start = format!(r"shell:AppsFolder\{id}");
  let window = new_window(&mut stage, &app, || explorer(start));
  let first = stage.see(&window);
  if !first.text.contains("(id \"num7Button\")") && !first.text.contains("Seven") {
    stage.until(&window, first.mark, "Seven");
  }
  let (seen, picture) = stage.picture(&window, LARGEST);
  let seven = seen.controls.iter().find(|control| control.name == "Seven").unwrap();
  let at = Target::Control(seven.number);
  let aim = stage.aim(&window, at).unwrap();
  assert!(stage.look.is_of(&app, aim.handle).unwrap());
  made::minimize(window.handle);
  let still = stage.look.is_of(&app, window.handle);
  made::ask_to_close(window.handle);
  assert!(colours(&picture) > 100);
  assert_eq!(still, Ok(true));
}

/// Only what is on the screen is captured as Windows composes it. On a desktop that nobody sees that does not work.
#[test]
#[ignore = "opens windows on the screen of the person"]
fn live_look_shows_a_covered_window_with_its_menu() {
  if !apart::in_a_process_of_its_own("hands_look::live_look_shows_a_covered_window_with_its_menu") {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("below", CORNER, (600, 400), None));
  made::colour(handle, made::RED);
  let over = made::made(|| made::window("over", CORNER, (600, 400), None));
  made::colour(over, made::BLUE);
  let window = stage.own(handle);
  let (seen, picture) = stage.picture(&window, LARGEST);
  let (width, height) = picture.dimensions();
  assert_eq!(picture.get_pixel(width / 4, height * 3 / 4).0, [255, 0, 0]);
  made::open_a_menu(handle);
  stage.until(&window, seen.mark, "Open");
  let (_, with_menu) = stage.picture(&window, LARGEST);
  assert!(with_menu != picture);
  assert_eq!(with_menu.get_pixel(width / 4, height * 3 / 4).0, [255, 0, 0]);
}
