//! The window without a window: lurq lays it out and hears the mouse and the keys, and nothing is on the screen of the
//! computer. What a test does here goes the way that a person's hand takes, and what it reads is what they would see.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{ClipboardContent, DraggedPaths, MouseButton, ScrollPhase};
use lurq::app::open_url::{self, StandIn};
use lurq::app::profiler::{Phase, RecordingOptions, SampleData};
use lurq::app::runtime::{ClipboardReader, ClipboardWriter};
use lurq::app::window::Appearance;
use lurq::app::{App, Tree};
use lurq::components::{ChromeBorderPolicy, ChromeTitleBar, Column, ResizeHandlePolicy, WindowChrome};
use lurq::core::ElementRect;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, ElementRef};
use simpleharness::desk::Desk;
use simpleharness::dialogs::Host;
use simpleharness::frame::{Frame, Look};
use simpleharness::keys::Stroke;
use simpleharness::known::Opening;
use simpleharness::place::Place;
use simpleharness::theme::{self, Shade};
use simpleharness_link::chat::ChatId;
use simpleharness_link::settings::Theme;

use super::pictures::Camera;
use super::stage::{PATIENCE, Stage};

/// As large as the drawings are.
pub const SIZE: (u32, u32) = (1536, 900);

const ALL: Dimension = Dimension::Pct(100.0);

pub struct Screen<'s> {
  pub stage: &'s Stage,
  /// What the window has at hand, to look into or to go somewhere: `screen.desk.places.go(..)`.
  pub desk: Desk,
  app: App,
  tree: Tree,
  size: (u32, u32),
  /// When the last press was. A test is so fast that two would be one double press otherwise.
  pressed: Instant,
  /// What moves by itself is at its end soon: each look is some later than the last.
  moving: Instant,
  clipboard: Arc<Clipboard>,
  camera: Option<Camera>,
  _browser: StandIn,
}

impl<'s> Screen<'s> {
  /// The whole window, as large as in the drawings. It has what the runner tells of itself, unless the stage lets nobody
  /// reach it.
  pub fn on(stage: &'s Stage) -> Self {
    let mut screen = Self::new(stage, SIZE);
    screen.tree.mount_root::<Frame>(&mut screen.app, screen.desk.clone());
    screen.begin();
    screen
  }

  /// One part alone on a panel of this size, for example
  /// `Screen::of(&stage, (400, 300), |ctx| ctx.mount::<ModeMenu>(ModeMenuProps { chat: .. }))`. Dialogs and menus work as
  /// in the window. The desk is there already: `Desk::of(ctx)`.
  pub fn of(stage: &'s Stage, size: (u32, u32), draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let mut screen = Self::new(stage, size);
    let part = PartProps {
      desk: screen.desk.clone(),
      draws: Arc::new(draws),
    };
    screen.tree.mount_root::<Part>(&mut screen.app, part);
    screen.begin();
    screen
  }

  fn new(stage: &'s Stage, size: (u32, u32)) -> Self {
    let mut app = App::new();
    app.set_tokio_handle(stage.runtime());
    theme::install(&mut app);
    let mut tree = Tree::new();
    tree.resize(size.0, size.1);
    let clipboard = Arc::new(Clipboard::default());
    tree.set_clipboard_reader(Some(clipboard.clone()));
    tree.set_clipboard_writer(Some(clipboard.clone()));
    tree.set_timer_clock(Some(stage.moment()));
    let desk = stage.desk_of(tree.window().handle());
    let now = Instant::now();
    Self {
      stage,
      desk,
      app,
      tree,
      size,
      pressed: now,
      moving: now,
      clipboard,
      camera: None,
      _browser: open_url::stand_in(stage.browser()),
    }
  }

  fn begin(&mut self) {
    if !self.stage.is_reached() {
      self.turn();
      return;
    }
    let known = self.desk.known.clone();
    self.until("the runner has told what there is", |_| {
      known.has_begun().get_untracked() && known.remembered().is_read.get_untracked()
    });
    if let Some(seen) = self.stage.world(|world| world.seen.clone()) {
      known.remembered().seen.set(Arc::new(seen));
      self.turn();
    }
  }

  /// Opens a chat, and waits until all of it is there.
  pub fn open(&mut self, chat: ChatId) {
    self.desk.places.go(Place::Chat(chat));
    let known = self.desk.known.clone();
    self.until("the chat is there", |_| {
      let shown = known.shown().get_untracked();
      shown.number.get_untracked() == Some(chat) && shown.opening.get_untracked() == Opening::There
    });
  }

  // Waiting.

  /// Does what a window does all the time: its timers, its futures, and a look if something is different.
  pub fn turn(&mut self) {
    let moment = self.stage.moment();
    self.tree.set_timer_clock(Some(moment));
    self.tree.tick_timers_at(moment);
    self.tree.tick_futures();
    if self.tree.needs_redraw() {
      self.moving += Duration::from_millis(100);
      self.tree.set_animation_clock(Some(self.moving));
      self.tree.pass_headless(&mut self.app);
    }
  }

  /// Waits until something holds that comes by itself, and says what was on the screen if it does not come.
  #[track_caller]
  pub fn until(&mut self, what: &str, holds: impl FnMut(&mut Self) -> bool) {
    self.until_within(PATIENCE, what, holds);
  }

  #[track_caller]
  pub fn until_within(&mut self, patience: Duration, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
    let began = Instant::now();
    loop {
      self.turn();
      if holds(self) {
        return;
      }
      if began.elapsed() > patience {
        panic!(
          "still not after {patience:?}: {what}\n\nOn the screen:\n{}\nThe runner was asked:{}",
          self.outline(),
          self.stage.last_asked()
        );
      }
      thread::sleep(Duration::from_millis(1));
    }
  }

  /// Waits until this text is on the screen.
  #[track_caller]
  pub fn awaits(&mut self, text: &str) {
    self.until(&format!("“{text}” is on the screen"), |screen| screen.shows(text));
  }

  /// Waits until an element with this id is there.
  #[track_caller]
  pub fn awaits_id(&mut self, id: &str) {
    self.until(&format!("`{id}` is there"), |screen| screen.is_there(id));
  }

  /// Waits until nothing goes on any more: for a test that something does not happen.
  pub fn settle(&mut self) {
    let stage = self.stage;
    self.until("nothing happens any more", |_| stage.is_quiet());
    for _ in 0..3 {
      self.turn();
    }
  }

  /// Moves the clock on, and with it what waits for it.
  pub fn wait(&mut self, time: Duration) {
    self.stage.wait(time);
    self.settle();
  }

  // Seeing.

  /// Whether this text is somewhere on the screen, alone or in a longer one. Texts that stand beside each other count as one
  /// with a space between them: `screen.shows("Edited csv.rs +1 −1")`.
  pub fn shows(&mut self, text: &str) -> bool {
    self.texts().contains(text)
  }

  /// Every text on the screen, in the order of the elements.
  pub fn texts(&mut self) -> String {
    let mut texts = Vec::new();
    if let Some(root) = self.tree.root() {
      gather(root, &mut texts);
    }
    texts.join(" ")
  }

  pub fn is_there(&mut self, id: &str) -> bool {
    self.tree.get_element_by_id(id).is_some()
  }

  /// All that is written in an element.
  #[track_caller]
  pub fn text(&mut self, id: &str) -> String {
    let Some(element) = self.tree.get_element_by_id(id) else {
      self.lacks(id)
    };
    let mut texts = Vec::new();
    gather(element, &mut texts);
    texts.join(" ")
  }

  /// What is typed in a field.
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

  /// What a control is called for somebody who does not see it.
  #[track_caller]
  pub fn label(&mut self, id: &str) -> String {
    self.said(id, "a11y_name").unwrap_or_else(|| self.text(id))
  }

  /// What an element says of itself to tools: `a11y_role`, `a11y_checked`, `a11y_disabled`, `a11y_selected`.
  #[track_caller]
  pub fn said(&mut self, id: &str, name: &str) -> Option<String> {
    let Some(element) = self.tree.get_element_by_id_mut(id) else {
      self.lacks(id)
    };
    element.description(name)
  }

  /// Where an element is, in the pixels of the drawings.
  #[track_caller]
  pub fn bounds(&mut self, id: &str) -> ElementRect {
    let Some(bounds) = self.tree.get_element_by_id_mut(id).and_then(|element| element.bounds()) else {
      self.lacks(id)
    };
    bounds
  }

  /// The id of the element that has the focus.
  pub fn focus(&self) -> Option<String> {
    self.tree.focused_element()?.id().map(str::to_owned)
  }

  /// The ids that begin like this, in the order of the elements.
  pub fn ids(&self, begin: &str) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(root) = self.tree.root() {
      each(root, 0, &mut |element, _| {
        ids.extend(element.id().filter(|id| id.starts_with(begin)).map(str::to_owned));
      });
    }
    ids
  }

  /// What is on the screen, a line for each element that has an id or a text.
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

  /// Whether the light theme is shown.
  pub fn is_light(&self) -> bool {
    self.app.theme().appearance() == Appearance::Light
  }

  // The hand of a person.

  /// Moves the pointer onto an element.
  #[track_caller]
  pub fn hover(&mut self, id: &str) {
    let (x, y) = self.point(id);
    self.tree.mouse_move(x, y);
    self.turn();
  }

  /// Takes the pointer off the window.
  pub fn leave(&mut self) {
    self.tree.mouse_leave_window();
    self.turn();
  }

  #[track_caller]
  pub fn click(&mut self, id: &str) {
    self.press(id, MouseButton::Left, 1);
  }

  #[track_caller]
  pub fn double_click(&mut self, id: &str) {
    self.press(id, MouseButton::Left, 2);
  }

  #[track_caller]
  pub fn right_click(&mut self, id: &str) {
    self.press(id, MouseButton::Right, 1);
  }

  /// Presses in the middle of an element. What lies over it gets the press, as from a person.
  #[track_caller]
  fn press(&mut self, id: &str, button: MouseButton, times: u32) {
    self.hover(id);
    // Something can have come up under the pointer and moved it.
    let (x, y) = self.point(id);
    self.click_at(x, y, button, times);
  }

  pub fn click_at(&mut self, x: f32, y: f32, button: MouseButton, times: u32) {
    self.pressed += Duration::from_secs(2);
    self.tree.set_press_clock(Some(self.pressed));
    self.tree.mouse_move(x, y);
    for _ in 0..times {
      self.tree.mouse_down(x, y, button);
      self.tree.mouse_up(x, y, button);
    }
    self.turn();
  }

  /// The middle of an element, which is brought into view before.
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

  /// Turns the wheel over an element, down by so many pixels, or up if it is less than nothing.
  #[track_caller]
  pub fn scroll(&mut self, id: &str, down: f32) {
    let bounds = self.bounds(id);
    let (x, y) = bounds.center();
    self.tree.mouse_move(x, y);
    self.tree.scroll(x, y, 0.0, -down, ScrollPhase::Scroll);
    self.turn();
  }

  /// Types into what has the focus.
  pub fn write(&mut self, text: &str) {
    self.tree.keyboard_insert(text);
    self.turn();
  }

  /// Presses a key, with what is held down: `screen.key("Ctrl+Enter")`, `"Tab"`, `"Shift+Tab"`, `"Esc"`, `"Down"`.
  pub fn key(&mut self, key: &str) {
    let Stroke {
      key,
      code,
      ctrl,
      shift,
      alt,
    } = Stroke::from(key);
    self.tree.key_down(key.clone(), code.clone(), shift, ctrl, alt);
    self.tree.key_up(key, code, shift, ctrl, alt);
    self.turn();
  }

  /// Holds a key down for so long that Windows tells of it so many times, and lets it go.
  pub fn hold(&mut self, key: &str, times: usize) {
    let Stroke {
      key,
      code,
      ctrl,
      shift,
      alt,
    } = Stroke::from(key);
    for _ in 0..times {
      self.tree.key_down(key.clone(), code.clone(), shift, ctrl, alt);
      self.turn();
    }
    self.tree.key_up(key, code, shift, ctrl, alt);
    self.turn();
  }

  /// What was copied last.
  pub fn copied(&self) -> Option<String> {
    self.clipboard.read_text()
  }

  /// Puts something on the clipboard and presses Ctrl+V.
  pub fn paste(&mut self, content: ClipboardContent) {
    *lock(&self.clipboard.0) = Some(content);
    self.key("Ctrl+V");
  }

  /// Lets files fall on an element. Whether it has taken them.
  #[track_caller]
  pub fn drop_files(&mut self, id: &str, files: impl IntoIterator<Item = PathBuf>) -> bool {
    let (x, y) = self.point(id);
    let taken = self.tree.file_drop(DraggedPaths::from_paths(files), x, y);
    self.turn();
    taken
  }

  /// Makes the window larger or smaller.
  pub fn resize(&mut self, width: u32, height: u32) {
    self.size = (width, height);
    self.tree.resize(width, height);
    self.turn();
  }

  // Counting and pictures.

  /// How often each component is rendered while this happens, by its name:
  /// `screen.renders(|screen| screen.write("a"))`. What was not rendered is not in there.
  ///
  /// What the runner tells is counted exactly. Of what one key or one press renders at once, components of the same name
  /// that do it for the same reason count as one.
  pub fn renders(&mut self, does: impl FnOnce(&mut Self)) -> BTreeMap<&'static str, usize> {
    self.settle();
    let profiler = self.tree.profiling_handle();
    let recording = profiler
      .start_recording(RecordingOptions {
        detailed: true,
        ..RecordingOptions::default()
      })
      .expect("nobody else records this window");
    does(self);
    self.turn();
    let report = profiler.end(recording.id).expect("it has just begun");
    let mut renders = BTreeMap::new();
    for sample in &report.samples {
      match &sample.data {
        SampleData::Pass(pass) => {
          assert_eq!(pass.dropped_spans, 0, "more was rendered than can be counted");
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
    renders
  }

  /// Takes a picture of the window, dark and light, if the tests are run for that: `python scripts/dev.py picture approvals`.
  /// Else nothing happens. A drawing `Approval Needed` is best compared with `screen.picture("approval-needed")`.
  pub fn picture(&mut self, name: &str) {
    let Some(folder) = std::env::var_os("SIMPLEHARNESS_PICTURES").map(PathBuf::from) else {
      return;
    };
    self.take(&folder.join(format!("{name}.png")));
    let before = self.desk.known.settings().get_untracked().general.theme;
    let other = match before {
      Theme::Dark => Theme::Light,
      Theme::Light => Theme::Dark,
    };
    theme::show(self.app.theme(), other);
    self.take(&folder.join(format!("{name}-light.png")));
    theme::show(self.app.theme(), before);
    self.turn();
  }

  fn take(&mut self, file: &Path) {
    // What comes up or moves is at its end then.
    for _ in 0..3 {
      self.moving += Duration::from_secs(1);
      self.tree.set_animation_clock(Some(self.moving));
      self.tree.pass_headless(&mut self.app);
    }
    let size = self.size;
    let camera = self.camera.get_or_insert_with(|| Camera::before(&mut self.tree, size));
    camera.take(&mut self.tree, &mut self.app, file);
  }
}

/// The outermost component of one part alone.
struct Part {
  desk: Desk,
  draws: Draws,
}

type Draws = Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>;

struct PartProps {
  desk: Desk,
  draws: Draws,
}

impl PartialEq for PartProps {
  fn eq(&self, other: &Self) -> bool {
    self.desk == other.desk && Arc::ptr_eq(&self.draws, &other.draws)
  }
}

impl Component for Part {
  type Props = PartProps;

  fn create(ctx: &mut Ctx) -> Self {
    let PartProps { desk, draws } = ctx.props::<PartProps>();
    let (desk, draws) = (desk.clone(), draws.clone());
    ctx.provide(desk.clone());
    Self { desk, draws }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let keys = &self.desk.keys;
    let look = ctx.mount::<Look>(());
    let part = Column::new()
      .size(ALL, ALL)
      .background(Shade::Panel)
      .child((self.draws)(ctx));
    // The layers are those of the window, for a key goes from one to the next. Only the title bar has no height.
    let window = WindowChrome::new()
      .title_bar(ChromeTitleBar::new().height(0.0).draw(|_, _| Element::new()))
      .border(ChromeBorderPolicy::Hidden)
      .resize_handles(ResizeHandlePolicy::Disabled)
      .content(Column::new().size(ALL, ALL).child(part).child(ctx.mount::<Host>(())))
      .overlay(keys.last());
    keys
      .first(Column::new().size(ALL, ALL))
      .child(look)
      .child(window.mount(ctx))
  }
}

/// Goes through an element and all that is in it.
fn each<'a>(element: ElementRef<'a>, deep: usize, does: &mut impl FnMut(&ElementRef<'a>, usize)) {
  does(&element, deep);
  for child in element.children() {
    each(child, deep + 1, does);
  }
}

fn gather(element: ElementRef<'_>, texts: &mut Vec<String>) {
  each(element, 0, &mut |element, _| {
    texts.extend(
      element
        .text_content()
        .filter(|text| !text.is_empty())
        .map(str::to_owned),
    );
  });
}

/// A clipboard that the system never sees.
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

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
