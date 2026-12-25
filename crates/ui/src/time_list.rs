use std::iter::once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use jiff::civil::Time;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::app::events::{KeyboardEvent, MouseEvent, ScrollEvent};
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, ScrollVertical, Text};
use lurq::core::{Effect, ElementRef, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::layout::scrollbar::ScrollBarStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};

use crate::clock::Clock;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::{DIVIDER, Handle, Menu, menu};
use crate::signals::set;
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, height, icon};

pub const WIDTH: f32 = 160.0;

const ALL: Dimension = Dimension::Pct(100.0);
const AROUND: f32 = Space::Xs.px();
const STEP: f32 = height::ROW + Space::Xxs.px();
/// Of the line at each end half is seen then, by which one knows that there are others.
const HIGHEST: f32 = 7.0 * STEP;
const BEFORE_WHAT_IS_CHOSEN: f32 = 3.0 * STEP - height::ROW / 2.0;

const FIVE: usize = 5;
const ONE_NUMBER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
  pub chosen: Time,
  /// With `None` nothing can be chosen.
  pub first_to_come: Option<Time>,
  pub odd_minute: Option<i8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
  Hours,
  Minutes,
}

fn every_five() -> impl Iterator<Item = i8> {
  (0..60).step_by(FIVE)
}

fn written(lane: Lane, number: i8) -> String {
  match lane {
    Lane::Hours => number.to_string(),
    Lane::Minutes => format!("{number:02}"),
  }
}

impl Times {
  fn numbers(self, lane: Lane) -> Vec<i8> {
    match lane {
      Lane::Hours => (0..24).collect(),
      Lane::Minutes => {
        let mut minutes: Vec<i8> = every_five().chain(self.odd_minute).collect();
        minutes.sort_unstable();
        minutes.dedup();
        minutes
      }
    }
  }

  fn chosen(self, lane: Lane) -> i8 {
    match lane {
      Lane::Hours => self.chosen.hour(),
      Lane::Minutes => self.chosen.minute(),
    }
  }

  fn can_be(self, lane: Lane, number: i8) -> bool {
    match lane {
      Lane::Hours => self.minute_in(number).is_some(),
      Lane::Minutes => self.is_to_come(self.chosen.hour(), number),
    }
  }

  fn is_to_come(self, hour: i8, minute: i8) -> bool {
    self
      .first_to_come
      .is_some_and(|first| (first.hour(), first.minute()) <= (hour, minute))
  }

  fn minute_in(self, hour: i8) -> Option<i8> {
    let mut minutes = once(self.chosen.minute()).chain(every_five()).chain(self.odd_minute);
    minutes.find(|minute| self.is_to_come(hour, *minute))
  }

  fn lit(self, lane: Lane, at: Option<i8>) -> Option<i8> {
    let mut numbers = at.into_iter().chain(once(self.chosen(lane))).chain(self.numbers(lane));
    numbers.find(|number| self.can_be(lane, *number))
  }

  /// "1" is 1 where there is one, and else the first that begins with it.
  fn typed(self, lane: Lane, digits: &str) -> Option<i8> {
    let can_be = |number: &i8| self.can_be(lane, *number);
    let numbers: Vec<i8> = self.numbers(lane).into_iter().filter(can_be).collect();
    let whole = digits.parse().ok();
    let is_whole = numbers.iter().copied().find(|number| Some(*number) == whole);
    is_whole.or_else(|| {
      let begins = |number: &i8| written(lane, *number).starts_with(digits);
      numbers.into_iter().find(begins)
    })
  }
}

/// One for each list, made in `create`.
#[derive(Clone)]
pub struct TimeList(Arc<Inner>);

struct Inner {
  handle: Handle,
  focus: FocusHandle,
  clock: Clock,
  keys: Keys,
  hours: Side,
  minutes: Side,
  given: Mutex<Option<Given>>,
  typed: Mutex<Option<Typed>>,
  untaken: Mutex<Option<Untaken>>,
  /// Whichever number comes to lie under a pointer that nobody has moved is not meant.
  is_at_rest: AtomicBool,
  pointed_at: Mutex<Option<(Lane, i8)>>,
  _closes: Effect,
}

struct Side {
  own: ElementRef,
  scroll: ScrollState,
  at: Signal<Option<i8>>,
}

#[derive(Clone)]
struct Given {
  times: Times,
  on_choose: Arc<dyn Fn(Time) + Send + Sync>,
}

/// Digits that were typed are meant however one goes on, and what the arrows have gone to only if that is with Tab.
#[derive(Clone, Copy)]
struct Untaken {
  lane: Lane,
  number: i8,
  is_meant: bool,
}

struct Typed {
  lane: Lane,
  digits: String,
  at: Duration,
}

impl PartialEq for TimeList {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl TimeList {
  pub fn new(ctx: &mut Ctx) -> Self {
    let side = || Side {
      own: ElementRef::new(),
      scroll: ScrollState::new(),
      at: Signal::new(None),
    };
    let handle = Handle::new(ctx);
    // Tab, a press beside it and another menu that opens each close it in a way of their own.
    let closes = |own: &Weak<Inner>| {
      let (handle, own) = (handle.clone(), own.clone());
      Effect::new(move || {
        if !handle.is_open()
          && let Some(own) = own.upgrade()
        {
          Self(own).takes_what_is_meant(None);
        }
      })
    };
    Self(Arc::new_cyclic(|own| Inner {
      _closes: closes(own),
      handle: handle.clone(),
      focus: ctx.focus_handle(),
      clock: Clock::of(ctx),
      keys: Keys::of(ctx),
      hours: side(),
      minutes: side(),
      given: Mutex::default(),
      typed: Mutex::default(),
      untaken: Mutex::default(),
      is_at_rest: AtomicBool::new(true),
      pointed_at: Mutex::default(),
    }))
  }

  pub fn handle(&self) -> &Handle {
    &self.0.handle
  }

  fn side(&self, lane: Lane) -> &Side {
    match lane {
      Lane::Hours => &self.0.hours,
      Lane::Minutes => &self.0.minutes,
    }
  }

  fn opens(&self, times: Times, height: f32) {
    for lane in [Lane::Hours, Lane::Minutes] {
      let side = self.side(lane);
      set(&side.at, None);
      let before = BEFORE_WHAT_IS_CHOSEN.min((height - height::ROW) / 2.0);
      let top = place_of(times, lane, times.chosen(lane)) - before;
      side.scroll.set_scroll_pending(0.0, top.max(0.0));
    }
    *lock(&self.0.typed) = None;
    *lock(&self.0.pointed_at) = None;
    self.0.is_at_rest.store(true, Ordering::Relaxed);
  }

  fn focused(&self) -> Option<Lane> {
    let has_focus = |lane: &Lane| self.side(*lane).own.focus_signal().get_untracked();
    [Lane::Hours, Lane::Minutes].into_iter().find(has_focus)
  }

  fn hears(&self, event: &KeyboardEvent) {
    if !self.0.handle.is_open() || event.composing || event.default_prevented() {
      return;
    }
    if event.key == "Escape" {
      *lock(&self.0.untaken) = None;
      return;
    }
    let has_command = event.ctrl || event.alt || event.meta;
    if event.key == "Tab" && !has_command {
      if let Some(untaken) = lock(&self.0.untaken).as_mut() {
        untaken.is_meant = true;
      }
      return;
    }
    let is_digit = matches!(event.key.as_bytes(), [key] if key.is_ascii_digit());
    // On a French keyboard the digits above the letters are typed with Shift.
    let is_plain = !has_command && (is_digit || !event.shift);
    let Some(lane) = self.focused().filter(|_| is_plain) else {
      return;
    };
    self.takes_what_is_meant(Some(lane));
    let Some(Given { times, .. }) = lock(&self.0.given).clone() else {
      return;
    };
    let lit = times.lit(lane, self.side(lane).at.get_untracked());
    let mut numbers = times.numbers(lane);
    numbers.retain(|number| times.can_be(lane, *number));
    let last = numbers.len().saturating_sub(1);
    let at = numbers.iter().position(|number| Some(*number) == lit).unwrap_or(0);
    let is_held = self.0.keys.is_held();
    let to = match &*event.key {
      "ArrowDown" => numbers.get(if at < last { at + 1 } else { 0 }),
      "ArrowUp" => numbers.get(at.checked_sub(1).unwrap_or(last)),
      "Home" => numbers.first(),
      "End" => numbers.last(),
      "ArrowLeft" => {
        self.goes_on_in(Lane::Hours);
        None
      }
      "ArrowRight" => {
        self.goes_on_in(Lane::Minutes);
        None
      }
      "Enter" | " " => {
        if let Some(lit) = lit.filter(|_| !is_held) {
          self.takes(lane, lit);
        }
        None
      }
      digit if is_digit => {
        let to = (!is_held).then(|| self.types(times, lane, digit)).flatten();
        numbers.iter().find(|number| Some(**number) == to)
      }
      _ => return,
    };
    event.stop_propagation();
    event.prevent_default();
    self.0.is_at_rest.store(true, Ordering::Relaxed);
    if let Some(to) = to.copied() {
      set(&self.side(lane).at, Some(to));
      self.brings_into_view(times, lane, to, None);
      let mut untaken = lock(&self.0.untaken);
      *untaken = Some(Untaken {
        lane,
        number: to,
        is_meant: is_digit || untaken.is_some_and(|before| before.is_meant),
      });
    }
  }

  fn types(&self, times: Times, lane: Lane, digit: &str) -> Option<i8> {
    let now = self.0.clock.passed();
    let mut typed = lock(&self.0.typed);
    let before = typed
      .take()
      .filter(|typed| typed.lane == lane && now.saturating_sub(typed.at) <= ONE_NUMBER);
    let on = before.map(|before| before.digits + digit);
    let on = on.and_then(|digits| Some((times.typed(lane, &digits)?, digits)));
    let (to, digits) = match on {
      Some((to, digits)) => (Some(to), digits),
      None => (times.typed(lane, digit), digit.to_owned()),
    };
    *typed = Some(Typed { lane, digits, at: now });
    to
  }

  fn goes_to(&self, lane: Lane) {
    self.takes_what_is_meant(Some(lane));
    if self.focused() != Some(lane) {
      self.0.focus.focus(&self.side(lane).own);
    }
  }

  fn goes_on_in(&self, lane: Lane) {
    self.goes_to(lane);
    let Some(Given { times, .. }) = lock(&self.0.given).clone() else {
      return;
    };
    if let Some(lit) = times.lit(lane, self.side(lane).at.get_untracked()) {
      self.brings_into_view(times, lane, lit, None);
    }
  }

  fn takes_what_is_meant(&self, but_in: Option<Lane>) {
    let untaken = lock(&self.0.untaken).take_if(|untaken| Some(untaken.lane) != but_in);
    if let Some(Untaken { lane, number, .. }) = untaken.filter(|untaken| untaken.is_meant) {
      self.chooses(lane, number);
    }
  }

  fn takes(&self, lane: Lane, number: i8) {
    self.takes_what_is_meant(Some(lane));
    *lock(&self.0.untaken) = None;
    *lock(&self.0.typed) = None;
    if !self.chooses(lane, number) {
      return;
    }
    match lane {
      Lane::Hours => {
        set(&self.0.minutes.at, None);
        self.goes_on_in(Lane::Minutes);
      }
      Lane::Minutes => self.0.handle.close(),
    }
  }

  fn chooses(&self, lane: Lane, number: i8) -> bool {
    let given = lock(&self.0.given).as_mut().and_then(|given| {
      let times = &mut given.times;
      let (hour, minute) = match lane {
        Lane::Hours => (number, times.minute_in(number)?),
        Lane::Minutes => (times.chosen.hour(), number),
      };
      // One press can take an hour and a minute, before the list is drawn again.
      times.chosen = times
        .is_to_come(hour, minute)
        .then(|| Time::constant(hour, minute, 0, 0))?;
      Some(given.clone())
    });
    let Some(Given { times, on_choose }) = given else {
      return false;
    };
    set(&self.side(lane).at, None);
    on_choose(times.chosen);
    true
  }

  fn is_pointed_at(&self, lane: Lane, number: i8) {
    if lock(&self.0.pointed_at).replace((lane, number)) != Some((lane, number)) {
      lock(&self.0.untaken).take_if(|untaken| !untaken.is_meant);
      set(&self.side(lane).at, Some(number));
      self.goes_to(lane);
    }
  }

  /// `view` is told where it is about to become another one, for `scroll` knows only what was laid out.
  fn brings_into_view(&self, times: Times, lane: Lane, number: i8, view: Option<f32>) {
    let scroll = &self.side(lane).scroll;
    let (y, view) = (scroll.scroll_target().1, view.unwrap_or(scroll.viewport_height()));
    let top = place_of(times, lane, number);
    let to = y.max(top + height::ROW + AROUND - view).min(top - AROUND);
    if to != y {
      scroll.set_scroll_pending(0.0, to);
    }
  }
}

fn place_of(times: Times, lane: Lane, number: i8) -> f32 {
  let numbers = times.numbers(lane);
  let at = numbers.iter().position(|other| *other == number).unwrap_or(0);
  AROUND + at as f32 * STEP
}

/// `on_choose` is made once, in `create`.
pub fn time_list(list: &TimeList, id: &str, times: Times, on_choose: &Arc<dyn Fn(Time) + Send + Sync>) -> Menu {
  *lock(&list.0.given) = Some(Given {
    times,
    on_choose: on_choose.clone(),
  });
  let (hears, id) = (list.clone(), Arc::from(id));
  let drawn = Drawn {
    list: list.clone(),
    id: Arc::clone(&id),
    times,
    height: 0.0,
  };
  menu(list.handle())
    .id(id)
    .width(WIDTH)
    .highest(HIGHEST)
    .hears_first(move |event| hears.hears(event))
    .fills(move |height| {
      Element::component_keyed::<Both>(
        "both",
        Drawn {
          height,
          ..drawn.clone()
        },
      )
    })
}

#[derive(Clone, PartialEq)]
struct Drawn {
  list: TimeList,
  id: Arc<str>,
  times: Times,
  height: f32,
}

struct Both;

impl Component for Both {
  type Props = Drawn;

  fn create(ctx: &mut Ctx) -> Self {
    let Drawn {
      list, times, height, ..
    } = ctx.props::<Drawn>();
    list.opens(*times, *height);
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let drawn = ctx.props::<Drawn>().clone();
    let numbers = |lane| Numbers {
      lane,
      drawn: drawn.clone(),
    };
    Row::new()
      .width(ALL)
      .height(drawn.height)
      .align_items(Alignment::Stretch)
      .child(ctx.mount_keyed::<OneSide>("hours", numbers(Lane::Hours)))
      .child(Row::new().width(DIVIDER).background(Shade::Raised2).focusable(false))
      .child(ctx.mount_keyed::<OneSide>("minutes", numbers(Lane::Minutes)))
  }
}

#[derive(Clone, PartialEq)]
struct Numbers {
  lane: Lane,
  drawn: Drawn,
}

struct OneSide {
  height: Ref<f32>,
}

impl Component for OneSide {
  type Props = Numbers;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      height: Ref::new(ctx.props::<Numbers>().drawn.height),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Numbers { lane, drawn } = ctx.props::<Numbers>().clone();
    let Drawn {
      list,
      id,
      times,
      height,
    } = drawn;
    let side = list.side(lane);
    let lit = times.lit(lane, side.at.get()).filter(|_| side.own.focus_signal().get());
    if self.height.get() != height {
      self.height.set(height);
      let shown = lit.unwrap_or(times.chosen(lane));
      list.brings_into_view(times, lane, shown, Some(height));
    }
    let (name, one) = match lane {
      Lane::Hours => ("time_list.hours", "hour"),
      Lane::Minutes => ("time_list.minutes", "minute"),
    };
    let numbers = times.numbers(lane).into_iter().map(|number| {
      let shown = Shown {
        list: list.clone(),
        lane,
        number,
        id: format!("{id}-{one}-{number}").into(),
        is_lit: lit == Some(number),
        is_chosen: times.chosen(lane) == number,
        can_be: times.can_be(lane, number),
      };
      ctx.mount_keyed::<Number>(&number.to_string(), shown)
    });
    let numbers: Vec<Element> = numbers.collect();
    let numbers = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .padding(AROUND)
      .with_children(numbers);
    let turned = list.clone();
    let numbers = ScrollVertical::new(numbers)
      .with_scroll_state(side.scroll.clone())
      .scrollbar(in_the_margin(&ctx.theme().scrollbar()))
      .middle_button_autoscroll(true)
      .on_scroll(move |_: ScrollEvent| turned.0.is_at_rest.store(false, Ordering::Relaxed))
      .width(ALL)
      .height(height);
    let mut whole = Column::new()
      .id(format!("{id}-{one}s"))
      .ref_element(side.own.clone())
      .tab_index(0)
      .describe("a11y_role", "listbox")
      .describe("a11y_name", Words::of(ctx).t(name))
      .flex_full(1.0, 1.0, Some(0.0))
      .child(numbers);
    if let Some(lit) = lit {
      whole = whole.describe("a11y_activedescendant", written(lane, lit));
    }
    whole
  }
}

fn in_the_margin(bar: &ScrollBarStyle) -> ScrollBarStyle {
  ScrollBarStyle {
    width: bar.width - 2.0 * bar.thumb_inset,
    thumb_inset: 0.0,
    edge_inset: Some(0.0),
    end_inset: Some(AROUND + bar.padding),
    ..bar.clone()
  }
}

#[derive(Clone, PartialEq)]
struct Shown {
  list: TimeList,
  lane: Lane,
  number: i8,
  id: Arc<str>,
  is_lit: bool,
  is_chosen: bool,
  can_be: bool,
}

struct Number;

impl Component for Number {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown {
      list,
      lane,
      number,
      id,
      is_lit,
      is_chosen,
      can_be,
    } = ctx.props::<Shown>().clone();
    let says = written(lane, number);
    let yes_or_no = |is| if is { "true" } else { "false" };
    let row = Row::new()
      .id(&*id)
      .describe("a11y_role", "option")
      .describe("a11y_name", &*says)
      .describe("a11y_selected", yes_or_no(is_chosen))
      .describe("a11y_disabled", yes_or_no(!can_be))
      .width(ALL)
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceBetween)
      .rounded(Radius::Md)
      .child(
        Text::new(&says)
          .variant(Type::Label)
          .color(Shade::Text)
          .nowrap()
          .opacity(if can_be { 1.0 } else { NOT_NOW }),
      )
      .with_children(is_chosen.then(|| icon("check").size(IconSize::Sm).color(Shade::Text)));
    if !can_be {
      return row;
    }
    let row = match is_lit {
      true => row.background(Shade::Raised2),
      false => row,
    };
    let (entered, moved) = (list.clone(), list.clone());
    let takes = move || list.takes(lane, number);
    row
      .cursor(CursorIcon::Pointer)
      .on_mouse_enter(move || {
        if !entered.0.is_at_rest.load(Ordering::Relaxed) {
          entered.is_pointed_at(lane, number);
        }
      })
      .on_mouse_move(move |_: MouseEvent| {
        moved.0.is_at_rest.store(false, Ordering::Relaxed);
        moved.is_pointed_at(lane, number);
      })
      .on_click(Keys::of(ctx).presses().once(&id, takes))
  }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
