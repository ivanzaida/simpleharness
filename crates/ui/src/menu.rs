mod field;
mod floats;
mod line;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::components::{Column, Row, Text};
use lurq::core::{Effect, ElementRef, Memo, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::{Button, MenuEntry, MenuItem, MenuKeys};

pub use self::field::Search;
use self::floats::Heights;
pub(crate) use self::floats::is_same;
pub(crate) use self::line::{BEGINS, CHOICE, HELPS, KEYED, NOT_DIMMED, TOLD, TYPED, draw_line, told};
pub use self::line::{CODE, Line, QUIET, TROUBLE};
use self::line::{MORE, STARTS, STILL};
use crate::controls::{icon_button, symbol, tipped};
use crate::i18n::Words;
use crate::keys::{Covering, Keys, SignalId, Stroke};
use crate::rows::{Entry, cut, meant};
use crate::sight::InPlace;
use crate::signals::set;
use crate::theme::{Shade, Space, Type, height};

pub const WIDTH: f32 = 280.0;
pub(crate) const DIVIDER: f32 = 1.0;
pub const WIDE: f32 = 320.0;

/// A menu in what lurq keeps offstage would stay open there, and keep all keys to itself although nobody sees it.
#[derive(Clone)]
pub struct OnPage(pub Memo<bool>);

#[derive(Clone)]
pub struct Handle {
  open: Signal<bool>,
  pub(crate) is_typed_in: Signal<bool>,
  pub(crate) button: ElementRef,
  back_button: ElementRef,
  at: Signal<Option<(f32, f32)>>,
  is_pressed: Arc<AtomicBool>,
  is_drawn: Arc<AtomicBool>,
  with_esc: Arc<AtomicBool>,
  has_moved_by_keys: Arc<AtomicBool>,
  keys: Keys,
  stands_in: Arc<Mutex<Vec<SignalId>>>,
  heights: Arc<OnceLock<Heights>>,
  _covers: Arc<Covering>,
  _leaves: Option<Arc<Effect>>,
}

impl PartialEq for Handle {
  fn eq(&self, other: &Self) -> bool {
    self.open.id() == other.open.id()
  }
}

impl Handle {
  pub fn new(ctx: &mut Ctx) -> Self {
    let (open, keys) = (Signal::new(false), Keys::of(ctx));
    let covers = keys.covers(open.clone());
    let leaves = ctx.use_context::<OnPage>().map(|OnPage(is_on_page)| {
      let open = open.clone();
      Arc::new(Effect::new(move || {
        if !is_on_page.get() {
          set(&open, false);
        }
      }))
    });
    Self {
      open,
      is_typed_in: Signal::new(false),
      button: ElementRef::new(),
      back_button: ElementRef::new(),
      at: Signal::new(None),
      is_pressed: Arc::default(),
      is_drawn: Arc::default(),
      with_esc: Arc::default(),
      has_moved_by_keys: Arc::default(),
      keys,
      stands_in: Arc::default(),
      heights: Arc::default(),
      _covers: Arc::new(covers),
      _leaves: leaves,
    }
  }

  pub fn is_open(&self) -> bool {
    self.open.get()
  }

  /// One that another thread closes can be drawn for some frames more, and the focus is in it until then.
  pub fn is_open_or_still_drawn(&self) -> bool {
    self.open.get_untracked() || self.is_drawn.load(Ordering::Relaxed)
  }

  pub(crate) fn is_another_open(&self) -> bool {
    !self.open.get_untracked() && self.keys.has_menu()
  }

  pub fn leads_back_to_its_button_no_more(&self) {
    self.is_pressed.store(false, Ordering::Relaxed);
  }

  pub fn was_closed_with_esc(&self) -> bool {
    self.with_esc.load(Ordering::Relaxed)
  }

  pub fn button(&self) -> &ElementRef {
    &self.button
  }

  pub fn back_button(&self) -> &ElementRef {
    &self.back_button
  }

  pub fn on(&self, button: Button) -> Button {
    let turns = self.turns(&format!("menu-{}", self.open.id()));
    button.ref_element(self.button.clone()).on_click(turns)
  }

  pub(crate) fn on_row(&self, name: &str, row: Entry, place: &InPlace) -> Entry {
    let (open, own, turns) = (self.open.clone(), place.clone(), self.turns(name));
    let presses = self.keys.presses().clone();
    row
      .ref_element(self.button.clone())
      .in_place(place)
      .on_click(move |event: MouseEvent| {
        // One that is open closes with any press beside it, so also with this one.
        match own.hears(&event) || open.get_untracked() {
          true => turns(event),
          false => {
            event.prevent_default();
            presses.was_not_meant();
          }
        }
      })
  }

  fn turns(&self, control: &str) -> impl Fn(MouseEvent) + Send + Sync + use<> {
    let handle = self.clone();
    let turns = move || match handle.open.get_untracked() {
      true => handle.close(),
      false => {
        handle.open();
        handle.is_pressed.store(true, Ordering::Relaxed);
      }
    };
    let turns = self.keys.presses().once(control, turns);
    move |event: MouseEvent| {
      // Without this the button would take the focus, and the menu could not give it back to where it was.
      event.prevent_default();
      turns(event);
    }
  }

  pub fn open(&self) {
    self.opens(None);
  }

  /// It hangs from the button all the same: without one that is [`Self::on`], lurq shows nothing.
  pub fn open_at(&self, point: (f32, f32)) {
    self.opens(Some(point));
  }

  fn opens(&self, at: Option<(f32, f32)>) {
    self.keys.close_menus(&self.and_around());
    set(&self.at, at);
    self.is_pressed.store(false, Ordering::Relaxed);
    self.with_esc.store(false, Ordering::Relaxed);
    self.open.set(true);
  }

  fn and_around(&self) -> Vec<SignalId> {
    let mut all = self.stands_in.lock().unwrap_or_else(PoisonError::into_inner).clone();
    all.push(self.open.id());
    all
  }

  fn stands_in(&self, menus: Vec<SignalId>) {
    *self.stands_in.lock().unwrap_or_else(PoisonError::into_inner) = menus;
  }

  pub fn close(&self) {
    set(&self.open, false);
  }
}

/// What stands in it is made even while it is closed. Where that is much, put it in only while `handle.is_open()`.
pub fn menu(handle: &Handle) -> Menu {
  Menu {
    handle: handle.clone(),
    made: Arc::new(()),
    id: None,
    parts: Vec::new(),
    keys: None,
    leaves_focus: false,
    lets_presses_by: false,
    width: WIDTH,
    grows: false,
    placement: None,
    offset: None,
    highest: f32::INFINITY,
    enough_above: f32::INFINITY,
    stays_on_its_side: false,
    page: None,
    back: None,
    begins_at: None,
    stops: Vec::new(),
    hears_first: None,
    by_key: Vec::new(),
  }
}

/// The field is the button of `handle`, and what is typed goes on in there.
pub(crate) fn over_a_field(id: &str, handle: &Handle, keys: &MenuKeys, width: f32) -> Menu {
  menu(handle)
    .id(id)
    .width(width)
    .placement(Placement::TopStart)
    .offset(0.0, Space::Sm.px())
    .stays_on_its_side()
    .leaves_focus(keys)
}

type Does = Arc<dyn Fn() + Send + Sync>;
type Hears = Arc<dyn Fn(&KeyboardEvent) + Send + Sync>;

#[derive(Clone)]
#[must_use = "it is an element once it is put into one"]
pub struct Menu {
  handle: Handle,
  /// What stands in it cannot be compared, so one that was made anew is another one.
  made: Arc<()>,
  id: Option<Arc<str>>,
  parts: Vec<Part>,
  keys: Option<MenuKeys>,
  leaves_focus: bool,
  lets_presses_by: bool,
  width: f32,
  grows: bool,
  placement: Option<Placement>,
  offset: Option<Offset>,
  highest: f32,
  enough_above: f32,
  stays_on_its_side: bool,
  page: Option<Arc<str>>,
  back: Option<Does>,
  begins_at: Option<ElementRef>,
  stops: Vec<ElementRef>,
  hears_first: Option<Hears>,
  by_key: Vec<Heard>,
}

#[derive(Clone, Copy)]
struct Offset {
  beyond: f32,
  away: f32,
}

#[derive(Clone)]
pub struct Pick {
  pub item: MenuItem,
  pub is_chosen: bool,
  pub can_be: bool,
  pub takes: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
struct Picked {
  element: ElementRef,
  can_be: bool,
  takes: Does,
}

#[derive(Clone)]
pub struct ByKey {
  pub item: MenuItem,
  pub key: &'static str,
  /// Without it neither the item nor its key does anything, and the key is not shown.
  pub can_be: bool,
  pub keeps_open: bool,
  pub does: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
struct Heard {
  stroke: Stroke,
  keeps_open: bool,
  does: Does,
}

#[derive(Clone)]
enum Part {
  Stays(MenuEntry),
  Entry(MenuEntry),
  Lines(Vec<MenuEntry>),
  Picks(Vec<(MenuItem, Picked)>),
  Opens(MenuItem, Box<Menu>),
  Fills(Arc<dyn Fn(f32) -> Element + Send + Sync>),
}

impl PartialEq for Menu {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.made, &other.made)
  }
}

impl Menu {
  pub fn id(mut self, id: impl Into<Arc<str>>) -> Self {
    self.id = Some(id.into());
    self
  }

  pub fn width(mut self, width: f32) -> Self {
    self.width = width;
    self
  }

  /// For names that a person has given, such as those of accounts and projects.
  pub fn grows(mut self) -> Self {
    self.grows = true;
    self
  }

  /// Where there is no room it opens on the other side.
  pub fn placement(mut self, placement: Placement) -> Self {
    self.placement = Some(placement);
    self
  }

  /// It reaches `beyond` past the edge of the button that it is flush with otherwise, and stands `away` from the button.
  pub fn offset(mut self, beyond: f32, away: f32) -> Self {
    self.offset = Some(Offset { beyond, away });
    self
  }

  pub fn highest(mut self, highest: f32) -> Self {
    self.highest = highest;
    self
  }

  /// Heeded only in a second menu, which otherwise opens wherever there is more room.
  pub fn enough_above(mut self, enough: f32) -> Self {
    self.enough_above = enough;
    self
  }

  /// Heeded only in a menu that opens above its button or below it, flush with its start.
  fn stays_on_its_side(mut self) -> Self {
    self.stays_on_its_side = true;
    self
  }

  fn part(mut self, part: Part) -> Self {
    self.parts.push(part);
    self
  }

  pub fn item(self, item: MenuItem) -> Self {
    self.part(Part::Entry(item.into()))
  }

  pub fn items(self, items: impl IntoIterator<Item = MenuItem>) -> Self {
    items.into_iter().fold(self, Self::item)
  }

  /// Its key is heard only while the menu is open and nothing is typed in it.
  pub fn by_key(mut self, line: ByKey) -> Self {
    let ByKey {
      item,
      key,
      can_be,
      keeps_open,
      does,
    } = line;
    let pressed = does.clone();
    let item = item
      .disabled(!can_be)
      .keeps_open(keeps_open)
      .on_select(move || pressed());
    if !can_be {
      return self.item(item);
    }
    self.by_key.push(Heard {
      stroke: Stroke::from(key),
      keeps_open,
      does,
    });
    self.item(item.shortcut(key))
  }

  pub fn separator(self) -> Self {
    self.part(Part::Entry(MenuEntry::Separator))
  }

  pub fn heading(self, heading: &str) -> Self {
    self.part(Part::Entry(MenuEntry::Heading(heading.into())))
  }

  pub fn child(self, child: impl Into<Element>) -> Self {
    self.part(Part::Entry(MenuEntry::Element(child.into())))
  }

  /// What scrolls where the window has too little room, while all the rest stays in view. In a menu without it that is
  /// everything from the first item on.
  pub fn lines(self, lines: impl IntoIterator<Item = impl Into<MenuEntry>>) -> Self {
    self.part(Part::Lines(lines.into_iter().map(Into::into).collect()))
  }

  pub fn picks_that_tab_takes(self, picks: impl IntoIterator<Item = Pick>) -> Self {
    let picks: Vec<Pick> = picks.into_iter().collect();
    let chosen = picks.iter().position(|pick| pick.is_chosen && pick.can_be);
    let begins_at = chosen.or_else(|| picks.iter().position(|pick| pick.can_be));
    let picks = picks.into_iter().enumerate().map(|(at, pick)| {
      let (handle, takes) = (self.handle.clone(), pick.takes);
      let takes: Does = Arc::new(move || {
        takes();
        handle.close();
      });
      let picked = Picked {
        element: ElementRef::new(),
        can_be: pick.can_be,
        takes: takes.clone(),
      };
      let item = pick.item.checked(pick.is_chosen).disabled(!pick.can_be);
      let item = item.keeps_open(true).on_select(move || takes());
      (item.state(STARTS, begins_at == Some(at)), picked)
    });
    let picks = picks.collect();
    self.part(Part::Picks(picks))
  }

  /// It stays in view, unlike the other lines.
  pub fn opens(self, item: MenuItem, second: Menu) -> Self {
    self.part(Part::Opens(item, Box::new(second)))
  }

  /// It has to be the only part of its menu, for no other gets any room.
  pub(crate) fn fills(self, fills: impl Fn(f32) -> Element + Send + Sync + 'static) -> Self {
    self.part(Part::Fills(Arc::new(fills)))
  }

  /// lurq closes a second menu with the left arrow before what stands in it hears of that.
  pub(crate) fn hears_first(mut self, hears: impl Fn(&KeyboardEvent) + Send + Sync + 'static) -> Self {
    self.hears_first = Some(Arc::new(hears));
    self
  }

  /// By itself Tab closes a menu of lurq.
  pub fn tab_goes_round(mut self, stops: impl IntoIterator<Item = ElementRef>) -> Self {
    self.stops = stops.into_iter().collect();
    self
  }

  /// Heeded when another [`Self::page`] is shown, and not as the menu opens.
  pub fn begins_at(mut self, element: &ElementRef) -> Self {
    self.begins_at = Some(element.clone());
    self
  }

  /// For a menu with a [`search`]: the focus stays there while the arrow keys move through the items.
  /// When the name of any line changes, it begins at its first line again, unless the one that the keys are on has a `.key(..)`.
  pub fn keeps_focus(mut self, keys: &MenuKeys) -> Self {
    self.keys = Some(keys.clone());
    self
  }

  /// A press beside the menu closes it and goes on to what is there.
  pub fn leaves_focus(mut self, keys: &MenuKeys) -> Self {
    self.leaves_focus = true;
    self.keeps_focus(keys)
  }

  /// Else the first press beside it only closes it.
  pub(crate) fn lets_presses_by(mut self) -> Self {
    self.lets_presses_by = true;
    self
  }

  /// The focus goes to what comes first whenever another page is shown.
  /// `back` is called for the left arrow, and once more when the menu is closed, so that it opens again as it was at first.
  pub fn page(mut self, name: &str, back: impl Fn() + Send + Sync + 'static) -> Self {
    self.page = Some(name.into());
    self.back = Some(Arc::new(back));
    self
  }

  /// [`Self::page`] with the line that says where one is and leads back.
  pub fn back(
    self,
    ctx: &mut Ctx,
    id: &str,
    name: &str,
    at_the_right: impl IntoIterator<Item = Element>,
    back: impl Fn() + Send + Sync + 'static,
  ) -> Self {
    let back: Does = Arc::new(back);
    let goes = back.clone();
    let label = Words::of(ctx).t_args("menu.back", [("name", name)]);
    let goes = Keys::of(ctx).presses().once(id, move || goes());
    let button = icon_button("chevron-left", &label)
      .id(id)
      .ref_element(self.handle.back_button.clone())
      .on_click(goes);
    let line = Row::new()
      .height(height::ROW)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .child(tipped(&label, button))
      .child(cut(name, Type::Name).name())
      .child(Row::new().flex(1.0))
      .with_children(at_the_right);
    let button = self.handle.back_button.clone();
    self
      .begins_at(&button)
      .page(name, move || back())
      .part(Part::Stays(MenuEntry::Element(line.into())))
      .separator()
  }
}

impl From<Menu> for Element {
  fn from(menu: Menu) -> Self {
    let key = format!("menu-{:?}", menu.handle.open.id());
    Element::component_keyed::<floats::Floats>(key, menu)
  }
}

pub fn item(label: &str) -> MenuItem {
  MenuItem::new(label)
}

pub fn choice(symbol_name: &'static str, name: &str, says: &str) -> MenuItem {
  MenuItem::new(name)
    .leading(symbol(symbol_name))
    .detail(says)
    .content(meant(name, says))
    .state(CHOICE, true)
}

/// With how many are hidden, or `None` once all are there. It leaves the menu open.
pub fn more(words: &Words, hidden: Option<usize>) -> MenuItem {
  let item = match hidden {
    Some(hidden) => item(&words.t("common.show_more"))
      .icon("chevron-down")
      .beside(&format!("· {}", words.number(hidden))),
    None => item(&words.t("common.show_less")).icon("chevron-up"),
  };
  item.key("more").quiet().state(MORE, true).keeps_open(true)
}

/// The menu needs `.keeps_focus(keys)` with the same `keys`, or the arrow keys do not move through it. What was typed is gone
/// when the menu opens again.
pub fn search(placeholder: &str, text: &Signal<String>, keys: &MenuKeys) -> Search {
  Search::new(placeholder, text, keys)
}

pub fn note(text: &str) -> Element {
  small(text, Shade::Soft)
}

pub fn trouble(text: &str) -> Element {
  small(text, Shade::Attention)
}

fn small(text: &str, shade: Shade) -> Element {
  Column::new()
    .padding_horizontal(Space::Sm)
    .padding_vertical(Space::Xs)
    .child(Text::new(text).variant(Type::Label.wrapped()).color(shade))
    .into()
}
