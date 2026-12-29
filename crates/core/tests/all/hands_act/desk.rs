use std::cell::RefCell;
use std::mem;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use simpleharness_core::hands::act::{Came, Desk, Event, Focus, Hit, Layout, Touches};
use simpleharness_core::hands::{Handle, Point, Trouble};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;

const LONG: Duration = Duration::from_secs(60 * 60);

/// Nothing that is sent here reaches a window, the mouse or the keyboard.
#[derive(Clone, Default)]
pub struct MadeUpDesk(Rc<RefCell<State>>);

type Happens = Rc<dyn Fn(&MadeUpDesk, usize)>;
type SaysLayout = Rc<dyn Fn() -> Option<Box<dyn Layout>>>;
type TakesNot = Rc<dyn Fn(usize, &[Event]) -> bool>;
type Meanwhile = Box<dyn FnOnce()>;

#[derive(Default)]
struct State {
  later: Duration,
  front: Option<Handle>,
  fronts: Vec<Came>,
  focus: Option<Focus>,
  at: Option<Handle>,
  covered: Option<(Handle, Instant)>,
  covered_only: Option<(Point, Handle)>,
  is_busy_when_asked_next: bool,
  has_no_animations: bool,
  pointer: Point,
  touched: Option<Instant>,
  touches: Touches,
  hits: Vec<Hit>,
  holds_ctrl_for: Option<Duration>,
  holds_ctrl_until: Option<Instant>,
  meanwhile: Option<Meanwhile>,
  sent: Vec<Vec<Event>>,
  sent_at: Vec<Instant>,
  takes_not: Option<TakesNot>,
  layout: Option<SaysLayout>,
  brought: Vec<Handle>,
  stays: bool,
  screen_begins: Option<Point>,
  refuses: Option<Trouble>,
  when_sent: Option<Happens>,
  when_brought: Option<Happens>,
}

impl State {
  fn now(&self) -> Instant {
    Instant::now() + self.later
  }

  fn comes_to_the_front(&mut self, window: Handle) {
    if self.front.replace(window) != Some(window) {
      let came = Came::now(window, self.now(), self.touches);
      self.fronts.push(came);
    }
  }
}

impl MadeUpDesk {
  pub fn new(front_of_the_person: Handle) -> Self {
    let desk = Self::default();
    desk.0.borrow_mut().front = Some(front_of_the_person);
    desk
  }

  /// As the real one does, which is made for one call: nothing is known of what came before.
  pub fn begins_anew(&self) {
    self.0.borrow_mut().fronts.clear();
  }

  pub fn later_events_come_after(&self, how_long: Duration) {
    self.0.borrow_mut().later += how_long;
  }

  pub fn comes_to_the_front(&self, window: Handle) {
    self.0.borrow_mut().comes_to_the_front(window);
  }

  /// The hands hear of it only when they look the next time.
  pub fn has_come_to_the_front_at(&self, when: Instant, window: Handle) {
    let mut state = self.0.borrow_mut();
    let came = Came::now(window, when, state.touches);
    state.front = Some(window);
    state.fronts.push(came);
  }

  pub fn focuses(&self, window: Handle, is_password: bool) {
    self.0.borrow_mut().focus = Some(Focus {
      window,
      control: Some(0),
      is_password,
    });
  }

  pub fn does_not_say_what_has_the_focus_in(&self, window: Handle) {
    self.0.borrow_mut().focus = Some(Focus {
      window,
      control: None,
      is_password: false,
    });
  }

  pub fn focuses_control(&self, window: Handle, control: u32) {
    self.0.borrow_mut().focus = Some(Focus {
      window,
      control: Some(control),
      is_password: false,
    });
  }

  pub fn has_layout(&self, says: impl Fn() -> Option<Box<dyn Layout>> + 'static) {
    self.0.borrow_mut().layout = Some(Rc::new(says));
  }

  /// Without it, whatever really stands there.
  pub fn covers(&self, window: Handle) {
    self.0.borrow_mut().at = Some(window);
  }

  pub fn is_covered_for(&self, how_long: Duration, window: Handle) {
    self.0.borrow_mut().covered = Some((window, Instant::now() + how_long));
  }

  pub fn covers_only(&self, place: Option<(Point, Handle)>) {
    self.0.borrow_mut().covered_only = place;
  }

  pub fn person_is_busy_when_asked_next(&self) {
    self.0.borrow_mut().is_busy_when_asked_next = true;
  }

  pub fn person_touches(&self) {
    let mut state = self.0.borrow_mut();
    state.touched = Some(state.now());
  }

  pub fn person_types(&self) {
    self.person_touches();
    let mut state = self.0.borrow_mut();
    state.touches.key = state.touched;
    let hit = state.front.map(|front| Hit::on(front, state.now()));
    state.hits.extend(hit);
  }

  pub fn person_presses_ctrl_n(&self) {
    self.person_types();
    let mut state = self.0.borrow_mut();
    let hits = |window| Hit::on(window, state.now());
    state.touches.command = state.front.map(hits);
  }

  pub fn person_types_without_a_pause(&self) {
    let mut state = self.0.borrow_mut();
    state.touched = Some(Instant::now() + LONG);
    state.touches.key = state.touched;
  }

  pub fn person_holds_ctrl(&self, how_long: Duration, meanwhile: impl FnOnce() + 'static) {
    let mut state = self.0.borrow_mut();
    state.holds_ctrl_for = Some(how_long);
    state.meanwhile = Some(Box::new(meanwhile));
  }

  pub fn person_moves_to(&self, point: Point) {
    self.person_touches();
    let mut state = self.0.borrow_mut();
    state.pointer = point;
    state.touches.mouse = state.touched;
  }

  pub fn person_clicks(&self, window: Handle) {
    let clicked = self.person_clicks_and_nothing_comes(window);
    self.comes_to_the_front(clicked);
  }

  pub fn person_clicks_and_nothing_comes(&self, window: Handle) -> Handle {
    self.person_moves_to(self.is_at());
    let mut state = self.0.borrow_mut();
    let click = Hit::on(window, state.now());
    state.touches.click = Some(click);
    state.hits.push(click);
    click.window
  }

  pub fn person_switches_to(&self, window: Handle) {
    self.person_touches();
    let mut state = self.0.borrow_mut();
    state.touches.window_switch = state.touched;
    state.comes_to_the_front(window);
  }

  pub fn lets_nobody_to_the_front(&self) {
    self.0.borrow_mut().stays = true;
  }

  pub fn has_a_screen_that_begins_at(&self, point: Point) {
    self.0.borrow_mut().screen_begins = Some(point);
  }

  pub fn refuses(&self, why: Trouble) {
    self.0.borrow_mut().refuses = Some(why);
  }

  pub fn when_sent(&self, happens: impl Fn(&Self, usize) + 'static) {
    self.0.borrow_mut().when_sent = Some(Rc::new(happens));
  }

  pub fn when_brought(&self, happens: impl Fn(&Self, usize) + 'static) {
    self.0.borrow_mut().when_brought = Some(Rc::new(happens));
  }

  pub fn turns_the_animations_off(&self) {
    self.0.borrow_mut().has_no_animations = true;
  }

  pub fn sent(&self) -> Vec<Vec<Event>> {
    self.0.borrow().sent.clone()
  }

  pub fn sent_at(&self) -> Vec<Instant> {
    self.0.borrow().sent_at.clone()
  }

  pub fn does_not_take(&self, which: impl Fn(usize, &[Event]) -> bool + 'static) {
    self.0.borrow_mut().takes_not = Some(Rc::new(which));
  }

  pub fn brought(&self) -> Vec<Handle> {
    self.0.borrow().brought.clone()
  }

  pub fn is_at(&self) -> Point {
    self.0.borrow().pointer
  }

  pub fn is_in_front(&self) -> Option<Handle> {
    self.0.borrow().front
  }

  pub fn typed(&self) -> String {
    let sent = self.sent().into_iter().flatten();
    let units = sent.flat_map(|event| match event {
      Event::Sign(sign) => sign.encode_utf16(&mut [0; 2]).to_vec(),
      _ => Vec::new(),
    });
    String::from_utf16_lossy(&units.collect::<Vec<_>>())
  }
}

impl Desk for MadeUpDesk {
  fn is_free(&mut self) -> Result<(), Trouble> {
    self.0.borrow().refuses.clone().map_or(Ok(()), Err)
  }

  fn front(&self) -> Option<Handle> {
    self.is_in_front()
  }

  fn fronts(&mut self) -> Vec<Came> {
    let mut state = self.0.borrow_mut();
    let now = state.front.map(|front| Came::now(front, state.now(), state.touches));
    mem::take(&mut state.fronts).into_iter().chain(now).collect()
  }

  fn bring(&mut self, window: Handle) {
    let (happens, count) = {
      let mut state = self.0.borrow_mut();
      state.brought.push(window);
      if !state.stays {
        state.comes_to_the_front(window);
      }
      (state.when_brought.clone(), state.brought.len())
    };
    if let Some(happens) = happens {
      happens(self, count);
    }
  }

  fn focus(&mut self) -> Option<Focus> {
    let state = self.0.borrow();
    let front = state.front.map(|window| Focus {
      window,
      control: Some(0),
      is_password: false,
    });
    state.focus.or(front)
  }

  fn window_at(&self, point: Point) -> Option<Handle> {
    // SAFETY: it only asks which window is there.
    let real = unsafe { WindowFromPoint(POINT { x: point.x, y: point.y }) };
    let state = self.0.borrow();
    let covered = state.covered.filter(|(_, until)| Instant::now() < *until);
    let covered_only = state.covered_only.filter(|(place, _)| *place == point);
    let made_up = covered
      .map(|(window, _)| window)
      .or(covered_only.map(|(_, window)| window));
    let made_up = made_up.or(state.at);
    made_up.or((!real.is_invalid()).then(|| real.into()))
  }

  fn pointer(&self) -> Option<Point> {
    Some(self.is_at())
  }

  fn idle(&mut self) -> Result<Duration, Trouble> {
    if mem::take(&mut self.0.borrow_mut().is_busy_when_asked_next) {
      return Ok(Duration::ZERO);
    }
    let state = self.0.borrow();
    let idle = |touched| state.now().saturating_duration_since(touched);
    Ok(state.touched.map_or(LONG, idle))
  }

  fn touches(&mut self) -> Touches {
    self.0.borrow().touches
  }

  fn is_modifier_held(&self) -> bool {
    // What somebody really holds just now the windows of the test see too, so it waits until they do not.
    let ends = Instant::now() + Duration::from_secs(30);
    // SAFETY: it only asks for the state of a key.
    let is_down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    while [VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(is_down) && Instant::now() < ends {
      thread::sleep(Duration::from_millis(5));
    }
    let mut state = self.0.borrow_mut();
    // Counted from the first question, for on a busy computer that can come later than they would let go.
    if let Some(how_long) = state.holds_ctrl_for.take() {
      state.holds_ctrl_until = Some(Instant::now() + how_long);
    }
    let is_held = state.holds_ctrl_until.is_some_and(|until| Instant::now() < until);
    let meanwhile = state.meanwhile.take_if(|_| is_held);
    drop(state);
    if let Some(meanwhile) = meanwhile {
      meanwhile();
    }
    is_held
  }

  fn has_no_animations(&self) -> bool {
    self.0.borrow().has_no_animations
  }

  fn has_the_person_been_in(&mut self, window: Handle, since: Instant) -> bool {
    let state = self.0.borrow();
    let is_so = |hit: &Hit| hit.when >= since && hit.is_in_the_app_of(window);
    state.hits.iter().any(is_so)
  }

  fn layout(&mut self, _window: Handle) -> Option<Box<dyn Layout>> {
    self.0.borrow().layout.as_ref().and_then(|says| says())
  }

  fn send(&mut self, events: &[Event]) -> Result<(), Trouble> {
    let (happens, count) = {
      let mut state = self.0.borrow_mut();
      for event in events {
        if let Event::Move(to) = event {
          let begins = state.screen_begins.unwrap_or(Point {
            x: i32::MIN,
            y: i32::MIN,
          });
          state.pointer = Point {
            x: to.x.max(begins.x),
            y: to.y.max(begins.y),
          };
        }
      }
      state.sent.push(events.to_vec());
      state.sent_at.push(Instant::now());
      let count = state.sent.len();
      if state
        .takes_not
        .as_ref()
        .is_some_and(|takes_not| takes_not(count, events))
      {
        return Err(Trouble::Refused("Windows did not take it.".into()));
      }
      (state.when_sent.clone(), state.sent.len())
    };
    if let Some(happens) = happens {
      happens(self, count);
    }
    Ok(())
  }
}
