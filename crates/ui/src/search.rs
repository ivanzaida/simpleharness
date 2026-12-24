use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Modal, Root};
use lurq::app::events::{KeyboardEvent, MouseEvent, ScrollEvent, TextInputEvent};
use lurq::app::theme::ShadowStyle;
use lurq::components::{Column, Row, Text, TextInput, VirtualizedList};
use lurq::core::{Memo, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState, ShrinkLimit};
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use lurq::node::{CursorIcon, Element};

use crate::controls::{Beside, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::{Cut, LEAST_OF_A_NAME, Mark, cut};
use crate::signals::set;
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, height};
use crate::title_bar::LEAST_OF_A_PROJECT;

pub const WIDTH: f32 = 560.0;

const ALL: Dimension = Dimension::Pct(100.0);
const FROM_WINDOW_TOP: f32 = 112.0;
const LINES: usize = 10;
const STEP: f32 = height::LINE + Space::Xxs.px();
const DIVIDER: f32 = 1.0;
const BESIDE_LINES: f32 = 3.0 * Space::Xs.px() + height::LINE + 3.0 * Space::Xxs.px() + DIVIDER;
const BEFORE_WORDS: f32 = Space::Md.px() + Space::Lg.px() + Space::Sm.px();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
  pub id: Arc<str>,
  pub name: String,
  pub project: String,
  pub mark: Option<Mark>,
  pub is_archived: bool,
  pub age: String,
}

/// It does not take the focus as it appears. [`over`] does that.
#[derive(Clone)]
pub struct Search {
  pub id: Arc<str>,
  pub text: Signal<String>,
  /// It reads `text` and all that it searches. Whoever types quickly and presses Enter opens the chat that stands first by then,
  /// even if it was not drawn yet.
  pub found: Memo<Arc<Vec<Found>>>,
  pub are_chats_disabled: bool,
  /// Made once, in `create`.
  pub on_open: Arc<dyn Fn(&str) + Send + Sync>,
}

impl PartialEq for Search {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.text.id(), self.found.id()) == (&other.id, other.text.id(), other.found.id())
      && self.are_chats_disabled == other.are_chats_disabled
      && Arc::ptr_eq(&self.on_open, &other.on_open)
  }
}

impl From<Search> for Element {
  fn from(search: Search) -> Self {
    let key = search.id.clone();
    let highest = LINES as f32 * STEP;
    Element::component_keyed::<Panel>(key, Within { search, highest })
  }
}

/// Whoever opens a chat has to close it as well, and what was typed stays in `search.text`. `on_close` is made once, in `create`.
pub fn over(search: Search, open: &Signal<bool>, on_close: Arc<dyn Fn() + Send + Sync>) -> Element {
  let key = search.id.clone();
  let open = open.clone();
  Element::component_keyed::<Over>(key, Opened { search, open, on_close })
}

#[derive(Clone)]
struct Opened {
  search: Search,
  open: Signal<bool>,
  on_close: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    self.search == other.search && self.open.id() == other.open.id() && Arc::ptr_eq(&self.on_close, &other.on_close)
  }
}

struct Over {
  keys: Keys,
}

impl Component for Over {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self { keys: Keys::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { search, open, on_close } = ctx.props::<Opened>().clone();
    if !open.get() {
      return Element::from(Column::new());
    }
    let window = ctx.window();
    // What is laid over the window begins below its bar.
    let top = FROM_WINDOW_TOP - window.title_bar_inset();
    let room = window.logical_height() - FROM_WINDOW_TOP - Space::Section.px() - BESIDE_LINES;
    let highest = room.min(LINES as f32 * STEP).max(STEP);
    let (keys, closes, dismissed) = (self.keys.clone(), on_close.clone(), on_close);
    let closes = {
      let shuts = open.clone();
      self.keys.presses().once(&search.id, move || {
        set(&shuts, false);
        closes();
      })
    };
    let beside = Column::new()
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .padding(Padding::horizontal(Space::Lg).top(top))
      .focusable(false)
      .on_mouse_down(move |event: MouseEvent| keys.pressed(&event, &[]))
      .on_click(closes)
      .child(
        Column::new()
          .width(WIDTH)
          .max_width(ALL)
          .rounded(Radius::Xl)
          .box_shadow(ShadowStyle::Md)
          .child(Element::component::<Panel>(Within { search, highest })),
      );
    Modal::new(beside)
      .open(open)
      .target(Root)
      .takes_focus(true)
      .on_dismiss(move || dismissed())
      .into()
  }
}

#[derive(Clone, PartialEq)]
struct Within {
  search: Search,
  highest: f32,
}

struct Panel {
  beside: Beside,
  keys: Keys,
  /// By its id, for the list can change while one looks at it.
  chosen: Signal<Option<Arc<str>>>,
  scroll: ScrollState,
  shown: Mutex<Option<(Arc<Vec<Found>>, f32)>>,
  /// A chat that comes to lie under a pointer that nobody has moved is not chosen.
  is_at_rest: Arc<AtomicBool>,
}

impl Component for Panel {
  type Props = Within;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      beside: Beside::provide(ctx),
      keys: Keys::of(ctx),
      chosen: ctx.signal(None),
      scroll: ScrollState::new(),
      shown: Mutex::default(),
      is_at_rest: Arc::new(AtomicBool::new(true)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Within { search, highest } = ctx.props::<Within>().clone();
    let words = Words::of(ctx);
    let found = search.found.get();
    let at = place_of(&found, self.chosen.get().as_deref());
    self.keeps_in_view(&found, at, highest);
    let below = match found.get(at) {
      Some(chosen) => self.list(ctx, &search, &found, chosen.id.clone(), highest),
      None => says_nothing(&words.t(if search.text.get().trim().is_empty() {
        "search.no_other_chats"
      } else {
        "search.nothing_found"
      })),
    };
    let divider = Column::new()
      .width(ALL)
      .padding_horizontal(Space::Md)
      .padding_vertical(Space::Xs)
      .child(Row::new().width(ALL).height(DIVIDER).background(Shade::Raised2));
    Column::new()
      .id(search.id.clone())
      .ref_element(self.beside.frame())
      .describe("a11y_role", "dialog")
      .describe("a11y_name", words.t("search.chats"))
      .width(WIDTH)
      .max_width(ALL)
      .spacing(Space::Xxs)
      // The last line has below it what is free between two, so there is that much less to add. At the sides each part has its
      // own room, or the bar of the list would stand on the ends of its lines.
      .padding(Padding::vertical(Space::Xs).bottom(if found.is_empty() { Space::Xs } else { Space::Xxs }))
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      // Without it a press on what is no field takes the focus from the one that is.
      .focusable(false)
      .on_click(|event: MouseEvent| event.stop_propagation())
      .child(self.field(ctx, &search, found.get(at)))
      .child(divider)
      .child(below)
  }
}

impl Panel {
  /// lurq's list would else look for where the first line in view has gone, and builds all of them for that.
  fn keeps_in_view(&self, found: &Arc<Vec<Found>>, at: usize, highest: f32) {
    let before = self
      .shown
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .replace((found.clone(), highest));
    if before.is_some_and(|(before, height)| !Arc::ptr_eq(&before, found) || height != highest) {
      // The height that `scroll` knows is that of the list as it was.
      let view = highest.min(found.len() as f32 * STEP);
      let y = least_scrolled_to(&self.scroll, view, at);
      self.scroll.set_scroll_pending(0.0, y);
    }
  }

  fn field(&self, ctx: &Ctx, search: &Search, chosen: Option<&Found>) -> Row {
    let (look, label) = (ctx.theme(), Words::of(ctx).t("search.chats"));
    let of = |shade: Shade| TextStyle {
      color: look.palette_color(shade),
      ..look.typography_style(Type::Label)
    };
    let typed = {
      let (chosen, scroll) = (self.chosen.clone(), self.scroll.clone());
      let is_at_rest = self.is_at_rest.clone();
      move || {
        is_at_rest.store(true, Ordering::Relaxed);
        set(&chosen, None);
        scroll.set_scroll_pending(0.0, 0.0);
      }
    };
    let mut field = TextInput::new(search.text.clone())
      .single_line()
      .text_style(of(Shade::Text))
      .placeholder(&label)
      .placeholder_style(of(Shade::Soft))
      .width(ALL)
      .height(height::LINE)
      .tab_index(0)
      .describe("a11y_role", "combobox")
      .describe("a11y_name", label)
      .describe("a11y_expanded", "true")
      .describe("a11y_autocomplete", "list")
      .on_key_down(self.on_key(search))
      .on_input(move |_: TextInputEvent| typed())
      .id(format!("{}-field", search.id));
    if let Some(chosen) = chosen {
      field = field.describe("a11y_activedescendant", called(chosen));
    }
    Row::new()
      .width(ALL)
      .height(height::LINE)
      .align_items(Alignment::Center)
      .spacing(Space::Sm)
      .padding_horizontal(Space::Md)
      .child(symbol("search"))
      .child(Row::new().flex(1.0).min_width(0.0).child(field))
  }

  fn on_key(&self, search: &Search) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let (keys, chosen, scroll) = (self.keys.clone(), self.chosen.clone(), self.scroll.clone());
    let is_at_rest = self.is_at_rest.clone();
    let Search {
      found,
      on_open,
      are_chats_disabled,
      ..
    } = search.clone();
    move |event: KeyboardEvent| {
      let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
      if !event.focus_within || event.composing || !is_plain {
        return;
      }
      let found = found.get();
      let at = place_of(&found, chosen.get_untracked().as_deref());
      let last = found.len().saturating_sub(1);
      let next = match event.key.as_str() {
        "ArrowDown" if at < last => at + 1,
        "ArrowDown" => 0,
        "ArrowUp" if at > 0 => at - 1,
        "ArrowUp" => last,
        "Enter" => {
          event.stop_propagation();
          event.prevent_default();
          if let Some(chosen) = found.get(at).filter(|_| !are_chats_disabled && !keys.is_held()) {
            on_open(&chosen.id);
          }
          return;
        }
        _ => return,
      };
      event.stop_propagation();
      event.prevent_default();
      is_at_rest.store(true, Ordering::Relaxed);
      if let Some(next_one) = found.get(next) {
        let y = least_scrolled_to(&scroll, scroll.viewport_height(), next);
        scroll.set_scroll_pending(0.0, y);
        set(&chosen, Some(next_one.id.clone()));
      }
    }
  }

  fn list(&self, ctx: &mut Ctx, search: &Search, found: &Arc<Vec<Found>>, chosen: Arc<str>, highest: f32) -> Element {
    let bar = ctx.theme().scrollbar().clone();
    let scrolled = {
      let (all, signal, scroll) = (found.clone(), self.chosen.clone(), self.scroll.clone());
      let is_at_rest = self.is_at_rest.clone();
      // It is told before a wheel's turn moves anything.
      move |event: ScrollEvent| {
        is_at_rest.store(false, Ordering::Relaxed);
        let at = place_of(&all, signal.get_untracked().as_deref());
        let kept = in_view(&scroll, scroll.scroll_target().1 - event.delta_y, at);
        if let Some(found) = all.get(kept).filter(|_| kept != at) {
          set(&signal, Some(found.id.clone()));
        }
      }
    };
    let acts = Acts {
      search: search.id.clone(),
      chosen: self.chosen.clone(),
      is_at_rest: self.is_at_rest.clone(),
      on_open: search.on_open.clone(),
    };
    let list = VirtualizedList::new_shared(ctx, found.clone())
      .with_scroll_state(self.scroll.clone())
      .scrollbar(bar)
      .estimate_height(|_| STEP)
      .on_scroll(scrolled)
      .width(ALL)
      .max_height(highest)
      .mount_keyed::<Line, _, _, _>(
        |found| found.id.clone(),
        move |found| Shown {
          acts: acts.clone(),
          is_chosen: found.id == chosen,
          found: found.clone(),
        },
      );
    Column::new()
      .id(format!("{}-found", search.id))
      .describe("a11y_role", "listbox")
      .describe(
        "a11y_disabled",
        if search.are_chats_disabled { "true" } else { "false" },
      )
      .inert(search.are_chats_disabled)
      .opacity(if search.are_chats_disabled { NOT_NOW } else { 1.0 })
      .width(ALL)
      .align_items(Alignment::Stretch)
      .child(list)
      .into()
  }
}

fn place_of(found: &[Found], chosen: Option<&str>) -> usize {
  let at = chosen.and_then(|chosen| found.iter().position(|found| &*found.id == chosen));
  at.unwrap_or(0)
}

fn least_scrolled_to(scroll: &ScrollState, view: f32, at: usize) -> f32 {
  let (y, top) = (scroll.scroll_target().1, at as f32 * STEP);
  if view <= 0.0 || top < y {
    return top;
  }
  y.max(top + STEP - view)
}

fn in_view(scroll: &ScrollState, y: f32, at: usize) -> usize {
  let view = scroll.viewport_height();
  let y = y.clamp(0.0, (scroll.content_height() - view).max(0.0));
  let first = (y / STEP).ceil() as usize;
  let last = ((y + view) / STEP).floor() as usize;
  at.clamp(first, last.saturating_sub(1).max(first))
}

fn called(found: &Found) -> String {
  format!("{} · {}", found.name, found.project)
}

fn says_nothing(why: &str) -> Element {
  Column::new()
    .width(ALL)
    .padding(Padding::all(Space::Sm).left(BEFORE_WORDS).right(Space::Md))
    .child(Text::new(why).variant(Type::Label.wrapped()).color(Shade::Soft))
    .into()
}

#[derive(Clone)]
struct Acts {
  search: Arc<str>,
  chosen: Signal<Option<Arc<str>>>,
  is_at_rest: Arc<AtomicBool>,
  on_open: Arc<dyn Fn(&str) + Send + Sync>,
}

#[derive(Clone)]
struct Shown {
  acts: Acts,
  is_chosen: bool,
  found: Found,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    (self.is_chosen, &self.found, &self.acts.search) == (other.is_chosen, &other.found, &other.acts.search)
      && Arc::ptr_eq(&self.acts.on_open, &other.acts.on_open)
  }
}

struct Line;

impl Component for Line {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { acts, is_chosen, found } = ctx.props::<Shown>().clone();
    let Acts {
      search,
      chosen,
      is_at_rest,
      on_open,
    } = acts;
    let id = found.id.clone();
    let chooses = move || set(&chosen, Some(id.clone()));
    let (entered, moved) = (chooses.clone(), chooses);
    let rests = is_at_rest.clone();
    let id = found.id.clone();
    let words = Words::of(ctx);
    let age: Arc<str> = match (found.is_archived, &*found.age) {
      (false, age) => age.into(),
      (true, "") => words.t("search.archived"),
      (true, age) => words.t_args("search.archived_since", [("age", age)]),
    };
    let mark = Row::new()
      .size(Space::Lg.px(), Space::Lg.px())
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .with_children(found.mark.map(|mark| mark.drawn(&words)));
    let named = Row::new()
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .min_width(0.0)
      .flex_shrink(1.0)
      .child(
        gives(cut(&found.name, Type::Label))
          .shrink_order(1)
          .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
          .shrink_then(3, ShrinkLimit::MinSize),
      )
      // In one text with the project it would stand behind a name that is read from right to left.
      .child(
        Text::new("·")
          .variant(Type::Label)
          .color(Shade::Soft)
          .nowrap()
          .flex_shrink(0.0),
      )
      .child(
        gives(cut(&found.project, Type::Label).color(Shade::Soft))
          .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_PROJECT))
          .shrink_then(2, ShrinkLimit::MinSize),
      );
    let mut row = Row::new()
      .id(format!("{search}-{}", found.id))
      .describe("a11y_role", "option")
      .describe("a11y_name", called(&found))
      .describe("a11y_description", age.clone())
      .describe("a11y_selected", if is_chosen { "true" } else { "false" })
      .width(ALL)
      .height(height::LINE)
      .align_items(Alignment::Center)
      .spacing(Space::Sm)
      .padding_horizontal(Space::Sm)
      .rounded(Radius::Md)
      .cursor(CursorIcon::Pointer)
      .on_mouse_enter(move || {
        if !rests.load(Ordering::Relaxed) {
          entered();
        }
      })
      .on_mouse_move(move |_: MouseEvent| {
        is_at_rest.store(false, Ordering::Relaxed);
        moved();
      })
      .on_click(move |_| on_open(&id))
      .child(mark)
      .child(named)
      .child(Row::new().flex(1.0))
      .child(Text::new(&age).variant(Type::Label).color(Shade::Soft).nowrap());
    if is_chosen {
      row = row.background(Shade::Raised2);
    }
    Column::new()
      .width(ALL)
      .height(STEP)
      .padding_horizontal(Space::Xs)
      .child(row)
  }
}

fn gives(text: Cut) -> Row {
  Row::new().min_width(0.0).flex_shrink(1.0).child(text)
}
