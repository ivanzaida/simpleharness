mod picker;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{CollisionStrategy, Ctx, OutsidePress, Placement};
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::components::{Column, Popup, Row, SelectOption};
use lurq::core::{Effect, ElementRef, Signal};
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use lurq::ui::{Listbox, ListboxPart};

use self::picker::Chooses;
use super::ALL;
use crate::keys::{Covering, Keys};
use crate::menu::{Handle, item, menu};
use crate::signals::set;

const OF_COMMANDS: f32 = 240.0;
const HIGHEST: f32 = 320.0;
/// lurq builds all of a short list, and of a long one what is seen.
const SHORT: usize = 100;
const LEAST: f32 = 160.0;

/// In the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Opens {
  Menu(Arc<[Command]>),
  List {
    choices: Arc<[Choice]>,
    chosen: Option<usize>,
  },
  Picker(Picker),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
  Line,
  Does {
    number: i32,
    label: Arc<str>,
    shortcut: Arc<str>,
    can_be: bool,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
  pub number: usize,
  pub label: Arc<str>,
  pub group: Option<Arc<str>>,
  pub can_be: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picks {
  Date,
  Month,
  Week,
  Time,
  DateTime,
  Color,
}

/// All as HTML writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker {
  pub picks: Picks,
  pub value: String,
  pub min: Option<String>,
  pub max: Option<String>,
  /// In days, months, weeks or seconds.
  pub step: Option<f64>,
  pub suggested: Arc<[String]>,
  pub can_be_empty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
  Command(i32),
  Choice(usize),
  Value(String),
}

/// It takes the focus as it comes, and lets go of it for the first press beside it.
#[derive(Clone)]
pub struct Opened {
  pub number: u64,
  pub at: Place,
  pub opens: Opens,
  /// With `None` it was closed. It can be told more than once, and the first time counts. Made once, in `create`.
  pub on_choose: Arc<dyn Fn(u64, Option<Chosen>) + Send + Sync>,
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    (self.number, self.at, &self.opens) == (other.number, other.at, &other.opens)
      && Arc::ptr_eq(&self.on_choose, &other.on_choose)
  }
}

impl From<Opened> for Element {
  fn from(opened: Opened) -> Self {
    let key = format!("browser-opened-{}", opened.number);
    match opened.opens {
      Opens::Menu(_) => Element::component_keyed::<OfCommands>(key, opened),
      Opens::List { .. } | Opens::Picker(_) => Element::component_keyed::<OfAField>(key, opened),
    }
  }
}

impl Opened {
  fn chooses(&self) -> impl Fn(Option<Chosen>) + Clone + Send + Sync + 'static {
    let (number, on_choose) = (self.number, self.on_choose.clone());
    move |chosen| on_choose(number, chosen)
  }
}

struct OfCommands {
  handle: Handle,
  closed: Closed,
}

impl Component for OfCommands {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    handle.open();
    let closed = Closed(Arc::new(ctx.props::<Opened>().chooses()));
    Self { handle, closed }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let Opens::Menu(commands) = &opened.opens else {
      return Column::new();
    };
    let commands = commands.iter().fold(
      menu(&self.handle)
        .id("browser-page-menu")
        .width(OF_COMMANDS)
        .offset(0.0, 0.0)
        .lets_presses_by(),
      |menu, command| match command {
        Command::Line => menu.separator(),
        Command::Does {
          number,
          label,
          shortcut,
          can_be,
        } => {
          let (number, chooses) = (*number, opened.chooses());
          let line = item(label).id(format!("browser-command-{number}")).disabled(!can_be);
          let line = match shortcut.is_empty() {
            true => line,
            false => line.shortcut(shortcut),
          };
          menu.item(line.on_select(move || chooses(Some(Chosen::Command(number)))))
        }
      },
    );
    // Beside something that has no size lurq shows nothing.
    let point = Row::new()
      .absolute_position(opened.at.x, opened.at.y)
      .size(1.0, 1.0)
      .hit_test(HitTestBehavior::None)
      .ref_element(self.handle.button().clone());
    let is_there = self
      .handle
      .is_open()
      .then(|| ctx.mount_keyed::<TellsOnceClosed>("closed", self.closed.clone()));
    over_the_page().child(point).child(commands).with_children(is_there)
  }
}

#[derive(Clone)]
struct Closed(Arc<dyn Fn(Option<Chosen>) + Send + Sync>);

impl PartialEq for Closed {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

/// lurq closes a menu first, and says after that what was chosen.
struct TellsOnceClosed(Closed);

impl Component for TellsOnceClosed {
  type Props = Closed;

  fn create(ctx: &mut Ctx) -> Self {
    Self(ctx.props::<Closed>().clone())
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new().absolute_position(0.0, 0.0)
  }

  fn on_unmounted(&self) {
    (self.0.0)(None);
  }
}

struct OfAField {
  open: Signal<bool>,
  field: ElementRef,
  chooses: Arc<Chooses>,
  keys: Keys,
  _covers: Covering,
  _closes: Effect,
}

impl Component for OfAField {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let opened = ctx.props::<Opened>().clone();
    let (open, keys) = (Signal::new(true), Keys::of(ctx));
    keys.close_menus(&[open.id()]);
    let picker = match &opened.opens {
      Opens::Picker(picker) => Some(picker),
      _ => None,
    };
    let chooses = Arc::new(Chooses::new(picker, opened.chooses()));
    let closes = {
      let (open, chooses) = (open.clone(), chooses.clone());
      Effect::new(move || {
        if !open.get() {
          chooses.closes();
        }
      })
    };
    Self {
      field: ElementRef::new(),
      chooses,
      _covers: keys.covers(open.clone()),
      _closes: closes,
      keys,
      open,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { at, opens, .. } = ctx.props::<Opened>().clone();
    let holds = match &opens {
      Opens::Menu(_) => Element::default(),
      Opens::List { choices, chosen } => self.list(ctx, choices, *chosen, at.width),
      Opens::Picker(picker) => self.chooses.drawn(ctx, picker),
    };
    let (keys, own) = (self.keys.clone(), self.open.id());
    // A field in it would take the first Esc for itself.
    let on_key = {
      let (keys, open) = (self.keys.clone(), self.open.clone());
      move |event: KeyboardEvent| {
        if event.key == "Escape" && event.focus_within && !event.composing {
          event.stop_propagation();
          event.prevent_default();
          if !keys.is_held() {
            set(&open, false);
          }
        }
      }
    };
    let holds = Column::new()
      .on_mouse_down(move |event: MouseEvent| keys.pressed(&event, &[own]))
      .on_key_down(on_key)
      .child(holds);
    let popup = Popup::new(self.field.clone(), holds)
      .open(self.open.clone())
      .placement(Placement::BottomStart)
      .collision(CollisionStrategy::FlipThenClamp)
      .takes_focus(true)
      .outside_press(OutsidePress::PassThrough)
      .switch_on_anchor_press(false);
    // The page would open it again for the press that closes it.
    let field = {
      let open = self.open.clone();
      Row::new()
        .absolute(at.x, at.y, Dimension::Px(at.width), Dimension::Px(at.height))
        .hit_test(HitTestBehavior::Auto)
        .ref_element(self.field.clone())
        .on_mouse_down(move |event: MouseEvent| {
          event.prevent_default();
          set(&open, false);
        })
    };
    over_the_page().child(field).child(popup)
  }

  fn on_unmounted(&self) {
    set(&self.open, false);
  }
}

impl OfAField {
  fn list(&self, ctx: &mut Ctx, choices: &[Choice], chosen: Option<usize>, width: f32) -> Element {
    let chooses = self.chooses.clone();
    let list = Listbox::controlled_optional(chosen, options(choices), |_: &Option<usize>| {})
      .follow_focus(false)
      .on_choose(move |number: &usize| chooses.gives(Chosen::Choice(*number)))
      .style(ListboxPart::Root, |root| root.min_width(width).max_height(HIGHEST));
    match choices.len() > SHORT {
      true => list
        .style(ListboxPart::Root, |root| root.width(width.max(LEAST)).height(HIGHEST))
        .mount(ctx),
      false => list.into(),
    }
  }
}

/// A press goes by where nothing stands in it.
fn over_the_page() -> Column {
  Column::new()
    .absolute(0.0, 0.0, ALL, ALL)
    .hit_test(HitTestBehavior::ContentOnly)
}

fn options(choices: &[Choice]) -> Vec<SelectOption<usize>> {
  let mut group = None;
  let option = |choice: &Choice| {
    let mut option = SelectOption::new(choice.number, &*choice.label).disabled(!choice.can_be);
    if choice.group != group {
      group.clone_from(&choice.group);
      // A group without a name ends the one before.
      option = option.group(choice.group.as_deref().unwrap_or_default());
    }
    option
  };
  choices.iter().map(option).collect()
}
