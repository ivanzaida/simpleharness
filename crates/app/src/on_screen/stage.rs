use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::mem;
use std::ptr::null_mut;
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use lurq::app::App;
use lurq::app::window::WindowHandle;
use simpleharness_link::chat::ChatId;
use simpleharness_link::on_screen::{ALIVE_EVERY, Act, Order, Point, Said, Who};
use simpleharness_ui::marks::{ChatName, Press, Says};
use simpleharness_ui::theme;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DefWindowProcW, GetCursorPos, HWND_MESSAGE, KillTimer, RegisterClassW, SetTimer, WM_TIMER, WNDCLASSW,
};

use super::crew::Crew;
use super::desktop::{Desktop, has_no_animations, last_input, wide};
use super::ears::{self, Ears};
use super::hand::Moment;
use super::inbox::{HAS_WORDS, Inbox, Word};
use super::order::{front_of_what_belongs_to, is_topmost, put_before_all, put_right_above};
use super::pane::Pane;
use super::place::View;
use super::scene::{Draws, Key, Mark, SignOf, SizesWithoutScale, Stands, Touched, scene};
use super::stop::StopsThatWere;

const CLASS: &str = "simpleharness.on-screen";

const STEP: usize = 1;
const LOOK: usize = 2;
const ALIVE: usize = 3;
/// The shortest that Windows has. It comes about sixty times a second.
const STEP_EVERY: Duration = Duration::from_millis(10);
const LOOK_EVERY: Duration = Duration::from_millis(250);
const AWAY_AFTER_MILLIS: u32 = 60_000;

const WHICH_OF_THE_FIRST_TAKE_PRESSES: [bool; 4] = [false, false, false, true];
const MOST_SPARE: usize = 4;

thread_local! {
  static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) };
}

pub struct Outside {
  pub says: Box<dyn Fn(Said)>,
  pub opens: Box<dyn Fn(ChatId)>,
}

/// It belongs to the thread that has the windows and does something only at a message, which comes while lurq does nothing.
pub struct Stage {
  app: App,
  main: WindowHandle,
  reader: HWND,
  inbox: Inbox,
  outside: Outside,
  desktop: Desktop,
  crew: Crew,
  touched: Touched,
  stops_that_were: StopsThatWere,
  ears: Ears,
  watched: HashSet<i64>,
  shown: Vec<(Mark, Pane)>,
  spare: Vec<Pane>,
  opened: u64,
  before_all: Vec<u64>,
  is_ready: bool,
  is_still: bool,
  is_stepping: bool,
  is_looking: bool,
  last_input: Option<u32>,
}

pub fn begin(app: App, main: WindowHandle, desktop: Desktop, outside: Outside) -> Inbox {
  let reader = reader();
  let inbox = Inbox::of(reader);
  let mut stage = Stage {
    app,
    main,
    reader,
    inbox: inbox.clone(),
    outside,
    desktop,
    crew: Crew::default(),
    touched: Touched::default(),
    stops_that_were: StopsThatWere::default(),
    ears: Ears::default(),
    watched: HashSet::new(),
    shown: Vec::new(),
    spare: Vec::new(),
    opened: 0,
    before_all: Vec::new(),
    is_ready: false,
    is_still: false,
    is_stepping: false,
    is_looking: false,
    last_input: None,
  };
  stage.follows_the_animations();
  for takes_presses in WHICH_OF_THE_FIRST_TAKE_PRESSES {
    let pane = stage.open(takes_presses);
    stage.spare.push(pane);
  }
  STAGE.set(Some(stage));
  ears::tell(|window, moves| {
    on_stage(|stage| {
      if !moves || stage.watched.contains(&window) {
        stage.arranges(false);
      }
    });
  });
  inbox
}

pub fn end() {
  STAGE.set(None);
}

/// Windows can call while it is asked for something. A word stays in the inbox then, and all else is seen by the next look.
fn on_stage(does: impl FnOnce(&mut Stage)) {
  STAGE.with(|stage| {
    if let Ok(mut stage) = stage.try_borrow_mut()
      && let Some(stage) = &mut *stage
    {
      does(stage);
    }
  });
}

fn reader() -> HWND {
  static REGISTERED: Once = Once::new();
  let class = wide(CLASS);
  // SAFETY: the name ends with a zero, and the function stays for as long as the program.
  unsafe {
    REGISTERED.call_once(|| {
      let about = WNDCLASSW {
        lpfnWndProc: Some(reads),
        lpszClassName: class.as_ptr(),
        ..Default::default()
      };
      RegisterClassW(&about);
    });
    let (class, nothing) = (class.as_ptr(), null_mut());
    let reader = CreateWindowExW(0, class, class, 0, 0, 0, 0, 0, HWND_MESSAGE, nothing, nothing, nothing);
    assert!(!reader.is_null(), "Windows makes a window that only takes messages");
    reader
  }
}

unsafe extern "system" fn reads(window: HWND, message: u32, with: WPARAM, and: LPARAM) -> LRESULT {
  match (message, with) {
    (HAS_WORDS, _) => on_stage(Stage::hears),
    (WM_TIMER, STEP) => on_stage(|stage| stage.arranges(false)),
    (WM_TIMER, LOOK) => on_stage(Stage::looks),
    (WM_TIMER, ALIVE) => on_stage(|stage| (stage.outside.says)(Said::Alive)),
    // SAFETY: it is what Windows has given to us.
    _ => return unsafe { DefWindowProcW(window, message, with, and) },
  }
  0
}

impl SizesWithoutScale for App {
  fn sign(&self, sign: &SignOf) -> (f32, f32) {
    sign.drawn(Arc::new(|_| {})).size_without_shadow(self)
  }

  fn width_from_stop(&self, sign: &SignOf) -> Option<f32> {
    sign.drawn(Arc::new(|_| {})).width_from_stop(self)
  }

  fn chat_name(&self, name: &ChatName) -> (f32, f32) {
    name.size(self)
  }
}

impl Stage {
  fn hears(&mut self) {
    while let Some(word) = self.inbox.take() {
      match word {
        Word::Order(Order::Theme(new)) => theme::show(self.app.theme(), new),
        Word::Order(order) => self.is_told(order),
        Word::Closed => self.main.close(),
        Word::Made => self.may_be_ready(),
        Word::Pressed { pane, press, at } => self.is_pressed(pane, press, at),
        Word::Pointed { pane, is_over_it } => {
          let sign = self.sign(pane);
          if is_over_it {
            self.touched.pointed = sign;
          } else if self.touched.pointed == sign {
            self.touched.pointed = None;
          }
        }
        Word::Dragged {
          pane,
          left_upper_corner,
        } => {
          if let Some(sign) = self.sign(pane) {
            self.touched.corners_dragged_to.insert(sign, left_upper_corner);
            self.touched.held = Some(sign);
          }
        }
        Word::Dropped => self.touched.held = None,
      }
    }
    self.arranges(true);
  }

  fn is_told(&mut self, order: Order) {
    let mut windows = self.crew.windows();
    if let Order::Does { act, .. } = &order {
      windows.extend(window_of(act));
    }
    let view = self.desktop.look(&windows, false);
    self.crew.hears(order, &moment(&view, self.is_still));
  }

  fn is_pressed(&mut self, pane: u64, press: Press, at: Option<Point>) {
    let Some((who, monitor)) = self.sign(pane) else { return };
    let sign = Key::Sign { who, monitor };
    let was_stop = |at| self.stops_that_were.was_there(sign, at, Instant::now());
    let press = match press {
      Press::Words if at.is_some_and(was_stop) => Press::Stop,
      press => press,
    };
    match press {
      Press::Stop => (self.outside.says)(Said::Stop { who }),
      Press::Words | Press::OpenChat => {
        let worker = self.crew.all.iter().find(|worker| worker.who == who);
        if let Some(worker) = worker {
          (self.outside.opens)(worker.chat);
        }
      }
    }
  }

  fn sign(&self, pane: u64) -> Option<(Who, isize)> {
    let (mark, _) = self.shown.iter().find(|(_, shown)| shown.number == pane)?;
    match mark.key {
      Key::Sign { who, monitor } => Some((who, monitor)),
      _ => None,
    }
  }

  fn may_be_ready(&mut self) {
    let is_made = self.spare.iter_mut().all(|pane| pane.window().is_some());
    if is_made && !self.is_ready {
      self.is_ready = true;
      (self.outside.says)(Said::Ready);
      self.every(ALIVE, Some(ALIVE_EVERY));
    }
  }

  fn looks(&mut self) {
    self.follows_the_animations();
    let input = last_input();
    let before = self.last_input.replace(input);
    // The input of an agent counts for Windows like that of the person.
    let was_away = before.is_some_and(|before| input.wrapping_sub(before) > AWAY_AFTER_MILLIS);
    if was_away && !self.crew.has_the_mouse() {
      self.touched.came_back = Some(Instant::now());
    }
    // Windows does not say that the pointer has left a window that has moved away from it.
    let over = self.shown.iter().find(|(mark, _)| match mark.key {
      Key::Sign { who, monitor } => self.touched.pointed == Some((who, monitor)),
      _ => false,
    });
    if self.touched.held.is_none() && !over.is_some_and(|(mark, _)| pointer().is_some_and(|at| mark.place.has(at))) {
      self.touched.pointed = None;
    }
    self.arranges(true);
  }

  /// lurq reads it when one of its windows gets the focus, which none of these ever does.
  fn follows_the_animations(&mut self) {
    self.is_still = has_no_animations();
    self.app.theme().set_reduced_motion(Some(self.is_still));
  }

  fn arranges(&mut self, looks_around: bool) {
    let view = self.desktop.look(&self.crew.windows(), looks_around);
    let moment = moment(&view, self.is_still);
    self.crew.settle(&moment);
    let marks = scene(&self.crew, &view, &self.touched, moment.now, &self.app);
    // It can go while it is dragged, and then nobody says that it was dropped.
    self.touched.held.take_if(|(who, monitor)| {
      let sign = Key::Sign {
        who: *who,
        monitor: *monitor,
      };
      !marks.iter().any(|mark| mark.key == sign)
    });
    let awaits_a_window = self.shows_and_awaits_a_window(marks);

    let windows = self.crew.windows();
    let programs = windows.iter().filter_map(|window| view.windows.get(window));
    self.ears.listen_to(&programs.map(|seen| seen.process).collect());
    self.watched = windows.into_iter().collect();
    let is_at_work = !self.crew.all.is_empty();
    if !is_at_work {
      self.last_input = None;
    }
    if is_at_work != self.is_looking {
      self.is_looking = is_at_work;
      self.every(LOOK, is_at_work.then_some(LOOK_EVERY));
    }
    let steps = awaits_a_window || self.crew.is_on_its_way(moment.now);
    if steps != self.is_stepping {
      self.is_stepping = steps;
      self.every(STEP, steps.then_some(STEP_EVERY));
    }
    self.inbox.calls_again_for_the_rest();
  }

  fn every(&self, timer: usize, time: Option<Duration>) {
    // SAFETY: the window is one of this thread.
    unsafe {
      match time {
        Some(time) => {
          SetTimer(self.reader, timer, time.as_millis() as u32, None);
        }
        None => {
          KillTimer(self.reader, timer);
        }
      }
    }
  }

  fn open(&mut self, takes_presses: bool) -> Pane {
    self.opened += 1;
    let beside = self.desktop.out_of_sight();
    Pane::open(
      &self.app.window_opener(),
      self.opened,
      takes_presses,
      &self.inbox,
      beside,
    )
  }

  fn shows_and_awaits_a_window(&mut self, marks: Vec<Mark>) -> bool {
    let mut before = mem::take(&mut self.shown);
    // One that Windows has taken away is not used again.
    before.retain_mut(|(_, pane)| !pane.is_gone());
    self.spare.retain_mut(|pane| !pane.is_gone());
    let (kept, gone): (Vec<_>, Vec<_>) = before
      .into_iter()
      .partition(|(shown, _)| marks.iter().any(|mark| mark.key == shown.key));
    self.puts_away(gone.into_iter().map(|(_, pane)| pane).collect());

    let mut kept: HashMap<Key, (Mark, Pane)> = kept.into_iter().map(|(mark, pane)| (mark.key, (mark, pane))).collect();
    let now = Instant::now();
    let mut awaits_a_window = false;
    let mut says_something_new = false;
    for mark in marks {
      let takes_presses = matches!(mark.draws, Draws::Sign(_));
      let mut pane = match kept.remove(&mark.key) {
        Some((before, pane)) => {
          says_something_new |= says(&before) != says(&mark);
          self.stops_that_were.sees_a_change(&before, &mark, now, &self.app);
          pane
        }
        None => {
          let is_fit = |pane: &mut Pane| pane.takes_presses == takes_presses && pane.window().is_some();
          match self.spare.iter_mut().position(is_fit) {
            Some(at) => self.spare.remove(at),
            None => self.open(takes_presses),
          }
        }
      };
      pane.draws(Some(&mark.draws));
      awaits_a_window |= pane.window().is_none();
      self.shown.push((mark, pane));
    }
    // First the order, or one that comes from afar would lie over all others for a moment.
    let misplaced = self.puts_in_order_and_finds_the_misplaced(says_something_new);
    let beside = self.desktop.out_of_sight();
    for (mark, pane) in &mut self.shown {
      match misplaced.contains(&pane.number) {
        true => pane.is_put_away(beside),
        false => pane.moves_to(mark.place),
      }
    }
    self.keeps_one_ready();
    awaits_a_window
  }

  /// lurq needs a moment for a new window.
  fn keeps_one_ready(&mut self) {
    for takes_presses in [false, true] {
      if !self.spare.iter().any(|pane| pane.takes_presses == takes_presses) {
        let pane = self.open(takes_presses);
        self.spare.push(pane);
      }
    }
  }

  fn puts_away(&mut self, panes: Vec<Pane>) {
    let beside = self.desktop.out_of_sight();
    for mut pane in panes {
      pane.draws(None);
      pane.is_put_away(beside);
      let as_it = self
        .spare
        .iter()
        .filter(|spare| spare.takes_presses == pane.takes_presses);
      if as_it.count() < MOST_SPARE {
        self.spare.push(pane);
      } else {
        pane.close();
      }
    }
  }

  fn puts_in_order_and_finds_the_misplaced(&mut self, says_something_new: bool) -> HashSet<u64> {
    let mut last_above: HashMap<i64, i64> = HashMap::new();
    let mut misplaced = HashSet::new();
    let mut before_all = Vec::new();
    let (mut frames, mut cursors) = (Vec::new(), Vec::new());
    for (mark, pane) in &mut self.shown {
      let Some(ours) = pane.window().map(|window| window as i64) else {
        continue;
      };
      match mark.stands {
        Stands::RightAbove(window) => frames.push((pane.number, ours, window)),
        Stands::AboveWhatBelongsTo(window) => cursors.push((pane.number, ours, window)),
        Stands::BeforeAll => before_all.push((pane.number, ours)),
      }
    }
    for (number, ours, window) in frames {
      let below = last_above.entry(window).or_insert(window);
      if !put_right_above(ours, *below) {
        misplaced.insert(number);
      }
      *below = ours;
    }
    for (number, ours, window) in cursors {
      let below = last_above.get(&window).copied().unwrap_or(window);
      if !put_right_above(ours, front_of_what_belongs_to(window, below)) {
        misplaced.insert(number);
      }
      last_above.insert(window, ours);
    }
    let order: Vec<u64> = before_all.iter().map(|(number, _)| *number).collect();
    let has_lost_it = before_all.iter().any(|(_, ours)| !is_topmost(*ours));
    // Not again and again, for another program may do that as well.
    if order != self.before_all || has_lost_it || says_something_new {
      for (_, ours) in before_all {
        put_before_all(ours);
      }
      self.before_all = order;
    }
    misplaced
  }
}

fn says(mark: &Mark) -> Option<&Says> {
  match &mark.draws {
    Draws::Sign(sign) => Some(&sign.says),
    _ => None,
  }
}

fn moment(view: &View, is_still: bool) -> Moment<'_> {
  Moment {
    view,
    now: Instant::now(),
    is_still,
  }
}

fn window_of(act: &Act) -> Option<i64> {
  match act {
    Act::Uses { window, .. }
    | Act::Goes { window, .. }
    | Act::Presses { window, .. }
    | Act::Types { window, .. }
    | Act::Scrolls { window, .. }
    | Act::Drags { window, .. } => Some(*window),
    Act::Starts { .. } | Act::Rests | Act::HasTheMouse(_) | Act::WaitsForThePerson(_) => None,
  }
}

fn pointer() -> Option<Point> {
  let mut at = POINT::default();
  // SAFETY: `at` outlives the call.
  (unsafe { GetCursorPos(&mut at) } != 0).then_some(Point { x: at.x, y: at.y })
}
