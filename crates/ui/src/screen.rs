mod backstage;
mod camera;
mod files;
#[cfg(target_os = "macos")]
pub mod first_thread;
mod pen;
mod pointer;

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::ops::DerefMut;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, DraggedPaths, ImeEvent, MouseButton, ScrollPhase, TouchPhase};
use lurq::app::open_url::{self, StandIn};
use lurq::app::profiler::{Phase, RecordingOptions, SampleData};
use lurq::app::runtime::{ClipboardReader, ClipboardWriter};
use lurq::app::theme::MotionDuration;
use lurq::app::window::{Appearance, SafeAreaInsets, WindowHandle};
use lurq::app::{App, Tree};
use lurq::components::{
  ChromeBorderPolicy, ChromeTitleBar, Column, OBJECT_CHARACTER, ResizeHandlePolicy, WindowChrome,
};
use lurq::core::{ElementRect, NodeId};
use lurq::images::wait_for_decoded_images;
use lurq::layout::quad::Quad;
use lurq::layout::render_list::RenderList;
use lurq::mcp::McpHandle;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, ElementRef, WindowControl};
use simpleharness_link::settings::Theme;

use self::backstage::lock;
pub use self::backstage::{Backstage, PATIENCE, now, time, zone};
pub use self::camera::png;
use self::camera::{Aside, Camera};
use self::pen::Pen;
pub use self::pointer::{Control, Pointed};
use crate::dialogs::Dialog;
use crate::i18n;
use crate::keys::Stroke;
use crate::theme::{self, Shade};
use crate::window::Around;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Default)]
struct Wheel {
  pressed_at: (f32, f32),
  is_at: (f32, f32),
}

/// Of a window that the system rounds.
pub const CORNERS: f32 = if cfg!(target_os = "macos") { 10.0 } else { 8.0 };

/// What does again what Ctrl+Z has taken back.
pub const REDO: &str = if cfg!(target_os = "macos") {
  "Ctrl+Shift+Z"
} else {
  "Ctrl+Y"
};

pub const DELETES_WORD_BEFORE: &str = if cfg!(target_os = "macos") {
  "Alt+Backspace"
} else {
  "Ctrl+Backspace"
};

pub const DELETES_WORD_AFTER: &str = if cfg!(target_os = "macos") {
  "Alt+Delete"
} else {
  "Ctrl+Delete"
};

pub const STEERS: &str = if cfg!(target_os = "macos") {
  "⌘↩ to steer"
} else {
  "Ctrl+Enter to steer"
};

pub fn written_with_ctrl(key: &str) -> String {
  match (cfg!(target_os = "macos"), key) {
    (true, "Enter") => "⌘↩".to_owned(),
    (true, _) => format!("⌘{key}"),
    (false, _) => format!("Ctrl {key}"),
  }
}

pub struct Screen {
  backstage: Arc<Backstage>,
  app: App,
  tree: Tree,
  size: (u32, u32),
  pressed: Instant,
  moving: Instant,
  frames_take: Duration,
  draws_on_another_thread: bool,
  has_no_time_to_draw: bool,
  down: HashSet<String>,
  wheel: Wheel,
  clipboard: Arc<Clipboard>,
  camera: Option<Camera>,
  pen: Option<Pen>,
  aside: Option<Aside>,
  files: Option<McpHandle>,
  _browser: StandIn,
}

impl Screen {
  pub fn new(backstage: &Arc<Backstage>, size: (u32, u32)) -> Self {
    let mut app = App::new();
    app.set_tokio_handle(backstage.runtime());
    theme::install(&mut app);
    i18n::install(&app, &[]);
    let mut tree = Tree::new();
    tree.resize(size.0, size.1);
    tree.window().handle().set_rounded_corners(true);
    let clipboard = Arc::new(Clipboard::default());
    tree.set_clipboard_reader(Some(clipboard.clone()));
    tree.set_clipboard_writer(Some(clipboard.clone()));
    tree.set_timer_clock(Some(backstage.moment()));
    let now = Instant::now();
    Self {
      backstage: backstage.clone(),
      app,
      tree,
      size,
      pressed: now,
      moving: now,
      frames_take: Duration::ZERO,
      draws_on_another_thread: false,
      has_no_time_to_draw: false,
      down: HashSet::new(),
      wheel: Wheel::default(),
      clipboard,
      camera: None,
      pen: None,
      aside: None,
      files: None,
      _browser: open_url::stand_in(backstage.browser()),
    }
  }

  pub fn app(&self) -> &App {
    &self.app
  }

  pub fn window(&self) -> WindowHandle {
    self.tree.window().handle()
  }

  pub fn show<C: Component>(&mut self, props: C::Props) {
    self.tree.mount_root::<C>(&mut self.app, props);
    self.turn();
  }

  /// One part alone, on a panel. `provides` is for what it finds in the context besides `around`.
  pub fn show_part<D: Dialog>(
    &mut self,
    around: Around<D>,
    provides: impl Fn(&mut Ctx) + Send + Sync + 'static,
    draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static,
  ) {
    self.show::<Part<D>>(PartProps {
      around,
      provides: Arc::new(provides),
      draws: Arc::new(draws),
    });
  }

  pub fn turn(&mut self) {
    let moment = self.backstage.moment();
    self.tree.set_timer_clock(Some(moment));
    self.tree.tick_timers_at(moment);
    self.tree.tick_futures();
    if self.tree.needs_redraw() && !self.has_no_time_to_draw {
      if self.pen.is_none() {
        self.moving += Duration::from_millis(100);
      }
      self.tree.set_animation_clock(Some(self.moving));
      self.pass();
      while self.pen.is_none() && self.tree.has_frame_callbacks() {
        self.moving += Duration::from_millis(100);
        self.tree.set_animation_clock(Some(self.moving));
        self.pass();
      }
    }
  }

  fn pass(&mut self) {
    self.draws();
    if !self.frames_take.is_zero() {
      self.backstage.wait(self.frames_take);
    }
    match self.draws_on_another_thread {
      true => self.backstage.clock.frame_is_handed_over(),
      false => self.backstage.clock.frame_is_on_the_screen(),
    }
  }

  fn draws(&mut self) {
    match (&self.pen, &self.aside) {
      (Some(pen), _) => pen.draw(&mut self.tree, &mut self.app),
      (None, Some(aside)) => {
        self.tree.pass(&mut self.app, aside);
      }
      (None, None) => {
        self.tree.pass_headless(&mut self.app);
      }
    }
  }

  /// A page of the browser is drawn only in a window. This one stands past every screen.
  pub fn has_a_window(&mut self) {
    Pen::draws_nothing(&mut self.tree);
    self.aside = Some(Aside::past_every_screen(self.size));
    self.files = Some(self.opens_no_dialog_of_the_system());
    self.tree.request_redraw();
    self.turn();
  }

  pub fn draws_on_another_thread(&mut self) {
    self.draws_on_another_thread = true;
  }

  pub fn before_the_next_frame(&mut self, does: impl FnOnce(&mut Self)) {
    self.has_no_time_to_draw = true;
    does(self);
    self.has_no_time_to_draw = false;
    self.turn();
  }

  pub fn frames_take(&mut self, time: Duration) {
    self.frames_take = time;
  }

  pub fn pressed_before(&mut self, time: Duration, does: impl FnOnce(&mut Self)) {
    self.backstage.clock.presses_have_waited(time);
    does(self);
    self.backstage.clock.presses_have_waited(Duration::ZERO);
  }

  /// What is pressed from now on only begins to move, until `after`, `rest` or `wait` lets time pass.
  pub fn hold_still(&mut self) {
    self.pen = Some(Pen::before(&mut self.tree));
    self.rest();
  }

  #[track_caller]
  fn pen(&self) -> &Pen {
    self.pen.as_ref().expect("`hold_still` comes first")
  }

  /// Colours and corners are only in what lurq hands to the graphics card, and so is how much of something is seen.
  #[track_caller]
  pub fn drawn(&self) -> RenderList {
    self.pen().drawn()
  }

  #[track_caller]
  pub fn is_seen(&mut self, id: &str) -> bool {
    self.seen(id) > 0.0
  }

  /// From 0 to 1. What waits for the pointer or the focus is there before that, and only its letters are not drawn.
  #[track_caller]
  pub fn seen(&mut self, id: &str) -> f32 {
    let (bounds, list) = (self.bounds(id), self.drawn());
    let letters = list.glyphs.iter().filter(|glyph| {
      let (x, y) = (glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0);
      (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
    });
    let seen = letters.map(|glyph| {
      let around = list.layers.iter();
      let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
      glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
    });
    seen.fold(0.0, f32::max)
  }

  /// In degrees, of the letter or symbol that is turned the most.
  #[track_caller]
  pub fn turned(&mut self, id: &str) -> f32 {
    let (bounds, list) = (self.bounds(id), self.drawn());
    let glyphs = list.glyphs.iter().filter(|glyph| {
      // What is turned has its first corner where that is after the turn.
      let ([a, b, c, d], (across, down)) = (glyph.transform, (glyph.width / 2.0, glyph.height / 2.0));
      let (x, y) = (glyph.x + a * across + c * down, glyph.y + b * across + d * down);
      (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
    });
    let angles = glyphs.map(|glyph| glyph.transform[1].atan2(glyph.transform[0]).to_degrees().abs());
    angles.fold(0.0, f32::max)
  }

  /// For what moves alone. What waits for its time, such as a tip, comes with `wait`.
  #[track_caller]
  pub fn after(&mut self, time: Duration) {
    self.pen();
    self.moving += time;
    self.tree.request_redraw();
    self.turn();
  }

  /// As a window, it draws only the frames that something moves or changes in. The caret is not counted: lurq tells nobody
  /// when it blinks.
  #[track_caller]
  pub fn draws_in(&mut self, time: Duration) -> usize {
    const FRAME: Duration = Duration::from_millis(16);
    self.pen();
    let until = self.moving + time;
    let mut drawn = 0;
    while self.moving < until {
      self.moving += FRAME;
      self.backstage.wait(FRAME);
      self.backstage.catches_up();
      let moment = self.backstage.moment();
      self.tree.set_timer_clock(Some(moment));
      self.tree.tick_timers_at(moment);
      self.tree.tick_futures();
      self.tree.set_animation_clock(Some(self.moving));
      let moves = self.tree.next_timeline_change().is_some_and(|at| at <= self.moving);
      if moves || self.tree.needs_redraw() {
        self.pass();
        drawn += 1;
      }
    }
    drawn
  }

  #[track_caller]
  pub fn glides(&mut self, lasts: Duration, measure: impl Fn(&mut Self) -> f32, does: impl FnOnce(&mut Self)) {
    self.hold_still();
    let begins = measure(self);
    does(self);
    self.settle();
    self.after(Duration::ZERO);
    assert_eq!(measure(self), begins, "it only begins");
    self.after(lasts / 2);
    let half = measure(self);
    self.after(lasts - lasts / 2);
    self.after(Duration::ZERO);
    let ends = measure(self);
    let (least, most) = (begins.min(ends), begins.max(ends));
    assert!(half > least && half < most, "from {begins} by {half} to {ends}");
    self.draws_in(Duration::from_secs(1));
    assert_eq!(measure(self), ends, "it stays there");
    assert_eq!(self.draws_in(Duration::from_secs(1)), 0, "it draws on");
  }

  #[track_caller]
  pub fn rest(&mut self) {
    for _ in 0..3 {
      self.after(Duration::from_secs(1));
    }
  }

  pub fn lasts(&self, duration: MotionDuration) -> Duration {
    self.app.theme().duration_value(duration)
  }

  pub fn reduce_motion(&mut self) {
    self.app.theme().set_reduced_motion(Some(true));
    self.tree.request_redraw();
    self.turn();
  }

  #[track_caller]
  pub fn until(&mut self, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
    until_within(&mut &mut *self, PATIENCE, what, |screen| holds(screen));
  }

  #[track_caller]
  pub fn awaits(&mut self, text: &str) {
    self.until(&format!("“{text}” is on the screen"), |screen| screen.shows(text));
  }

  #[track_caller]
  pub fn awaits_id(&mut self, id: &str) {
    self.until(&format!("`{id}` is there"), |screen| screen.is_there(id));
  }

  #[track_caller]
  pub fn settle(&mut self) {
    let began = Instant::now();
    loop {
      self.backstage.settle();
      let before = self.backstage.pulse();
      for _ in 0..3 {
        self.turn();
        wait_for_decoded_images(PATIENCE);
      }
      // What is drawn can ask for more.
      if before.is_some() && self.backstage.pulse() == before {
        return;
      }
      self.backstage.is_patient(began, "the window asks for nothing more");
    }
  }

  #[track_caller]
  pub fn wait(&mut self, time: Duration) {
    self.backstage.wait(time);
    if self.pen.is_some() {
      self.after(time);
    }
    self.settle();
  }

  /// Also if one has to scroll to it, see `in_view`.
  pub fn shows(&mut self, text: &str) -> bool {
    self.texts().contains(text)
  }

  pub fn texts(&mut self) -> String {
    let mut texts = Vec::new();
    if let Some(root) = self.tree.root() {
      gather(root, &mut texts);
    }
    texts.join(" ")
  }

  pub fn is_there(&self, id: &str) -> bool {
    self.found(id).is_some()
  }

  fn found(&self, id: &str) -> Option<ElementRef<'_>> {
    let mut around = Vec::new();
    way_to(self.tree.root()?, id, &mut around)
  }

  /// Whether its middle is seen without scrolling. It is not noticed if something lies over it, or cuts it off where nobody
  /// can scroll.
  #[track_caller]
  pub fn in_view(&mut self, id: &str) -> bool {
    let (x, y) = self.bounds(id).center();
    let mut around = Vec::new();
    if let Some(root) = self.tree.root() {
      way_to(root, id, &mut around);
    }
    let mut parts = vec![(0.0, 0.0, self.size.0 as f32, self.size.1 as f32)];
    for scrolls in around {
      let scrolls = self.tree.find_element(|element| element.node_id() == scrolls);
      let bounds = scrolls.expect("it was there just now").bounds();
      parts.push((bounds.x, bounds.y, bounds.width, bounds.height));
    }
    parts
      .into_iter()
      .all(|(left, top, width, height)| (left..left + width).contains(&x) && (top..top + height).contains(&y))
  }

  #[track_caller]
  pub fn text(&self, id: &str) -> String {
    let Some(element) = self.found(id) else { self.lacks(id) };
    let mut texts = Vec::new();
    gather(element, &mut texts);
    texts.join(" ")
  }

  #[track_caller]
  pub fn value(&mut self, id: &str) -> String {
    let field = self
      .tree
      .get_element_by_id_mut(id)
      .and_then(|field| field.as_text_input());
    let Some(value) = field.map(|field| field.value()) else {
      self.lacks(id)
    };
    value
  }

  #[track_caller]
  pub fn label(&mut self, id: &str) -> String {
    self.said(id, "a11y_name").unwrap_or_else(|| self.text(id))
  }

  #[track_caller]
  pub fn said(&mut self, id: &str, name: &str) -> Option<String> {
    let Some(element) = self.tree.get_element_by_id_mut(id) else {
      self.lacks(id)
    };
    element.description(name)
  }

  #[track_caller]
  pub fn bounds(&mut self, id: &str) -> ElementRect {
    // News from another thread can have rebuilt it since the last frame, and then it has no place yet.
    for _ in 0..5 {
      if let Some(bounds) = self.laid_out(id) {
        return bounds;
      }
      self.turn();
    }
    self.lacks(id)
  }

  /// None as well for what has been built since the last frame.
  pub fn laid_out(&mut self, id: &str) -> Option<ElementRect> {
    self.tree.get_element_by_id_mut(id)?.bounds()
  }

  /// The lowest first.
  pub fn painted(&self) -> Vec<Quad> {
    self.tree.painted_quads()
  }

  /// Which button of the window would take a press at this point.
  pub fn window_button(&self, x: f32, y: f32) -> Option<WindowControl> {
    self.tree.window_control_at(x, y)
  }

  pub fn focus(&self) -> Option<String> {
    self.tree.focused_element()?.id().map(str::to_owned)
  }

  pub fn has_ring(&self) -> bool {
    self.tree.focus_visible()
  }

  pub fn ids(&self, begin: &str) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(root) = self.tree.root() {
      each(root, 0, &mut |element, _| {
        ids.extend(element.id().filter(|id| id.starts_with(begin)).map(str::to_owned));
      });
    }
    ids
  }

  /// What reaches over the left or the right side of what it stands in, from the element with this id on. What stands in
  /// something that scrolls is not looked at, for one can come to it.
  #[track_caller]
  pub fn sticks_out_of(&mut self, id: &str) -> Vec<String> {
    let mut inside = Vec::new();
    match self.found(id) {
      Some(element) => in_sight(element, &mut inside),
      None => self.lacks(id),
    }
    let mut bounds_of = |element: NodeId| {
      let element = self.tree.find_element(|other| other.node_id() == element);
      element.map(|element| element.bounds())
    };
    let mut out = Vec::new();
    for Inside { element, room, what } in inside {
      let (Some(bounds), Some(room)) = (bounds_of(element), bounds_of(room)) else {
        continue;
      };
      let (left, right) = (bounds.x - room.x, bounds.x + bounds.width - room.x);
      if bounds.width > 0.0 && (left < -0.5 || right > room.width + 0.5) {
        out.push(format!("{what} from {left} to {right} of {}", room.width));
      }
    }
    out
  }

  pub fn outline(&self) -> String {
    let mut outline = String::new();
    if let Some(root) = self.tree.root() {
      each(root, 0, &mut |element, deep| {
        let (id, text) = (element.id(), element.text_content().filter(|text| !text.is_empty()));
        if id.is_none() && text.is_none() {
          return;
        }
        let _ = write!(outline, "{:deep$}{}", "", element.tag_name());
        if let Some(id) = id {
          let _ = write!(outline, " #{id}");
        }
        if let Some(text) = text {
          let _ = write!(outline, " {text:?}");
        }
        outline.push('\n');
      });
    }
    outline
  }

  #[track_caller]
  fn lacks(&self, id: &str) -> ! {
    panic!("there is no `{id}` on the screen:\n{}", self.outline())
  }

  pub fn is_light(&self) -> bool {
    self.app.theme().appearance() == Appearance::Light
  }

  #[track_caller]
  pub fn hover(&mut self, id: &str) {
    let (x, y) = self.point(id);
    self.hover_at(x, y);
  }

  pub fn hover_at(&mut self, x: f32, y: f32) {
    self.tree.mouse_move(x, y);
    self.turn();
  }

  #[track_caller]
  pub fn hold_down(&mut self, id: &str) {
    let (x, y) = self.press(id, MouseButton::Left, 0);
    self.tree.mouse_down(x, y, MouseButton::Left);
    self.turn();
  }

  pub fn let_go_at(&mut self, x: f32, y: f32) {
    self.tree.mouse_up(x, y, MouseButton::Left);
    self.turn();
  }

  pub fn leave(&mut self) {
    self.tree.mouse_leave_window();
    self.turn();
  }

  #[track_caller]
  pub fn click(&mut self, id: &str) {
    self.press(id, MouseButton::Left, 1);
  }

  /// For what has no `id`, because lurq has made it.
  #[track_caller]
  pub fn click_text(&mut self, text: &str) {
    self.turn();
    let found = self.tree.find_element(|element| element.text_content() == Some(text));
    let bounds = found.map(|element| element.bounds());
    let Some((x, y)) = bounds.map(|bounds| bounds.center()) else {
      panic!("nothing on the screen says “{text}”:\n{}", self.outline());
    };
    self.click_at(x, y, MouseButton::Left, 1);
  }

  #[track_caller]
  pub fn double_click(&mut self, id: &str) {
    self.press(id, MouseButton::Left, 2);
  }

  #[track_caller]
  pub fn right_click(&mut self, id: &str) {
    self.press(id, MouseButton::Right, 1);
  }

  #[track_caller]
  fn press(&mut self, id: &str, button: MouseButton, times: u32) -> (f32, f32) {
    self.hover(id);
    let (mut x, mut y) = self.point(id);
    // What came up meanwhile moves it only once it is laid out, and on some screens something comes all the time.
    for _ in 0..5 {
      if !self.tree.needs_redraw() {
        break;
      }
      (x, y) = self.point(id);
    }
    self.click_at(x, y, button, times);
    (x, y)
  }

  /// As a reader of the screen does it, and `ui click`: there is no pointer that goes down.
  #[track_caller]
  pub fn press_without_a_pointer(&mut self, id: &str) {
    self.turn();
    match self.tree.get_element_by_id_mut(id) {
      Some(mut element) => element.click(),
      None => self.lacks(id),
    }
    self.turn();
  }

  #[track_caller]
  pub fn click_at(&mut self, x: f32, y: f32, button: MouseButton, times: u32) {
    self.presses(x, y, button, times);
    self.turn();
  }

  fn presses(&mut self, x: f32, y: f32, button: MouseButton, times: u32) {
    // Two presses of a test come so quickly that they would be a double press.
    self.pressed += Duration::from_secs(2);
    self.tree.set_press_clock(Some(self.pressed));
    self.tree.mouse_move(x, y);
    for _ in 0..times {
      self.tree.mouse_down(x, y, button);
      self.tree.mouse_up(x, y, button);
    }
  }

  #[track_caller]
  pub fn tap_with_finger(&mut self, id: &str) {
    let (x, y) = self.bounds(id).center();
    self.tap_at(x, y);
  }

  /// For a field in a sheet, whose bounds are not where it stands.
  #[track_caller]
  pub fn begins_to_write_in(&mut self, id: &str) {
    match self.tree.get_element_by_id_mut(id) {
      Some(mut element) => element.focus(),
      None => self.lacks(id),
    }
    self.turn();
    self.key("End");
  }

  #[track_caller]
  pub fn hold_with_finger(&mut self, id: &str) {
    let (x, y) = self.bounds(id).center();
    self.tree.touch_long_press(x, y);
    self.turn();
  }

  pub fn tap_at(&mut self, x: f32, y: f32) {
    self.pressed += Duration::from_secs(2);
    self.tree.set_press_clock(Some(self.pressed));
    for phase in [TouchPhase::Start, TouchPhase::End] {
      self.tree.finger(1, phase, x, y, None);
    }
    self.turn();
  }

  pub fn swipe(&mut self, from: (f32, f32), to: (f32, f32)) {
    self.pressed += Duration::from_secs(2);
    self.tree.set_press_clock(Some(self.pressed));
    self.tree.finger(1, TouchPhase::Start, from.0, from.1, None);
    for part in 1..=10 {
      let part = part as f32 / 10.0;
      let at = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
      self.pressed += Duration::from_millis(20);
      self.tree.set_press_clock(Some(self.pressed));
      self.tree.finger(1, TouchPhase::Move, at.0, at.1, None);
      self.turn();
    }
    self.tree.finger(1, TouchPhase::End, to.0, to.1, None);
    self.turn();
  }

  pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
    self.drag_after(0, from, to);
  }

  pub fn drag_with_the_second_press(&mut self, from: (f32, f32), to: (f32, f32)) {
    self.drag_after(1, from, to);
  }

  fn drag_after(&mut self, clicks: u32, from: (f32, f32), to: (f32, f32)) {
    self.click_at(from.0, from.1, MouseButton::Left, clicks);
    self.tree.mouse_down(from.0, from.1, MouseButton::Left);
    self.tree.mouse_move(to.0, to.1);
    self.turn();
    self.tree.mouse_up(to.0, to.1, MouseButton::Left);
    self.turn();
  }

  /// Clicks, and says whether the press alone made the window ask the system for something. lurq does not tell what that is: in
  /// the title bar it is to drag the window, at an edge to resize it.
  #[track_caller]
  pub fn click_drags(&mut self, (x, y): (f32, f32)) -> bool {
    // The first press after a key takes the ring from the focus, and what is drawn anew for that forgets who has asked for it.
    self.click_at(-1.0, -1.0, MouseButton::Middle, 1);
    self.click_at(x, y, MouseButton::Left, 0);
    // What comes from another thread wakes the window in the same way.
    self.settle();
    let asks = Arc::new(AtomicBool::new(false));
    self.tree.set_canvas_waker({
      let asks = asks.clone();
      move || asks.store(true, Ordering::Relaxed)
    });
    // What is pressed is active, and so is all that it stands in.
    let window = self.tree.find_element(|_| true);
    self.tree.mouse_down(x, y, MouseButton::Left);
    let drags = asks.load(Ordering::Relaxed);
    assert!(
      drags || window.is_some_and(|window| window.active()),
      "nothing takes a press at {x}, {y}, for example because it is dimmed"
    );
    self.tree.mouse_up(x, y, MouseButton::Left);
    self.turn();
    drags
  }

  #[track_caller]
  fn point(&mut self, id: &str) -> (f32, f32) {
    self.turn();
    let Some(mut element) = self.tree.get_element_by_id_mut(id) else {
      self.lacks(id)
    };
    element.scroll_into_view();
    self.turn();
    let bounds = self.bounds(id);
    let (x, y) = bounds.center();
    let (width, height) = (self.size.0 as f32, self.size.1 as f32);
    assert!(
      bounds.width > 0.0 && bounds.height > 0.0 && (0.0..width).contains(&x) && (0.0..height).contains(&y),
      "nobody can press `{id}`, which is at {x}, {y} and {} x {} large",
      bounds.width,
      bounds.height
    );
    (x, y)
  }

  #[track_caller]
  pub fn scroll(&mut self, id: &str, down: f32) {
    let bounds = self.bounds(id);
    let (x, y) = bounds.center();
    self.tree.mouse_move(x, y);
    self.tree.scroll(x, y, 0.0, -down, ScrollPhase::Scroll);
    self.turn();
  }

  /// A notch of a mouse. What it scrolls comes to rest only after some frames.
  #[track_caller]
  pub fn turn_wheel(&mut self, id: &str, down: f32) {
    let (x, y) = self.bounds(id).center();
    self.tree.mouse_move(x, y);
    self.tree.wheel(x, y, 0.0, -down, ScrollPhase::Scroll);
    self.turn();
  }

  #[track_caller]
  pub fn press_wheel(&mut self, id: &str) {
    let (x, y) = self.bounds(id).center();
    self.press_wheel_at(x, y);
  }

  pub fn press_wheel_at(&mut self, x: f32, y: f32) {
    self.click_at(x, y, MouseButton::Middle, 0);
    self.tree.mouse_down(x, y, MouseButton::Middle);
    self.wheel = Wheel {
      pressed_at: (x, y),
      is_at: (x, y),
    };
    self.turn();
  }

  /// Counted from where the wheel was pressed, not from where the pointer is.
  pub fn pull(&mut self, right: f32, down: f32) {
    let (x, y) = self.wheel.pressed_at;
    self.wheel.is_at = (x + right, y + down);
    self.tree.mouse_move(x + right, y + down);
    self.turn();
  }

  pub fn release_wheel(&mut self) {
    let (x, y) = self.wheel.is_at;
    self.tree.mouse_up(x, y, MouseButton::Middle);
    self.turn();
  }

  #[track_caller]
  pub fn drag_wheel(&mut self, id: &str, (right, down): (f32, f32)) {
    self.press_wheel(id);
    self.pull(right, down);
    for _ in 0..10 {
      self.turn();
    }
    self.release_wheel();
  }

  pub fn is_pulled(&self) -> bool {
    self.tree.is_autoscrolling()
  }

  pub fn write(&mut self, text: &str) {
    self.tree.keyboard_insert(text);
    self.turn();
  }

  pub fn compose(&mut self, event: ImeEvent) {
    self.tree.ime(event);
    self.turn();
  }

  pub fn key(&mut self, key: &str) {
    self.stroke(key.into());
  }

  pub fn stroke(&mut self, stroke: Stroke) {
    self.goes_down(stroke.clone());
    self.comes_up(stroke);
    self.turn();
  }

  pub fn hold(&mut self, key: &str, times: usize) {
    for _ in 0..times {
      self.hold_key(key);
    }
    self.let_go_of(key);
  }

  pub fn hold_key(&mut self, key: &str) {
    self.goes_down(key.into());
    self.turn();
  }

  pub fn let_go_of(&mut self, key: &str) {
    self.comes_up(key.into());
    self.turn();
  }

  fn goes_down(&mut self, stroke: Stroke) {
    let Stroke {
      key,
      code,
      ctrl,
      cmd,
      shift,
      alt,
    } = stroke;
    match self.down.insert(code.clone()) {
      true => self.tree.key_down_with_meta(key, code, shift, ctrl, alt, cmd),
      false => self.tree.key_repeat(key, code, shift, ctrl, alt, cmd),
    }
  }

  fn comes_up(&mut self, stroke: Stroke) {
    let Stroke {
      key,
      code,
      ctrl,
      cmd,
      shift,
      alt,
    } = stroke;
    self.down.remove(&code);
    self.tree.key_up_with_meta(key, code, shift, ctrl, alt, cmd);
  }

  pub fn copied(&self) -> Option<String> {
    self.clipboard.read_text()
  }

  pub fn paste(&mut self, content: ClipboardContent) {
    *lock(&self.clipboard.0) = Some(content);
    self.key("Ctrl+V");
  }

  #[track_caller]
  pub fn drop_files(&mut self, id: &str, files: impl IntoIterator<Item = PathBuf>) -> bool {
    let at = self.point(id);
    self.drop_files_at(at, files)
  }

  pub fn drop_files_at(&mut self, (x, y): (f32, f32), files: impl IntoIterator<Item = PathBuf>) -> bool {
    let taken = self.tree.file_drop(DraggedPaths::from_paths(files), x, y);
    self.turn();
    taken
  }

  pub fn drag_files_to(&mut self, (x, y): (f32, f32), files: impl IntoIterator<Item = PathBuf>) {
    self.tree.file_drag_enter(DraggedPaths::from_paths(files), x, y);
    self.turn();
  }

  pub fn drag_files_away(&mut self) {
    self.tree.file_drag_leave();
    self.turn();
  }

  /// What a phone keeps for itself at the edges, and its keyboard.
  pub fn keeps_clear(&mut self, edges: SafeAreaInsets) {
    self.tree.window().set_safe_area(edges);
    self.turn();
  }

  pub fn resize(&mut self, width: u32, height: u32) {
    self.size = (width, height);
    self.tree.resize(width, height);
    self.turn();
  }

  /// The window keeps its pixels, and what is in it gets less room.
  pub fn scale(&mut self, factor: f32) {
    self.tree.set_scale_factor(factor);
    self.turn();
  }

  pub fn move_to(&mut self, x: i32, y: i32) {
    self.tree.set_window_position(x, y);
    self.turn();
  }

  #[track_caller]
  pub fn renders(&mut self, does: impl FnOnce(&mut Self)) -> BTreeMap<&'static str, usize> {
    renders(&mut &mut *self, |screen| does(screen))
  }

  #[track_caller]
  pub fn picture(&mut self, name: &str) {
    assert!(
      self.pen.is_none(),
      "a picture lets time pass, so another screen has to be taken for it"
    );
    let Some(folder) = folder_of_pictures(std::env::var_os("SIMPLEHARNESS_PICTURES")) else {
      return;
    };
    self.take(&folder.join(format!("{name}.png")));
    let (before, other) = match self.is_light() {
      true => (Theme::Light, Theme::Dark),
      false => (Theme::Dark, Theme::Light),
    };
    theme::show(self.app.theme(), other);
    self.take(&folder.join(format!("{name}-light.png")));
    theme::show(self.app.theme(), before);
    self.turn();
  }

  /// `drawn` tells nothing new from then on.
  #[track_caller]
  pub fn picture_of_a_moment(&mut self, name: &str) {
    self.pen();
    if let Some(folder) = folder_of_pictures(std::env::var_os("SIMPLEHARNESS_PICTURES")) {
      self.photograph(&folder.join(format!("{name}.png")));
    }
  }

  fn take(&mut self, file: &Path) {
    // The first pass asks for what a later one shows, and what moves is at its end by then.
    for _ in 0..3 {
      self.moving += Duration::from_secs(1);
      self.tree.set_animation_clock(Some(self.moving));
      self.draws();
      self.settle();
    }
    self.photograph(file);
  }

  fn photograph(&mut self, file: &Path) {
    let size = self.size;
    let camera = self.camera.get_or_insert_with(|| Camera::before(&mut self.tree, size));
    camera.take(&mut self.tree, &mut self.app, self.aside.as_ref(), file);
  }
}

/// For whatever has a screen and more beside it, as those of the tests do: `holds` is given the whole.
#[track_caller]
pub fn until_within<S: DerefMut<Target = Screen>>(
  own: &mut S,
  patience: Duration,
  what: &str,
  mut holds: impl FnMut(&mut S) -> bool,
) {
  let began = Instant::now();
  loop {
    own.turn();
    if holds(own) {
      own.backstage.catches_up();
      own.turn();
      return;
    }
    if began.elapsed() > patience {
      panic!(
        "still not after {patience:?}: {what}\n\nOn the screen:\n{}{}",
        own.outline(),
        own.backstage.says()
      );
    }
    thread::sleep(Duration::from_millis(1));
  }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cost {
  /// Of what one key or one press renders at once, components of the same name that do it for the same reason count as one.
  pub renders: BTreeMap<&'static str, usize>,
  pub passes: usize,
  pub nodes_laid_out: u32,
  pub nodes_in_tree: usize,
}

#[track_caller]
pub fn renders<S: DerefMut<Target = Screen>>(own: &mut S, does: impl FnOnce(&mut S)) -> BTreeMap<&'static str, usize> {
  cost(own, does).renders
}

#[track_caller]
pub fn cost<S: DerefMut<Target = Screen>>(own: &mut S, does: impl FnOnce(&mut S)) -> Cost {
  own.settle();
  // The caret asks for a frame of its own each half second. Right after one, the next is far enough away not to be counted.
  for _ in 0..6 {
    own.tree.request_redraw();
    own.turn();
    if own.tree.needs_redraw() {
      break;
    }
  }
  own.settle();
  let profiler = own.tree.profiling_handle();
  let recording = profiler
    .start_recording(RecordingOptions {
      detailed: true,
      ..RecordingOptions::default()
    })
    .expect("nobody else records this window");
  does(own);
  own.settle();
  let report = profiler.end(recording.id).expect("it has just begun");
  let (mut renders, mut passes, mut nodes_laid_out, mut nodes_in_tree) = (BTreeMap::new(), 0, 0, 0);
  for sample in &report.samples {
    match &sample.data {
      SampleData::Pass(pass) => {
        assert_eq!(pass.dropped_spans, 0, "more was rendered than can be counted");
        passes += 1;
        nodes_laid_out += pass.component_layouts.iter().map(|own| own.nodes).sum::<u32>();
        let counters = pass.counters.expect("a recording has them of each pass");
        nodes_in_tree = nodes_in_tree.max(counters.nodes);
        let rendered = pass.spans.iter().filter(|span| span.phase == Phase::Rebuild);
        for component in rendered.filter_map(|span| span.component) {
          *renders.entry(component).or_default() += 1;
        }
      }
      // Those in a pass are counted there.
      SampleData::UiUpdate(update) if update.frame_id.is_none() => {
        let mut reasons: Vec<_> = update.causes.iter().map(|cause| cause.component).collect();
        reasons.sort_unstable();
        reasons.dedup();
        for component in reasons {
          *renders.entry(component).or_default() += 1;
        }
      }
      _ => {}
    }
  }
  Cost {
    renders,
    passes,
    nodes_laid_out,
    nodes_in_tree,
  }
}

type Provides = Arc<dyn Fn(&mut Ctx) + Send + Sync>;
type Draws = Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>;

struct PartProps<D: Dialog> {
  around: Around<D>,
  provides: Provides,
  draws: Draws,
}

impl<D: Dialog> PartialEq for PartProps<D> {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.draws, &other.draws)
  }
}

struct Part<D: Dialog> {
  around: Around<D>,
  draws: Draws,
}

impl<D: Dialog> Component for Part<D> {
  type Props = PartProps<D>;

  fn create(ctx: &mut Ctx) -> Self {
    let PartProps {
      around,
      provides,
      draws,
    } = ctx.props::<PartProps<D>>();
    let (around, provides, draws) = (around.clone(), provides.clone(), draws.clone());
    around.provide(ctx);
    provides(ctx);
    Self { around, draws }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    // The layers are those of a window, for a key goes from one to the next. Only the title bar has no height.
    let chrome = WindowChrome::new()
      .title_bar(ChromeTitleBar::new().height(0.0).draw(|_, _| Element::new()))
      .border(ChromeBorderPolicy::Hidden)
      .resize_handles(ResizeHandlePolicy::Disabled);
    self.around.window(ctx, chrome, |ctx| {
      Column::new()
        .size(ALL, ALL)
        .background(Shade::Panel)
        .child((self.draws)(ctx))
        .into()
    })
  }
}

fn each<'a>(element: ElementRef<'a>, deep: usize, does: &mut impl FnMut(&ElementRef<'a>, usize)) {
  does(&element, deep);
  for child in element.children() {
    each(child, deep + 1, does);
  }
}

struct Inside {
  element: NodeId,
  room: NodeId,
  what: String,
}

fn in_sight(element: ElementRef<'_>, found: &mut Vec<Inside>) {
  for child in element.children() {
    let mut texts = Vec::new();
    gather(child, &mut texts);
    let id = child.id().unwrap_or_default();
    found.push(Inside {
      element: child.node_id(),
      room: element.node_id(),
      what: format!("{} #{id} {:?}", child.tag_name(), texts.join(" ")),
    });
    if !child.tag_name().starts_with("Scroll") {
      in_sight(child, found);
    }
  }
}

fn way_to<'a>(element: ElementRef<'a>, id: &str, around: &mut Vec<NodeId>) -> Option<ElementRef<'a>> {
  if element.id() == Some(id) {
    return Some(element);
  }
  let scrolls = element.tag_name().starts_with("Scroll");
  if scrolls {
    around.push(element.node_id());
  }
  let found = element.children().iter().find_map(|child| way_to(child, id, around));
  if scrolls && found.is_none() {
    around.pop();
  }
  found
}

fn gather(element: ElementRef<'_>, texts: &mut Vec<String>) {
  let own = element.text_content().filter(|text| !text.is_empty());
  let Some(own) = own else {
    return element.children().into_iter().for_each(|child| gather(child, texts));
  };
  let mut line = String::new();
  let mut objects = element.children().into_iter();
  let mut apart = Vec::new();
  for letter in own.chars() {
    let object = (letter == OBJECT_CHARACTER).then(|| objects.next()).flatten();
    // One that is only a text is read as a piece of the line.
    match object.as_ref().and_then(ElementRef::text_content) {
      Some(text) => line.push_str(text),
      None => line.push(letter),
    }
    apart.extend(object.filter(|object| object.text_content().is_none()));
  }
  texts.push(line);
  apart.into_iter().chain(objects).for_each(|child| gather(child, texts));
}

fn folder_of_pictures(named: Option<OsString>) -> Option<PathBuf> {
  named.filter(|folder| !folder.is_empty()).map(PathBuf::from)
}

#[derive(Default)]
struct Clipboard(Mutex<Option<ClipboardContent>>);

impl ClipboardWriter for Clipboard {
  fn write_text(&self, text: &str) -> bool {
    *lock(&self.0) = Some(ClipboardContent::text(text));
    true
  }
}

impl ClipboardReader for Clipboard {
  fn read_text(&self) -> Option<String> {
    let content = lock(&self.0);
    content.as_ref()?.text_content().map(str::to_owned)
  }

  fn read(&self) -> Option<ClipboardContent> {
    lock(&self.0).clone()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn screen_writes_no_picture_into_a_folder_without_a_name() {
    assert_eq!(folder_of_pictures(Some(OsString::new())), None);
    assert_eq!(folder_of_pictures(None), None);
    let pictures = Path::new("target/pictures");
    assert_eq!(folder_of_pictures(Some(pictures.into())).as_deref(), Some(pictures));
  }
}
