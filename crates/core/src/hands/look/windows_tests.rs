use std::cell::Cell;
use std::env;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use super::tests::looks_different;
use super::tree::tests::{raws, tree};
use super::*;
use crate::hands::{Action, Button, Call, Control, Did, Largest, Program, Runner, Way, Why, Wish, act};

const MINUTE: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(1);
/// A computer that builds something else beside the tests makes every app slow.
const PATIENT: Limits = Limits {
  controls: 14,
  at_once: MINUTE,
  one_by_one: MINUTE,
  whole_reading: MINUTE,
  slow_for: MINUTE,
};

static LIST: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn answers_slowly(list: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
  // SAFETY: the number is what Windows gave for a list before, and it calls this with a list of ours.
  unsafe {
    if message == WM_APP {
      thread::sleep(Duration::from_millis(first.0 as u64));
    }
    if message == LB_GETTEXT || message == LB_GETTEXTLEN {
      thread::sleep(Duration::from_millis(GetWindowLongPtrW(list, GWLP_USERDATA) as u64));
    }
    let usual = std::mem::transmute::<isize, WNDPROC>(LIST.load(Ordering::Relaxed));
    CallWindowProcW(usual, list, message, first, second)
  }
}

fn send(window: Handle, message: u32, text: &str) {
  let text = HSTRING::from(text);
  // SAFETY: the window belongs to a thread of this process that answers, and the text is there until it has.
  unsafe {
    SendMessageW(
      window.into(),
      message,
      Some(WPARAM(0)),
      Some(LPARAM(text.as_ptr() as isize)),
    )
  };
}

fn tell(window: Handle, message: u32, what: usize) {
  // SAFETY: the window belongs to a thread of this process that answers.
  unsafe { SendMessageW(window.into(), message, Some(WPARAM(what)), None) };
}

fn keep_busy(list: Handle, takes: Duration) {
  // SAFETY: the message says only a number.
  unsafe { PostMessageW(Some(list.into()), WM_APP, WPARAM(takes.as_millis() as usize), LPARAM(0)) }.unwrap();
}

fn child(parent: Handle, class: PCWSTR, text: &str, style: WINDOW_STYLE, place: [i32; 4]) -> Handle {
  let (style, [x, y, width, height]) = (style | WS_CHILD | WS_VISIBLE, place);
  let (text, more, parent) = (HSTRING::from(text), WINDOW_EX_STYLE(0), Some(parent.into()));
  // SAFETY: all that is pointed to outlives the call.
  let child = unsafe { CreateWindowExW(more, class, &text, style, x, y, width, height, parent, None, None, None) };
  child.unwrap().into()
}

fn show(window: Handle, how: SHOW_WINDOW_CMD) {
  // SAFETY: the window belongs to this process.
  let _ = unsafe { ShowWindow(window.into(), how) };
}

fn window_with<T: Send + 'static>(fill: impl FnOnce(Handle) -> T + Send + 'static) -> (Window, T) {
  // SAFETY: this process has asked nothing of Windows yet that would depend on it.
  unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.unwrap();
  let (tell, told) = mpsc::channel();
  thread::spawn(move || {
    // SAFETY: all that is pointed to outlives the calls.
    unsafe {
      let (style, more) = (WS_POPUP | WS_CLIPCHILDREN, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW);
      let [class, title] = [w!("STATIC"), w!("lists")];
      let window = CreateWindowExW(more, class, title, style, 100, 100, 400, 500, None, None, None, None);
      let window = window.unwrap();
      let filled = fill(window.into());
      let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
      tell.send((Handle::from(window), filled)).unwrap();
      let mut message = MSG::default();
      while GetMessageW(&mut message, None, 0, 0).as_bool() {
        DispatchMessageW(&message);
      }
    }
  });
  let (handle, filled) = told.recv().unwrap();
  (test_window(handle), filled)
}

fn window_with_lists(all: &'static [(&'static str, usize)]) -> (Window, Vec<Handle>) {
  window_with(move |window| add_lists(window, all))
}

fn add_lists(window: Handle, all: &[(&str, usize)]) -> Vec<Handle> {
  let page = child(window, w!("STATIC"), "Page", WS_CLIPCHILDREN, [0, 0, 400, 400]);
  let lists = all.iter().zip(0..).map(|((name, rows), at)| {
    child(page, w!("STATIC"), name, WINDOW_STYLE(0), [0, at * 100, 80, 20]);
    let style = WINDOW_STYLE(WS_VSCROLL.0);
    let list = child(page, w!("LISTBOX"), "", style, [80, at * 100, 200, 90]);
    for row in 1..=*rows {
      send(list, LB_ADDSTRING, &format!("{name} {row}"));
    }
    let own = answers_slowly as *const () as isize;
    // SAFETY: the list belongs to this thread, and what was there before is still called.
    unsafe {
      LIST.store(GetWindowLongPtrW(list.into(), GWLP_WNDPROC), Ordering::Relaxed);
      SetWindowLongPtrW(list.into(), GWLP_WNDPROC, own);
    }
    list
  });
  lists.collect()
}

fn tell_the_rows_slowly(lists: &[Handle], takes: Duration) {
  for list in lists {
    // SAFETY: only a number is kept with the list.
    unsafe { SetWindowLongPtrW((*list).into(), GWLP_USERDATA, takes.as_millis() as isize) };
  }
}

struct Looking {
  eyes: Eyes,
  window: Window,
}

impl Looking {
  fn new(window: Window) -> Self {
    Self::within(window, PATIENT)
  }

  fn within(window: Window, limits: Limits) -> Self {
    // SAFETY: it lasts as long as the program.
    unsafe { CoIncrementMTAUsage() }.unwrap();
    let eyes = Eyes::new(limits).unwrap();
    let mut looking = Self { eyes, window };
    looking.until_it_is_drawn();
    looking
  }

  fn until_it_is_drawn(&mut self) {
    let began = Instant::now();
    loop {
      let mark = self.mark();
      thread::sleep(Duration::from_millis(100));
      if !self.has_changed(mark) {
        return;
      }
      assert!(began.elapsed() < MINUTE, "the window is still drawn");
    }
  }

  fn until_it_answers<T>(&mut self, ask: impl Fn(&mut Eyes, &Window) -> Result<T, Trouble>) -> Result<T, Trouble> {
    let began = Instant::now();
    loop {
      match ask(&mut self.eyes, &self.window) {
        Err(Trouble::Hangs { .. }) if began.elapsed() < MINUTE => {}
        answer => return answer,
      }
    }
  }

  /// On a busy computer a window can take too long to be drawn for a picture. It still draws the one that nobody waits for any
  /// more, so to ask at once again would only make it slower.
  fn until_it_is_captured<T>(&mut self, ask: impl Fn(&mut Eyes, &Window) -> Result<T, Trouble>) -> Result<T, Trouble> {
    let began = Instant::now();
    loop {
      match self.until_it_answers(&ask) {
        Err(trouble) if trouble == missing_picture() && began.elapsed() < MINUTE => thread::sleep(PAUSE),
        answer => return answer,
      }
    }
  }

  fn number(&mut self, name: &str) -> Option<u32> {
    let handle = self.window.handle;
    let mut tree = (*self.eyes.read[&handle].tree).clone();
    let at = tree.nodes.iter().position(|node| node.name == name)?;
    self.eyes.numbers.give(&nobody(), handle, &mut tree, None);
    Some(tree.nodes[at].number)
  }

  fn see(&mut self, wanted: &Wanted) -> Seen {
    self.until_it_answers(|eyes, window| eyes.look(window, wanted)).unwrap()
  }

  fn look(&mut self, inside: Option<u32>) -> Seen {
    self.see(&Wanted {
      inside,
      ..Wanted::default()
    })
  }

  fn look_with_a_picture(&mut self) -> Seen {
    let largest = Largest {
      side: 4000,
      pixels: 16_000_000,
    };
    let wanted = Wanted {
      picture: Some(largest),
      ..Wanted::default()
    };
    let began = Instant::now();
    loop {
      let seen = self.see(&wanted);
      if seen.picture.is_some() {
        return seen;
      }
      assert!(began.elapsed() < MINUTE, "there is never a picture:\n{}", seen.text);
      thread::sleep(PAUSE);
    }
  }

  /// More than the app takes for the rows of a quick list, and less than for those of a slow one.
  fn has_little_time(&mut self, slow: &[Handle]) {
    self.eyes.asker.limits.whole_reading = Duration::from_secs(2);
    tell_the_rows_slowly(slow, Duration::from_millis(150));
  }

  /// The computer can be too slow for it once, but not each time.
  fn although_busy<T>(&mut self, list: Handle, ask: impl Fn(&mut Self) -> Result<T, String>) -> T {
    let began = Instant::now();
    loop {
      keep_busy(list, self.eyes.asker.limits.whole_reading * 3 / 4);
      match ask(self) {
        Ok(answer) => return answer,
        Err(why) => assert!(began.elapsed() < MINUTE / 2, "{why}"),
      }
    }
  }

  fn is_slow_from_now_on(&mut self) {
    let spells = self.eyes.slow.entry(self.window.handle).or_default();
    spells.controls = Spell::after(None, true, self.eyes.asker.limits.slow_for);
  }

  fn forget_the_elements(&mut self) {
    let read = self.eyes.read.get_mut(&self.window.handle);
    read.unwrap().elements.clear();
  }

  fn look_inside(&mut self, name: &str) -> Seen {
    let number = self.number(name);
    assert!(number.is_some(), "there is no {name}");
    self.look(number)
  }

  fn since(&mut self, seen: &Seen) -> String {
    let since = self.until_it_answers(|eyes, window| eyes.since(window, Some(seen.mark)));
    text::changes(&seen.tree, &since.unwrap().tree, &HashMap::new(), 6000)
  }

  fn mark(&mut self) -> Mark {
    self.until_it_answers(|eyes, window| eyes.mark(window)).unwrap()
  }

  fn tree_within(&mut self, time: Duration) -> Rc<Tree> {
    self.eyes.asker.limits.whole_reading = time;
    self.until_it_answers(|eyes, window| eyes.glance(window)).unwrap().tree
  }

  fn settles(&mut self) {
    let before = self.mark();
    let mut looks = 0;
    let rested = &mut |_, _| {
      looks += 1;
      Ok(looks == 2)
    };
    self.eyes.watch_until(&self.window, Some(before), rested).unwrap();
  }

  fn has_changed(&mut self, since: Mark) -> bool {
    self
      .until_it_answers(|eyes, window| eyes.has_changed(window, since))
      .unwrap()
  }

  fn aim(&mut self, target: Target) -> Result<Aim, Trouble> {
    self.until_it_is_captured(|eyes, window| eyes.aim(window, target))
  }

  fn aim_at(&mut self, number: u32) -> Result<Aim, Trouble> {
    self.aim(Target::Control(number))
  }

  /// `prepare` runs before each try, for what is to happen during one happens only once.
  fn aim_prepared(&mut self, target: Target, prepare: impl Fn(&mut Eyes)) -> Result<Aim, Trouble> {
    self.until_it_is_captured(|eyes, window| {
      prepare(eyes);
      eyes.aim(window, target)
    })
  }

  fn has_read_all(&self) -> bool {
    self.eyes.read[&self.window.handle].tree.tells(None) != Tells::Part
  }

  /// What was not read is refused as well, and that says nothing of whether it has changed.
  fn aim_with_all_read(&mut self, target: Target) -> Result<Aim, Trouble> {
    let began = Instant::now();
    loop {
      let aim = self.aim(target);
      if self.has_read_all() {
        return aim;
      }
      assert!(began.elapsed() < MINUTE, "it is never read to its end: {:?}", aim.err());
    }
  }
}

#[test]
#[should_panic(expected = "0 passed")]
fn look_fails_when_no_test_has_the_name_it_starts() {
  apart::on_a_desktop_of_its_own("hands::look::windows_tests::no_test_has_this_name");
}

#[test]
fn look_rejects_a_canvas_repaint_during_the_control_read() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_rejects_a_canvas_repaint_during_the_control_read",
  ) {
    return;
  }
  let canvas = made::made(|| made::window("canvas", Point { x: 100, y: 100 }, (400, 300), None));
  made::colour(canvas, made::RED);
  let mut looking = Looking::new(test_window(canvas));
  let seen = looking.look_with_a_picture();
  let target = Target::Point {
    at: Point { x: 80, y: 120 },
    seen: seen.mark,
  };
  looking.aim(target).unwrap();
  let tree = looking.eyes.read[&canvas].tree.clone();
  let aim = looking.aim_prepared(target, |eyes| {
    made::colour(canvas, made::RED);
    eyes.during_read = Some(Box::new(move || made::colour(canvas, made::GREEN)));
  });
  assert!(matches!(aim, Err(Trouble::LooksDifferent(_))));
  assert!(Rc::ptr_eq(&tree, &looking.eyes.read[&canvas].tree));
}

#[test]
fn look_checks_the_button_after_capture_even_when_brought_forward() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_checks_the_button_after_capture_even_when_brought_forward",
  ) {
    return;
  }
  let (window, button) = window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 120, 40]));
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture();
  let target = Target::Point {
    seen: seen.mark,
    at: Point { x: 60, y: 30 },
  };
  let (_, then) = looking
    .eyes
    .marks
    .iter_mut()
    .find(|(mark, _)| *mark == seen.mark)
    .unwrap();
  then.is_front = !then.is_front;
  assert_eq!(looking.aim(target).unwrap().control.unwrap().name, "Save");
  let aim = looking.aim_prepared(target, |eyes| {
    send(button, WM_SETTEXT, "Save");
    eyes.camera.during_capture = Some(Box::new(move || send(button, WM_SETTEXT, "Delete")));
  });
  assert!(matches!(aim, Err(Trouble::Changed | Trouble::LooksDifferent(_))));
}

#[test]
fn look_never_takes_a_second_picture_after_aiming_at_a_point() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_never_takes_a_second_picture_after_aiming_at_a_point",
  ) {
    return;
  }
  let (window, _) = window_with(|_| ());
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture();
  let target = Target::Point {
    seen: seen.mark,
    at: Point { x: 100, y: 100 },
  };
  let taken = Cell::new(0);
  let aim = looking.until_it_is_captured(|eyes, window| {
    let before = eyes.camera.pictures;
    let aim = eyes.aim(window, target);
    taken.set(eyes.camera.pictures - before);
    aim
  });
  assert!(aim.is_ok());
  assert_eq!(taken.get(), 1);
}

#[test]
fn look_never_presses_when_a_mixed_drag_loses_either_frame() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_never_presses_when_a_mixed_drag_loses_either_frame",
  ) {
    return;
  }
  let (window, row) = window_with(|window| child(window, w!("STATIC"), "File A", WINDOW_STYLE(0), [10, 70, 120, 40]));
  for from_row in [true, false] {
    for missing in [1, 2] {
      send(row, WM_SETTEXT, "File A");
      let mut looking = Looking::new(window.clone());
      let seen = looking.look_with_a_picture().mark;
      let file = Target::Control(looking.number("File A").unwrap());
      let canvas = Target::Point {
        at: Point { x: 320, y: 360 },
        seen,
      };
      let (from, to) = if from_row { (file, canvas) } else { (canvas, file) };
      let desk = desk::MadeUpDesk::new(window.handle);
      desk.covers(window.handle);
      desk.turns_the_animations_off();
      let call = Call::new(Stop::after(MINUTE), Rc::new(Granted));
      let mut hand = act::begin_on(&call, Box::new(desk.clone()), act::Pace::default()).unwrap();
      let start = looking.eyes.last_place(&window, from).unwrap().1;
      let checked = Rc::new(Cell::new(false));
      let (at_start, read) = (desk.clone(), checked.clone());
      looking.eyes.before_pair = Some(Box::new(move |eyes| {
        // The message probe may also check both ends before moving the pointer.
        if read.get() || at_start.is_at() != start {
          return;
        }
        let read = read.clone();
        eyes.camera.fail_at = Some(eyes.camera.pictures + missing);
        eyes.during_read = Some(Box::new(move || {
          if missing == 1 {
            send(row, WM_SETTEXT, "File B");
          }
          read.set(true);
        }));
      }));
      let result = hand.act(&mut looking.eyes, &window, &Action::Drag { from, to });
      assert!(checked.get());
      assert!(looking.eyes.camera.fail_at.is_none());
      assert!(result.is_err(), "from row {from_row}, missing frame {missing}");
      assert!(
        desk
          .sent()
          .iter()
          .flatten()
          .all(|event| matches!(event, act::Event::Move(_)))
      );
    }
  }
}

#[test]
fn look_requires_a_frame_even_when_a_button_comes_to_the_front() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_requires_a_frame_even_when_a_button_comes_to_the_front",
  ) {
    return;
  }
  let (window, _) = window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 120, 40]));
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture().mark;
  let at = Point { x: 60, y: 30 };
  for _ in 0..2 {
    looking.eyes.camera.fail_at = Some(looking.eyes.camera.pictures + 1);
    let aim = looking.until_it_answers(|eyes, window| eyes.aim(window, Target::Point { at, seen }));
    assert_eq!(aim.unwrap_err(), missing_picture());
    assert!(looking.eyes.aim_mark(&looking.window).is_none());
    let (_, then) = looking.eyes.marks.iter_mut().find(|(mark, _)| *mark == seen).unwrap();
    then.is_front = !then.is_front;
  }
}

#[test]
fn look_takes_no_picture_of_a_popup_that_is_not_drawn_yet() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_takes_no_picture_of_a_popup_that_is_not_drawn_yet",
  ) {
    return;
  }
  let (window, _) = window_with(|_| ());
  let mut looking = Looking::new(window);
  let owner = looking.window.handle;
  let popup = made::made(move || made::popup(owner, Point { x: 150, y: 360 }));
  made::colour(popup, made::BLUE);
  let alone = Window {
    handle: popup,
    ..looking.window.clone()
  };
  let first = looking.until_it_is_captured(|eyes, _| {
    let taken = eyes.camera.take(&alone, &[], picture::Stands::Alone, &Stop::never());
    taken.map_err(|_| missing_picture())
  });
  let largest = Largest {
    side: 1000,
    pixels: 1_000_000,
  };
  let picture = first.unwrap().picture(largest).unwrap();
  let image = image::load_from_memory(&picture.image.bytes).unwrap().into_rgb8();
  assert_eq!(image.get_pixel(20, 60).0, [0, 0, 255]);
}

#[test]
fn look_takes_no_unfinished_picture_for_an_answer() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_takes_no_unfinished_picture_for_an_answer") {
    return;
  }
  let (window, label) = window_with(|window| {
    child(window, w!("STATIC"), "End", WINDOW_STYLE(0), [160, 70, 120, 40]);
    child(window, w!("STATIC"), "Start", WINDOW_STYLE(0), [10, 70, 120, 40])
  });
  let mut looking = Looking::new(window);
  looking.look_with_a_picture();
  let target = Target::Control(looking.number("End").unwrap());
  let Looking { mut eyes, window } = looking;
  let scroll = Action::Scroll {
    target,
    down: 1,
    right: 0,
  };
  let black = |pixels: &mut [u32], width: usize, rows: std::ops::Range<usize>| {
    pixels[rows.start * width..rows.end * width].fill(0xff00_0000);
  };
  #[derive(Clone, Copy, Debug, PartialEq)]
  enum Prints {
    UnfinishedBefore,
    NeverAtRest,
    NeverAtRestWithAnotherText,
    NeverAtRestWithAnotherColour,
  }
  for (prints, answers) in [
    (Prints::UnfinishedBefore, false),
    (Prints::NeverAtRest, false),
    (Prints::NeverAtRestWithAnotherText, true),
    (Prints::NeverAtRestWithAnotherColour, true),
  ] {
    let desk = desk::MadeUpDesk::new(window.handle);
    desk.covers(window.handle);
    desk.turns_the_animations_off();
    let call = Call::new(Stop::never(), Rc::new(Granted));
    let mut hand = act::begin_on(&call, Box::new(desk.clone()), act::Pace::default()).unwrap();
    let has_scrolled = {
      let desk = desk.clone();
      move || {
        let sent = desk.sent();
        sent
          .iter()
          .flatten()
          .any(|event| matches!(event, act::Event::Wheel { .. }))
      }
    };
    let mut count = 0;
    let mut count_after = 0;
    eyes.camera.spoils_each_print(Box::new(move |pixels, width| {
      let is_after = has_scrolled();
      count += 1;
      count_after += usize::from(is_after);
      if prints == Prints::UnfinishedBefore {
        // The last one of those that are taken again is unfinished.
        if !is_after && count % 2 == 0 {
          black(pixels, width, 200..300);
        }
        return;
      }
      if is_after || prints == Prints::NeverAtRestWithAnotherColour {
        // The time ends with a picture that none has confirmed.
        let top = 150 + count % 5 * 60;
        black(pixels, width, top..top + 50);
      }
      if prints == Prints::NeverAtRestWithAnotherColour {
        // Four are taken for the picture before, and the button comes to rest after the first.
        let colour = match (is_after, count % 4) {
          (true, _) => 0xff00_ff00,
          (false, 1) => 0xff80_8080,
          (false, _) => 0xff00_00ff,
        };
        for row in pixels.chunks_exact_mut(width).skip(450).take(30) {
          row[300..380].fill(colour);
        }
      }
      if prints == Prints::NeverAtRestWithAnotherText && count_after == 1 {
        send(label, WM_SETTEXT, "Moved");
      }
    }));
    let done = hand.act(&mut eyes, &window, &scroll).unwrap();
    assert_eq!(done.arrived, answers, "{prints:?}");
  }
}

#[test]
fn look_reads_controls_at_most_three_times_per_click_even_without_a_reply() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_reads_controls_at_most_three_times_per_click_even_without_a_reply",
  ) {
    return;
  }
  let (window, button) = window_with(|window| {
    child(window, w!("STATIC"), "Start", WINDOW_STYLE(0), [10, 70, 120, 40]);
    child(window, w!("STATIC"), "End", WINDOW_STYLE(0), [160, 70, 120, 40]);
    child(window, w!("BUTTON"), "Keep", WINDOW_STYLE(0), [10, 10, 120, 40])
  });
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture().mark;
  let target = Target::Control(looking.number("Keep").unwrap());
  let [from, to] = ["Start", "End"].map(|name| Target::Control(looking.number(name).unwrap()));
  let Looking { mut eyes, window } = looking;
  let call = Call::new(Stop::never(), Rc::new(Granted));
  let desk = desk::MadeUpDesk::new(window.handle);
  desk.covers(button);
  desk.turns_the_animations_off();
  let mut hand = act::begin_on(&call, Box::new(desk.clone()), act::Pace::default()).unwrap();
  for (keys, way, reads) in [("", Way::Message, 2), ("ctrl", Way::Real, 3)] {
    let click = Action::Click {
      target,
      button: Button::Middle,
      times: 1,
      keys: keys.into(),
    };
    let began = Instant::now();
    eyes.readings = 0;
    let done = hand.act(&mut eyes, &window, &click).unwrap();
    assert_eq!(done.way, way);
    assert!(!done.arrived);
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(eyes.readings, reads, "{way:?}");
  }
  desk.covers(window.handle);
  for action in [
    Action::Click {
      target: from,
      button: Button::Left,
      times: 1,
      keys: String::new(),
    },
    Action::Drag { from, to },
    Action::Drag {
      from: Target::Point {
        at: Point { x: 70, y: 90 },
        seen,
      },
      to: Target::Point {
        at: Point { x: 220, y: 90 },
        seen,
      },
    },
    Action::Scroll {
      target: to,
      down: 1,
      right: 0,
    },
  ] {
    eyes.readings = 0;
    let done = hand.act(&mut eyes, &window, &action).unwrap();
    assert_eq!(done.way, Way::Real);
    assert!(!done.arrived);
    assert_eq!(eyes.readings, 3, "{action:?}");
  }
  assert!(!desk.sent().is_empty());

  let owner = window.handle;
  let popup = made::made(move || made::popup(owner, Point { x: 150, y: 360 }));
  made::colour(popup, made::BLUE);
  assert_eq!(popups(&window).unwrap(), [popup]);
  let mut looking = Looking { eyes, window };
  let seen = looking.look_with_a_picture().mark;
  let [from, to] = ["Start", "End"].map(|name| Target::Control(looking.number(name).unwrap()));
  let Looking { mut eyes, window } = looking;
  for action in [
    Action::Drag { from, to },
    Action::Drag {
      from: Target::Point {
        at: Point { x: 70, y: 90 },
        seen,
      },
      to: Target::Point {
        at: Point { x: 220, y: 90 },
        seen,
      },
    },
    Action::Scroll {
      target: to,
      down: 1,
      right: 0,
    },
  ] {
    eyes.readings = 0;
    let done = hand.act(&mut eyes, &window, &action).unwrap();
    assert_eq!(done.way, Way::Real);
    assert!(!done.arrived);
    assert_eq!(eyes.readings, 3, "{action:?} with popup");
    assert_eq!(popups(&window).unwrap(), [popup]);
  }
  assert!(eyes.for_hover(&window, from).is_some());
  eyes.camera.during_capture = Some(Box::new(move || made::colour(popup, made::GREEN)));
  assert!(eyes.for_hover(&window, from).is_none());
  made::colour(popup, made::BLUE);
  made::move_to(popup, 160, 360);
  assert!(eyes.for_hover(&window, from).is_none());
}

#[test]
fn look_does_not_read_again_what_was_read_when_the_window_had_just_settled() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_does_not_read_again_what_was_read_when_the_window_had_just_settled",
  ) {
    return;
  }
  let (window, _) = window_with_lists(&[("Few", 4)]);
  let mut looking = Looking::new(window);
  let reads = |looking: &mut Looking| {
    looking.eyes.readings = 0;
    assert!(looking.look(None).text.contains("Few 4"));
    looking.eyes.readings
  };
  // A busy computer can take longer than that between two lines of this test.
  let is_reused = (0..20).any(|_| {
    looking.settles();
    reads(&mut looking) == 0
  });
  assert!(is_reused);
  looking.settles();
  thread::sleep(STILL_NEW);
  assert_eq!(reads(&mut looking), 1, "too much time has gone by");
  looking.settles();
  send(looking.window.handle, WM_SETTEXT, "another title");
  assert_eq!(reads(&mut looking), 1, "it has another title");
}

#[test]
fn look_reads_more_of_a_part_than_of_a_whole_window() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_reads_more_of_a_part_than_of_a_whole_window") {
    return;
  }
  let (window, _) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
  let mut looking = Looking::new(window);
  let whole = looking.look(None);
  assert!(
    whole.text.starts_with("Some of it is missing") && whole.text.contains("`inside`"),
    "{}",
    whole.text
  );
  assert_eq!(whole.tells, Tells::Part);
  let stands = ["First 1", "Third 16"].map(|text| {
    let sought = Some(text.into());
    looking.see(&Wanted {
      sought,
      ..Wanted::default()
    })
  });
  assert_eq!(
    stands.map(|seen| seen.sought),
    [Some(Stands::InSight), Some(Stands::NotKnown)]
  );
  let third = looking.number("Third").unwrap();
  let list = format!("{third} list \"Third\"");
  let mut lines = whole.text.lines();
  let is_cut = lines.any(|line| line.contains(&list) && line.contains("not read to its end"));
  assert!(is_cut, "{}", whole.text);

  let of_the_second = looking.look_inside("Second");
  let last = looking.number("Second 6").unwrap();
  assert!(!of_the_second.text.contains("missing"), "{}", of_the_second.text);
  assert_eq!(of_the_second.tells, Tells::All);
  // This one alone has more than are read at once.
  let of_the_third = looking.look(Some(third));
  let note = "Some of what is inside it is missing";
  assert!(of_the_third.text.starts_with(note), "{}", of_the_third.text);
  assert!(looking.number("Third 6").is_some() && looking.number("Third 16").is_none());

  // What was seen in there is still known.
  assert_eq!(looking.since(&of_the_third), "");
  let aim = looking.aim_at(last).unwrap();
  assert!(!aim.is_in_sight && aim.element.is_some());
  assert_eq!(aim.control.unwrap().name, "Second 6");
}

#[test]
fn look_inside_what_is_around_a_part_takes_nothing_of_it_away() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_inside_what_is_around_a_part_takes_nothing_of_it_away",
  ) {
    return;
  }
  let (window, _) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
  let mut looking = Looking::new(window);
  looking.look(None);
  looking.look_inside("Second");
  let last = looking.number("Second 6").unwrap();
  for around in ["lists", "Page"] {
    let wider = looking.look_inside(around);
    assert!(wider.text.starts_with("Some of what is inside"), "{}", wider.text);
    assert!(looking.aim_at(last).is_ok(), "{around}");
    let again = looking.look_inside("Second");
    assert!(
      !again.text.contains("missing") && again.text.contains("\"Second 6\""),
      "{around}:\n{}",
      again.text
    );
    assert!(looking.aim_at(last).is_ok(), "{around}");
  }
}

#[test]
fn look_says_where_a_control_is_that_is_no_longer_read() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_says_where_a_control_is_that_is_no_longer_read")
  {
    return;
  }
  let lists = &[("Long", 12), ("First", 6), ("Second", 6), ("Third", 6), ("Fourth", 6)];
  let mut looking = Looking::new(window_with_lists(lists).0);
  looking.look(None);
  let first = looking.look_inside("First");
  let last = looking.number("First 6").unwrap();
  // The one that was asked for again stays longer than the one after it.
  for name in ["Second", "Third", "First", "Fourth"] {
    let seen = looking.look_inside(name);
    assert!(!seen.text.contains("missing"), "{}", seen.text);
  }
  looking.mark();
  assert!(looking.number("First 6").is_some() && looking.number("Second 6").is_none());
  for name in ["Second", "Third"] {
    looking.look_inside(name);
  }
  looking.mark();
  assert!(looking.number("First 6").is_none());
  assert!(looking.aim_at(last).is_ok());
  looking.forget_the_elements();
  // Nothing of that can have changed: we have only stopped asking for it.
  let trouble = looking.aim_at(last).unwrap_err().to_string();
  assert!(
    trouble.contains("it is not in what could be read of this window"),
    "{trouble}"
  );
  let since = looking.since(&first);
  assert!(
    since.contains("not read to its end") && !since.contains("Gone"),
    "{since}"
  );
  let in_the_third = looking.number("Third 6").unwrap();
  looking.look(None);
  assert!(looking.aim_at(in_the_third).is_ok());
  let first = looking.look_inside("First");
  assert!(!first.text.contains("missing"), "{}", first.text);
  // Another one is not read any more for that.
  looking.look(None);
  assert!(looking.aim_at(last).is_ok());
}

#[test]
fn look_ends_with_the_call_however_slow_the_app_is() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_ends_with_the_call_however_slow_the_app_is") {
    return;
  }
  let (window, lists) = window_with_lists(&[("First", 40)]);
  let mut looking = Looking::new(window);
  let seen = looking.look(None).mark;
  let target = Target::Control(looking.number("First 2").unwrap());
  // To hear all of them takes 40 seconds.
  tell_the_rows_slowly(&lists, Duration::from_secs(1));
  let Looking { eyes, window } = &mut looking;
  type Ask<'a> = &'a dyn Fn(&mut Eyes, &Window) -> Result<(), Trouble>;
  let asks: [Ask; 7] = [
    &|eyes, window| eyes.look(window, &Wanted::default()).map(drop),
    &|eyes, window| eyes.since(window, Some(seen)).map(drop),
    &|eyes, window| eyes.mark(window).map(drop),
    &|eyes, window| eyes.has_changed(window, seen).map(drop),
    &|eyes, window| eyes.has_moved(window).map(drop),
    &|eyes, window| eyes.aim(window, target).map(drop),
    &|eyes, _| eyes.ask_for_apps(|_| thread::sleep(MINUTE)),
  ];
  for (at, ask) in asks.iter().enumerate() {
    eyes.works_for(&nobody(), &Stop::after(Duration::from_millis(300)), true);
    let began = Instant::now();
    assert_eq!(ask(eyes, window), Err(Trouble::Stopped(Why::Late)), "{at}");
    assert!(began.elapsed() < Duration::from_secs(8), "{at}: {:?}", began.elapsed());
  }
  // It is no slow app for that, and what was known of it before is still known.
  assert!(!eyes.slow(window.handle).controls);
  tell_the_rows_slowly(&lists, Duration::ZERO);
  looking.eyes.works_for(&nobody(), &Stop::never(), true);
  assert!(looking.aim(target).is_ok());
}

#[test]
fn look_tells_all_again_once_an_app_is_no_longer_busy() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_tells_all_again_once_an_app_is_no_longer_busy") {
    return;
  }
  // Nothing in it has a value, for those are read in the same time as the steps.
  let (window, _) = window_with(|window| child(window, w!("BUTTON"), "Save", WINDOW_STYLE(0), [10, 10, 80, 24]));
  let mut looking = Looking::new(window);
  looking.eyes.asker.limits = Limits {
    // With all of the time for one question there would be none left for the others, and it would not be asked.
    at_once: MINUTE / 2,
    // So it is in a large window: step by step it comes nowhere near its end.
    one_by_one: Duration::ZERO,
    slow_for: Duration::from_secs(5),
    ..PATIENT
  };
  looking.is_slow_from_now_on();
  assert_eq!(looking.look(None).tells, Tells::Part);
  let began = Instant::now();
  while looking.look(None).tells != Tells::All {
    assert!(began.elapsed() < MINUTE, "it stays slow for good");
    thread::sleep(Duration::from_millis(100));
  }
}

#[test]
fn look_waits_as_long_for_an_app_as_an_action_does() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_waits_as_long_for_an_app_as_an_action_does") {
    return;
  }
  let (window, lists) = window_with_lists(&[("First", 1)]);
  let mut looking = Looking::new(window);
  keep_busy(lists[0], patience::LONGEST_ANSWER * 7 / 10);
  let Looking { eyes, window } = &mut looking;
  assert!(eyes.mark(window).is_ok());
}

#[test]
fn look_loses_no_mark_that_somebody_holds() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_loses_no_mark_that_somebody_holds") {
    return;
  }
  let window = nowhere();
  let mut eyes = Eyes::new(PATIENT).unwrap();
  let new = |eyes: &mut Eyes| {
    let now = Now {
      window: window.clone(),
      tree: Rc::default(),
      attached: Vec::new(),
    };
    eyes.keep(Moment::of(&now))
  };
  let [told, picture, other] = [(); 3].map(|()| new(&mut eyes));
  eyes.hold([told, picture].into());
  for _ in 0..2 * MOST_MARKS {
    new(&mut eyes);
  }
  let is_known = |eyes: &mut Eyes, mark| eyes.then(&window, mark).is_ok();
  assert_eq!(
    [told, picture, other].map(|mark| is_known(&mut eyes, mark)),
    [true, true, false]
  );

  let mut held: HashSet<_> = [told].into();
  for _ in 0..2 * MOST_MARKS {
    held.insert(new(&mut eyes));
    eyes.hold(held.clone());
  }
  assert!(!is_known(&mut eyes, told) && eyes.marks.len() <= 2 * MOST_MARKS);
}

#[test]
fn look_ends_in_time_however_much_was_looked_inside() {
  if !apart::on_a_desktop_of_its_own("hands::look::windows_tests::look_ends_in_time_however_much_was_looked_inside") {
    return;
  }
  let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 6)]);
  let mut looking = Looking::new(window);
  let mut seen = looking.look(None);
  for name in ["First", "Second", "Third"] {
    seen = looking.look_inside(name);
  }
  let (third, last) = (looking.number("Third").unwrap(), looking.number("Third 6").unwrap());
  assert!(looking.aim_at(last).is_ok());

  looking.eyes.asker.limits.whole_reading = Duration::from_millis(300);
  tell_the_rows_slowly(&lists, Duration::from_millis(60));
  looking.forget_the_elements();
  let trouble = looking.aim_at(last).unwrap_err().to_string();
  assert!(trouble.contains("in what could be read of this window"), "{trouble}");
  // Not the pictures: the lists are drawn by the same thread that tells of their rows so slowly.
  for (first, second) in [(300, 300), (300, 40), (40, 300), (120, 220)] {
    let [then, now] = [first, second].map(|time| looking.tree_within(Duration::from_millis(time)));
    assert!(!then.has_changed_to(&now), "{first} ms, {second} ms: {then:?}, {now:?}");
  }
  looking.eyes.asker.limits.whole_reading = Duration::from_millis(300);
  let lost = looking.since(&seen);
  assert!(lost.contains("not read to its end") && !lost.contains("Gone"), "{lost}");

  looking.eyes.asker.limits = PATIENT;
  tell_the_rows_slowly(&lists, Duration::ZERO);
  let third = looking.look(Some(third));
  assert!(!third.text.contains("missing"), "{}", third.text);
  assert!(looking.aim_at(last).is_ok());
}

#[test]
fn look_comes_to_what_was_asked_for_before_the_time_is_over() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_comes_to_what_was_asked_for_before_the_time_is_over",
  ) {
    return;
  }
  let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 6)]);
  let mut looking = Looking::new(window);
  looking.look(None);
  looking.look_inside("Page");
  let list = looking.number("Second").unwrap();
  looking.has_little_time(&lists[..1]);
  let second = looking.although_busy(lists[0], |looking| {
    let began = Instant::now();
    let seen = looking.look(Some(list));
    assert!(began.elapsed() > looking.eyes.asker.limits.whole_reading);
    match seen.text.contains("missing") {
      true => Err(seen.text),
      false => Ok(seen),
    }
  });
  assert!(second.text.contains("\"Second 6\""), "{}", second.text);
  let last = looking.number("Second 6").unwrap();
  let aim = looking.although_busy(lists[0], |looking| {
    let aim = looking.aim_at(last);
    aim.map_err(|trouble| trouble.to_string())
  });
  assert_eq!(aim.control.unwrap().name, "Second 6");

  // Now the list itself is not found either, nor by what is asked several times a second.
  tell_the_rows_slowly(&lists, Duration::ZERO);
  looking.eyes.asker.limits = Limits { controls: 4, ..PATIENT };
  looking.is_slow_from_now_on();
  looking.mark();
  assert!(looking.number("Second").is_none() && looking.number("Second 6").is_none());
  let row = looking.look(Some(last));
  let line = format!("{last} list item \"Second 6\" out of sight\n");
  assert!(row.text.ends_with(&line), "{}", row.text);
  looking.mark();
  let aim = looking.aim_at(last).unwrap();
  assert!(!aim.is_in_sight);
  assert_eq!(aim.control.unwrap().name, "Second 6");
  looking.mark();
  assert!(looking.look(Some(list)).text.contains("\"Second 1\""));

  tell(lists[1], LB_DELETESTRING, 5);
  looking.eyes.asker.limits = PATIENT;
  assert!(matches!(looking.aim_at(last).unwrap_err(), Trouble::Renumbered(_)));
}

#[test]
fn look_comes_to_a_menu_when_the_window_takes_all_the_time() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_comes_to_a_menu_when_the_window_takes_all_the_time",
  ) {
    return;
  }
  let (window, (lists, colours)) = window_with(|window| {
    let style = WINDOW_STYLE(CBS_DROPDOWNLIST as u32);
    let colours = child(window, w!("COMBOBOX"), "", style, [0, 420, 200, 200]);
    for colour in ["Red", "Green", "Blue"] {
      send(colours, CB_ADDSTRING, colour);
    }
    (add_lists(window, &[("First", 6)]), colours)
  });
  let mut looking = Looking::new(window);
  looking.eyes.asker.limits.controls = 100;
  tell(colours, CB_SHOWDROPDOWN, 1);
  looking.look(None);
  let blue = looking.number("Blue").unwrap();
  let handle = looking.aim_at(blue).unwrap().handle;
  assert!(handle != looking.window.handle);

  looking.has_little_time(&lists);
  looking.is_slow_from_now_on();
  let whole = looking.look(None);
  assert!(whole.text.starts_with("Some of it is missing"), "{}", whole.text);
  let name = looking.although_busy(lists[0], |looking| {
    // Its card says now that it was not read to its end, so it can have another number.
    let aim = looking.aim_at(blue).or_else(|_| {
      let by_now = looking.number("Blue").unwrap_or(blue);
      looking.aim_at(by_now)
    });
    let aim = aim.map_err(|trouble| trouble.to_string())?;
    match aim.handle == handle {
      true => Ok(aim.control.unwrap().name),
      false => Err(format!("{:?} instead of {handle:?}", aim.handle)),
    }
  });
  assert_eq!(name, "Blue");
}

#[test]
fn look_knows_what_has_the_focus_also_where_it_reads_no_further() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_knows_what_has_the_focus_also_where_it_reads_no_further",
  ) {
    return;
  }
  let (window, ()) = window_with(|window| {
    add_lists(window, &[("First", 16)]);
    let row = child(window, w!("STATIC"), "Below", WS_CLIPCHILDREN, [0, 400, 400, 90]);
    let inner = child(row, w!("STATIC"), "Inner", WS_CLIPCHILDREN, [0, 0, 400, 90]);
    let word = child(
      inner,
      w!("EDIT"),
      "secret",
      WINDOW_STYLE(ES_PASSWORD as u32),
      [0, 0, 200, 24],
    );
    // SAFETY: the field belongs to this thread.
    unsafe { SetFocus(Some(word.into())) }.unwrap();
  });
  let mut looking = Looking::new(window);
  looking.eyes.asker.limits.controls = 4;
  let seen = looking.look(None);
  assert!(
    seen.controls.iter().all(|control| !control.is_password),
    "{}",
    seen.text
  );
  let aim = looking.aim(Target::Focus).unwrap();
  assert!(aim.element.is_some() && aim.control.unwrap().is_password);
}

#[test]
fn look_takes_a_field_for_the_same_that_only_has_another_border_in_front() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_takes_a_field_for_the_same_that_only_has_another_border_in_front",
  ) {
    return;
  }
  let (window, [field, text, list]) = window_with(|window| {
    child(window, w!("STATIC"), "Search", WINDOW_STYLE(0), [10, 10, 80, 24]);
    let field = child(window, w!("EDIT"), "Ada", WINDOW_STYLE(0), [100, 10, 200, 24]);
    let text = child(window, w!("STATIC"), "Ready", WINDOW_STYLE(0), [10, 60, 200, 24]);
    child(window, w!("STATIC"), "Files", WINDOW_STYLE(0), [10, 100, 80, 24]);
    let style = WINDOW_STYLE(LBS_NOINTEGRALHEIGHT as u32);
    let list = child(window, w!("LISTBOX"), "", style, [100, 100, 200, 100]);
    for file in ["a.txt", "b.txt"] {
      send(list, LB_ADDSTRING, file);
    }
    [field, text, list]
  });
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture();
  let [number, ready, files] = ["Search", "Ready", "Files"].map(|name| looking.number(name).unwrap());
  let place = |number: u32| {
    let mut controls = seen.controls.iter();
    controls.find(|control| control.number == number).unwrap().place
  };
  let below_the_files = Point {
    y: place(files).y + place(files).height - 10,
    ..middle(place(files))
  };
  let all = [middle(place(number)), middle(place(ready)), below_the_files];
  let [point, on_the_text, below_the_files] = all.map(|at| Target::Point { at, seen: seen.mark });
  for (point, number) in [(point, number), (on_the_text, ready), (below_the_files, files)] {
    assert_eq!(looking.aim(point).unwrap().control.unwrap().number, number);
  }
  for own in [field, text, list] {
    // SAFETY: all belong to a thread of this process that answers.
    unsafe {
      SetWindowLongPtrW(own.into(), GWL_EXSTYLE, WS_EX_CLIENTEDGE.0 as isize);
      let how = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
      SetWindowPos(own.into(), None, 0, 0, 0, 0, how).unwrap();
      // A busy thread would draw it only later, between the two pictures that are compared below.
      let _ = UpdateWindow(own.into());
    }
  }
  looking.until_it_is_drawn();
  for point in [point, on_the_text, below_the_files] {
    assert_eq!(looking.aim(point).unwrap_err(), looks_different());
  }
  for (mark, moment) in &mut looking.eyes.marks {
    moment.is_front ^= *mark == seen.mark;
  }
  let aim = looking.aim(point).unwrap();
  assert_eq!(aim.control.map(|control| control.number), Some(number));
  // No row says that it is the same, and to look again would show the same again.
  let trouble = looking.aim(on_the_text).unwrap_err();
  assert!(
    matches!(&trouble, Trouble::LooksDifferent(why) if why.contains("number of the text \"Ready\" there instead of a point")),
    "{trouble}"
  );
  // The middle of the list is another place, with something else in it.
  let trouble = looking.aim(below_the_files).unwrap_err();
  assert!(
    matches!(&trouble, Trouble::LooksDifferent(why)
      if why.starts_with("That place looks different") && !why.contains(char::is_numeric)),
    "{trouble}"
  );
  send(field, WM_SETTEXT, "Grace");
  assert_eq!(looking.aim(point).unwrap_err(), looks_different());
}

#[test]
fn look_notices_other_rows_in_a_table_whose_names_only_count() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_notices_other_rows_in_a_table_whose_names_only_count",
  ) {
    return;
  }
  // SAFETY: this process has asked nothing of Windows yet that would depend on it.
  unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.unwrap();
  let script = made::script(made::OF_FORMS);
  let limits = Limits {
    controls: 1000,
    // Step by step the table takes many times as long, so there has to be time to ask for all at once.
    at_once: Duration::from_secs(10),
    one_by_one: Duration::from_secs(10),
    whole_reading: Duration::from_secs(30),
    slow_for: Duration::from_secs(1),
  };
  let mut looking = Looking::within(whose::window(script.window, &power_shell()), limits);
  let began = Instant::now();
  let seen = loop {
    let seen = looking.look_with_a_picture();
    if seen.tells != Tells::Part {
      break seen;
    }
    assert!(began.elapsed() < MINUTE, "it is never read to its end:\n{}", seen.text);
  };
  let third = seen.controls.iter().filter(|control| control.name == "Row 2");
  let those: Vec<_> = third.cloned().collect();
  let kinds: Vec<_> = those.iter().map(|control| &*control.kind).collect();
  assert_eq!(kinds, ["row", "cell", "cell"], "{}", seen.text);
  let point = |control: &Control| Target::Point {
    at: middle(control.place),
    seen: seen.mark,
  };
  for control in &those {
    let by_number = looking.aim_with_all_read(Target::Control(control.number));
    assert!(by_number.unwrap().is_in_sight);
    assert!(looking.aim_with_all_read(point(control)).is_ok());
  }
  let sort = looking.number("Sort").unwrap();
  made::press(&looking.aim_with_all_read(Target::Control(sort)).unwrap());
  let began = Instant::now();
  loop {
    let since = looking.since(&seen);
    if since.contains("\"Person 9\"") && looking.has_read_all() {
      break;
    }
    assert!(began.elapsed() < MINUTE, "the table is not sorted:\n{since}");
  }
  for control in &those {
    let by_point = looking.aim_with_all_read(point(control));
    assert_eq!(by_point.unwrap_err(), looks_different());
    let trouble = looking.aim_with_all_read(Target::Control(control.number)).unwrap_err();
    assert!(matches!(trouble, Trouble::Renumbered(_)), "{trouble}");
  }
}

#[test]
fn look_does_not_take_a_button_that_comes_up_in_a_control_for_that_control() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_does_not_take_a_button_that_comes_up_in_a_control_for_that_control",
  ) {
    return;
  }
  let (window, [over_the_middle, beside_it]) = window_with(|window| {
    let tile = child(window, w!("BUTTON"), "Holiday", WS_CLIPCHILDREN, [10, 10, 300, 60]);
    let hidden = |name, place| {
      let button = child(tile, w!("BUTTON"), name, WINDOW_STYLE(0), place);
      show(button, SW_HIDE);
      button
    };
    [hidden("Delete", [100, 10, 100, 40]), hidden("Share", [240, 10, 50, 40])]
  });
  let mut looking = Looking::new(window);
  let seen = looking.look_with_a_picture();
  let number = looking.number("Holiday").unwrap();
  let place = seen.controls.iter().find(|control| control.number == number);
  let point = Target::Point {
    at: middle(place.unwrap().place),
    seen: seen.mark,
  };
  show(beside_it, SW_SHOWNA);
  let trouble = looking.aim_at(number).unwrap_err();
  assert!(
    matches!(&trouble, Trouble::LooksDifferent(why) if why.contains("button \"Share\"")),
    "{trouble}"
  );
  assert_eq!(looking.aim(point).unwrap_err(), looks_different());
  looking.look(None);
  let with_the_other = looking.number("Holiday").unwrap();
  show(over_the_middle, SW_SHOWNA);
  let trouble = looking.aim_at(with_the_other).unwrap_err();
  assert!(
    matches!(&trouble, Trouble::Renumbered(why) if why.contains("button \"Delete\"")),
    "{trouble}"
  );
  assert_eq!(looking.aim(point).unwrap_err(), Trouble::Changed);
  looking.look(None);
  let number = looking.number("Holiday").unwrap();
  let aim = looking.aim_at(number).unwrap();
  assert!(aim.is_in_sight && aim.gets_its_click.is_none() && aim.control.unwrap().number == number);
}

#[test]
fn look_names_what_has_come_to_the_middle_of_a_control_also_after_a_wait() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_names_what_has_come_to_the_middle_of_a_control_also_after_a_wait",
  ) {
    return;
  }
  let (window, buy) = window_with(|window| {
    let tile = child(window, w!("BUTTON"), "Shoe", WS_CLIPCHILDREN, [10, 10, 300, 60]);
    for (name, x) in [("Photo", 5), ("Price", 255)] {
      child(tile, w!("STATIC"), name, WINDOW_STYLE(0), [x, 5, 40, 20]);
    }
    let buy = child(tile, w!("BUTTON"), "Buy now", WINDOW_STYLE(0), [100, 10, 100, 40]);
    show(buy, SW_HIDE);
    for line in 0..45 {
      let place = [10 + 130 * (line / 15), 80 + 25 * (line % 15), 120, 20];
      child(window, w!("STATIC"), &format!("Line {line}"), WINDOW_STYLE(0), place);
    }
    buy
  });
  let mut looking = Looking::new(window);
  looking.eyes.asker.limits.controls = 100;
  looking.look(None);
  let shoe = looking.number("Shoe").unwrap();
  assert_eq!(looking.aim_at(shoe).unwrap().gets_its_click, None);
  show(buy, SW_SHOWNA);
  looking.see(&Wanted {
    sought: Some("Line 1".into()),
    ..Wanted::default()
  });
  let gets_it = looking.aim_at(shoe).unwrap().gets_its_click;
  assert_eq!(gets_it.as_deref(), Some("button \"Buy now\""));
}

#[test]
fn look_gives_a_new_number_to_what_was_not_read_to_its_end() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_gives_a_new_number_to_what_was_not_read_to_its_end",
  ) {
    return;
  }
  let (window, ()) = window_with(|window| {
    let tile = child(window, w!("BUTTON"), "Holiday", WS_CLIPCHILDREN, [10, 10, 300, 60]);
    child(tile, w!("BUTTON"), "Open", WINDOW_STYLE(0), [100, 10, 100, 40]);
    for line in 1..14 {
      let place = [10, 80 + 25 * line, 100, 20];
      child(window, w!("STATIC"), &format!("Line {line}"), WINDOW_STYLE(0), place);
    }
  });
  let mut looking = Looking::new(window);
  let seen = looking.look(None);
  let tile = looking.number("Holiday").unwrap();
  assert!(looking.number("Open").is_none(), "{}", seen.text);
  let trouble = looking.aim_at(tile).unwrap_err().to_string();
  let with_all_inside = looking.number("Holiday").unwrap();
  assert!(
    trouble.contains("button \"Open\"") && trouble.contains(&format!("So {tile} is {with_all_inside} now")),
    "{trouble}"
  );
  looking.mark();
  assert!(looking.number("Open").is_none());
  assert_eq!(looking.aim_at(with_all_inside).unwrap().gets_its_click, None);
}

#[test]
fn look_blames_no_colours_where_something_unread_can_have_come() {
  if !apart::on_a_desktop_of_its_own(
    "hands::look::windows_tests::look_blames_no_colours_where_something_unread_can_have_come",
  ) {
    return;
  }
  let (window, lists) = window_with_lists(&[("First", 6), ("Second", 6), ("Third", 16)]);
  let mut looking = Looking::new(window);
  let point_in_the_second = |looking: &mut Looking| {
    let seen = looking.look_with_a_picture();
    let mut controls = seen.controls.iter();
    let list = controls.find(|control| control.name == "Second" && control.kind == "list");
    Target::Point {
      at: middle(list.unwrap().place),
      seen: seen.mark,
    }
  };
  let point = point_in_the_second(&mut looking);
  assert!(looking.aim(point).is_ok());
  tell(lists[1], LB_DELETESTRING, 0);
  let trouble = looking.aim(point).unwrap_err();
  let list = looking.number("Second").unwrap();
  assert!(
    matches!(&trouble, Trouble::Refused(why) if why.contains("what the list \"Second\" there contains") && why.contains("Look inside it first")),
    "{trouble}"
  );

  looking.look(Some(list));
  let point = point_in_the_second(&mut looking);
  assert!(looking.aim(point).is_ok());
  // SAFETY: the list belongs to a thread of this process that answers.
  let _ = unsafe { EnableWindow(lists[1].into(), false) };
  assert_eq!(looking.aim(point).unwrap_err(), looks_different());
  tell(lists[1], LB_DELETESTRING, 0);
  assert_eq!(looking.aim(point).unwrap_err(), Trouble::Changed);
}

#[test]
fn look_takes_no_rows_for_the_same_whose_names_only_count() {
  let table = |cells: [&str; 2]| {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "People"),
      (" ", UIA_TableControlTypeId, "Table"),
      ("  ", UIA_CustomControlTypeId, "Row 0"),
      ("   ", UIA_CustomControlTypeId, "Name Row 0"),
      ("   ", UIA_ProgressBarControlTypeId, "Done"),
      ("   ", UIA_EditControlTypeId, "Note"),
    ]);
    raws[3].value = Some(cells[0].into());
    raws[4].value = Some(cells[1].into());
    raws[5].value = Some(cells[1].into());
    raws[5].offers = vec![Offer::Set];
    raws
  };
  let of = |raws| tree(raws, &mut Controls::default());
  let before = of(table(["Ada", "1"]));
  let is_same = |now: &Tree| [2, 3, 4].map(|at| is_same_place(&before, at, now, at));
  assert_eq!(is_same(&of(table(["Ada", "1"]))), [Same::Yes; 3]);
  assert_eq!(is_same(&of(table(["Grace", "1"]))), [Same::No; 3]);
  // How far something has come, and what is filled in, are not what a row says.
  assert_eq!(is_same(&of(table(["Ada", "2"]))), [Same::Yes; 3]);
  let mut unread = table(["Ada", "1"]);
  unread[3].value = None;
  unread[3].is_unread = true;
  let unread = of(unread);
  assert_eq!(is_same(&unread), [Same::NotKnown; 3]);
  assert_eq!(is_same_place(&unread, 3, &unread, 3), Same::NotKnown);
  let mut cut = table(["Ada", "1"]);
  cut.truncate(3);
  cut[2].lacks_some_inside = true;
  let cut = of(cut);
  assert_eq!(is_same_place(&cut, 2, &cut, 2), Same::NotKnown);
  // The colours can tell it there, but not where another row is known to be.
  let there = |now: &Tree, at: usize| has_same_places(&before, &[3], now, &[at]);
  assert_eq!([there(&cut, 2), there(&unread, 3)], [Same::NotKnown; 2]);
  assert_eq!(there(&of(table(["Grace", "1"])), 3), Same::No);
  assert_eq!(there(&before, 3), Same::Yes);
}

#[test]
fn look_tells_what_has_come_over_a_place_from_what_has_only_changed_there() {
  let mail = |name: &str, change: &dyn Fn(&mut Vec<tree::Raw>)| {
    let mut raws = raws(&[
      ("", UIA_WindowControlTypeId, "Mail"),
      (" ", UIA_ListControlTypeId, "Letters"),
      ("  ", UIA_ListItemControlTypeId, name),
      ("   ", UIA_TextControlTypeId, "Ada"),
      ("   ", UIA_TextControlTypeId, "Monday"),
      ("   ", UIA_ButtonControlTypeId, "Delete"),
    ]);
    raws[5].offers = vec![Offer::Press];
    let row = raws[2].place;
    let part = |x: i32, width: i32| Area {
      x: row.x + x,
      width,
      ..row
    };
    raws[1].place.height = 200;
    raws[3].place = part(0, 30);
    raws[4].place = part(70, 30);
    raws[5].place = raws[4].place;
    change(&mut raws);
    raws
  };
  let mut controls = Controls::default();
  let before = tree(mail("Ada Monday", &|raws| raws.truncate(5)), &mut controls);
  // The name of the row says both texts, until the mouse brings the button.
  assert_eq!(before.nodes.len(), 3);
  let mut under_the_mouse =
    |change: &dyn Fn(&mut Vec<tree::Raw>)| tree(mail("Ada Monday Delete", change), &mut controls);
  let at = |tree: &Tree, x: i32| {
    let y = before.nodes[2].place.y + 5;
    tree.innermost_front_first(Point { x, y }).first().copied()
  };
  let is_still = |now: &Tree| [5, 50, 85].map(|x| is_still_in_front(&before, at(&before, x), now, at(now, x)));
  let in_the_middle = |raws: &mut Vec<tree::Raw>| raws[5].place = raws[2].place;
  let has_come = |now: &Tree| gets_its_click(now, 2).is_some();

  let beside = under_the_mouse(&|_| {});
  assert_eq!((is_still(&beside), has_come(&beside)), ([true, true, false], false));
  let over_all = under_the_mouse(&in_the_middle);
  assert_eq!((is_still(&over_all), has_come(&over_all)), ([false; 3], true));
  // What another text does nobody can tell.
  let text = under_the_mouse(&|raws| {
    raws[2].name = "Ada Monday".into();
    raws[5].kind = UIA_TextControlTypeId.0;
    raws[5].offers.clear();
  });
  assert_eq!(is_still(&text), [true, true, false]);
  assert_eq!(
    [(None, None), (None, Some(2)), (Some(2), None)].map(|(was, is)| is_still_in_front(&before, was, &beside, is)),
    [true, false, false]
  );
}

fn power_shell() -> App {
  let system = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");
  App {
    name: "Windows PowerShell".into(),
    program: Program::File(whose::real_path(&system.join(r"WindowsPowerShell\v1.0\powershell.exe"))),
    signer: None,
  }
}

fn test_window(handle: Handle) -> Window {
  let app = App {
    name: "Test".into(),
    program: Program::File(whose::real_path(&env::current_exe().unwrap())),
    signer: None,
  };
  whose::window(handle, &app)
}

#[allow(dead_code)]
mod made {
  use crate as simpleharness_core;
  include!("../../../tests/all/hands_look/made.rs");
}

#[allow(dead_code)]
mod desk {
  use crate as simpleharness_core;
  include!("../../../tests/all/hands_act/desk.rs");
}

struct Granted;

impl Runner for Granted {
  fn may(&self, _: &Wish) -> Result<(), Trouble> {
    Ok(())
  }
  fn did(&self, _: &Did) {}
  fn does(&self, _: &simpleharness_link::on_screen::Act) {}
  fn is_watched(&self) -> bool {
    false
  }
  fn has_lost_sight(&self) -> bool {
    false
  }
}

fn nowhere() -> Window {
  // SAFETY: it lasts as long as the program.
  unsafe { CoIncrementMTAUsage() }.unwrap();
  let app = App {
    name: "Test".into(),
    program: Program::File(String::new()),
    signer: None,
  };
  whose::window(Handle(0), &app)
}
