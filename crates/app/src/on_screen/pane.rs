use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use super::inbox::{Inbox, Word};
use super::place::Area;
use super::scene::{Draws, SignOf};
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::DragEvent;
use lurq::app::window::WindowHandle;
use lurq::app::{WindowOpener, WindowOptions};
use lurq::components::Stack;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::on_screen::Point;
use simpleharness_ui::marks::{Cursor, Press, Sign};

#[cfg_attr(windows, path = "pane/windows.rs")]
#[cfg_attr(target_os = "macos", path = "pane/mac.rs")]
mod system;

use system::{cut_round, dress, may_be_pressed, moves, place, raw, scale};

const ALL: Dimension = Dimension::Pct(100.0);
const NAME: &str = "simpleharness";
const SIGN: &str = "sign";
const SMALLEST: (u32, u32) = (64, 64);
const HAND_TREMBLES: f32 = 4.0;

/// One that shows nothing stands out of sight. A hidden window would draw only once it is seen, and be empty for a moment.
pub struct Pane {
  pub number: u64,
  pub takes_presses: bool,
  handle: Arc<OnceLock<WindowHandle>>,
  draws: Signal<Option<Draws>>,
  window: Option<i64>,
  cut_to: Option<(i32, i32)>,
}

impl Pane {
  pub fn open(opener: &WindowOpener, number: u64, takes_presses: bool, inbox: &Inbox, beside: Point) -> Self {
    let (handle, draws) = (Arc::new(OnceLock::new()), Signal::new(None));
    let options = WindowOptions::new(NAME, SMALLEST.0, SMALLEST.1)
      .undecorated()
      .transparent()
      .skip_taskbar()
      .no_activate()
      .position(beside.x, beside.y);
    let options = if takes_presses {
      options
    } else {
      options.click_through()
    };
    let shows = Shows {
      number,
      draws: draws.clone(),
      inbox: inbox.clone(),
      window: handle.clone(),
    };
    let made = handle.clone();
    opener.open_with(options, move |app, tree| {
      let _ = made.set(tree.window().handle());
      tree.mount_root::<Drawn>(app, shows);
    });
    Self {
      number,
      takes_presses,
      handle,
      draws,
      window: None,
      cut_to: None,
    }
  }

  /// `None` until lurq has made it.
  pub fn window(&mut self) -> Option<i64> {
    if self.window.is_none() {
      let window = raw(self.handle.get()?)?;
      dress(window);
      self.window = Some(window);
    }
    self.window
  }

  pub fn draws(&self, new: Option<&Draws>) {
    if self.draws.with_untracked(|now| now.as_ref() != new) {
      self.draws.set(new.cloned());
    }
  }

  pub fn moves_to(&mut self, wanted: Area) {
    self.goes_to(wanted);
    if let Some(window) = self.window.filter(|_| self.takes_presses) {
      may_be_pressed(window, true);
    }
  }

  fn goes_to(&mut self, wanted: Area) {
    let Some(window) = self.window else { return };
    // Where the scale is another one, Windows has it resized while it moves.
    for _ in 0..2 {
      if place(window) == Some(wanted) {
        break;
      }
      moves(window, wanted);
    }
    if self.takes_presses && self.cut_to != Some(wanted.size()) {
      self.cut_to = Some(wanted.size());
      cut_round(window, wanted.size());
    }
  }

  /// As small as it can be, for its pictures are as large as it is.
  pub fn is_put_away(&mut self, beside: Point) {
    self.goes_to(Area::at(beside.x, beside.y, (SMALLEST.0 as i32, SMALLEST.1 as i32)));
    if let Some(window) = self.window {
      may_be_pressed(window, false);
    }
  }

  pub fn is_gone(&mut self) -> bool {
    self.window().is_some_and(|window| place(window).is_none())
  }

  pub fn close(&self) {
    if let Some(handle) = self.handle.get() {
      handle.close();
    }
  }
}

#[derive(Clone)]
struct Shows {
  number: u64,
  draws: Signal<Option<Draws>>,
  inbox: Inbox,
  window: Arc<OnceLock<WindowHandle>>,
}

impl Shows {
  fn window(&self) -> Option<i64> {
    raw(self.window.get()?)
  }
}

impl PartialEq for Shows {
  fn eq(&self, other: &Self) -> bool {
    self.number == other.number
  }
}

#[derive(Default)]
struct Grip {
  taken_at: (f32, f32),
  on_the_screen: Option<Point>,
  is_dragged: bool,
}

struct Drawn {
  is_told: AtomicBool,
  grip: Arc<Mutex<Grip>>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Drawn {
  type Props = Shows;

  fn create(ctx: &mut Ctx) -> Self {
    let shows = ctx.props::<Shows>().clone();
    let grip = Arc::new(Mutex::new(Grip::default()));
    let taken = grip.clone();
    Self {
      is_told: AtomicBool::new(false),
      grip,
      on_press: Arc::new(move |press| {
        // The release at the end of a drag is a click for lurq: the sign has gone along with the pointer.
        let mut grip = lock(&taken);
        if !grip.is_dragged {
          shows.inbox.put(Word::Pressed {
            pane: shows.number,
            press,
            at: grip.on_the_screen.take(),
          });
        }
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shows = ctx.props::<Shows>().clone();
    let (number, inbox) = (shows.number, shows.inbox.clone());
    // lurq draws for the first time once Windows has made the window.
    if !self.is_told.swap(true, Ordering::Relaxed) {
      inbox.put(Word::Made);
    }
    let ground = Stack::new().size(ALL, ALL);
    match shows.draws.get() {
      None => ground,
      Some(Draws::Frame(frame)) => ground.child(frame),
      Some(Draws::Cursor { agent, does }) => {
        let reach = Cursor::REACH_AROUND_TIP;
        ground.child(Cursor {
          agent,
          does,
          at: (reach.left, reach.top),
        })
      }
      Some(Draws::ChatName(name)) => ground.child(name),
      Some(Draws::Shadow(sign)) => ground.child(sign.drawn(self.on_press.clone()).shadow(ctx.app_ref())),
      Some(Draws::Sign(sign)) => {
        let says = |word: Word| {
          let inbox = inbox.clone();
          move || inbox.put(word.clone())
        };
        let points = |is_over_it| {
          says(Word::Pointed {
            pane: number,
            is_over_it,
          })
        };
        let (taken, moved, pressed) = (self.grip.clone(), self.grip.clone(), shows.clone());
        ground
          .on_mouse_enter(points(true))
          .on_mouse_leave(points(false))
          .on_drag_start(move |event: DragEvent| {
            let taken_at = (event.x, event.y);
            *lock(&taken) = Grip {
              taken_at,
              on_the_screen: pressed.window().and_then(|window| on_the_screen(window, taken_at)),
              is_dragged: false,
            };
          })
          .on_drag_move(move |event: DragEvent| {
            let mut grip = lock(&moved);
            let gone = (event.x - grip.taken_at.0, event.y - grip.taken_at.1);
            if !grip.is_dragged && gone.0.hypot(gone.1) < HAND_TREMBLES {
              return;
            }
            grip.is_dragged = true;
            // The place of the pointer is told within the window, and that goes along with it.
            if let Some(left_upper_corner) = shows.window().and_then(|window| on_the_screen(window, gone)) {
              shows.inbox.put(Word::Dragged {
                pane: number,
                left_upper_corner,
              });
            }
          })
          .on_drag_end({
            let dropped = says(Word::Dropped);
            move |_: DragEvent| dropped()
          })
          .child(sign.drawn(self.on_press.clone()))
      }
    }
  }
}

fn on_the_screen(window: i64, (x, y): (f32, f32)) -> Option<Point> {
  let scale = scale(window);
  let place = place(window)?;
  Some(Point {
    x: place.left + (x * scale).round() as i32,
    y: place.top + (y * scale).round() as i32,
  })
}

impl SignOf {
  pub fn drawn(&self, on_press: Arc<dyn Fn(Press) + Send + Sync>) -> Sign {
    Sign {
      id: SIGN.into(),
      agent: self.agent.clone(),
      says: self.says.clone(),
      is_small: self.is_small,
      on_press,
    }
  }
}

fn lock(grip: &Mutex<Grip>) -> MutexGuard<'_, Grip> {
  grip.lock().unwrap_or_else(PoisonError::into_inner)
}
