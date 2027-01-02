mod listed;
mod places;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::node::padding::Padding;
use lurq::node::{Element, FocusGroup};

pub(crate) use self::listed::Listed;
pub(crate) use self::places::Places;
use super::ALL;
use super::item::{Item, Room};
use crate::controls::{Beside, scroll};
use crate::i18n::Words;
use crate::kept::Kept;
use crate::keys::Keys;
use crate::motion::{HoldsStill, unfolds};
use crate::rows::show_more;
use crate::signals::set;
use crate::theme::{Space, height};

const FIRST: usize = 6;

const STEP: f32 = height::FIELD + Space::Xxs.px();

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked<K> {
  Chosen(K),
  Stop(K),
  GoOn(K),
}

type OnPress<K> = Arc<dyn Fn(Picked<K>) + Send + Sync>;

/// It is as high as its rows, and scrolls where it has less room.
#[derive(Clone)]
pub struct List<T: Item> {
  pub id: Arc<str>,
  pub label: Arc<str>,
  pub items: Arc<[T]>,
  pub chosen: Option<T::Key>,
  pub is_whole: bool,
  pub on_press: OnPress<T::Key>,
}

impl<T: Item> PartialEq for List<T> {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.chosen, self.is_whole) == (&other.id, &other.label, &other.chosen, other.is_whole)
      && (Arc::ptr_eq(&self.items, &other.items) || self.items == other.items)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl<T: Item> From<List<T>> for Element {
  fn from(list: List<T>) -> Self {
    list.stops(true, Arc::default())
  }
}

pub type WhyNotStopped<K> = Arc<[(K, Arc<str>)]>;

impl<T: Item> List<T> {
  pub fn stops(self, can_be_stopped: bool, refused: WhyNotStopped<T::Key>) -> Element {
    let id = self.id.clone();
    let shown = Shown {
      list: self,
      can_be_stopped,
      refused,
    };
    Element::component_keyed::<ListView<T>>(id, shown)
  }
}

#[derive(Clone, PartialEq)]
struct Shown<T: Item> {
  list: List<T>,
  can_be_stopped: bool,
  refused: WhyNotStopped<T::Key>,
}

#[derive(Clone, PartialEq)]
enum Left {
  Open,
  /// Only until another one is chosen, for that can be hidden. If this one is chosen after it, that is a new choice.
  Folded {
    choice: u64,
  },
}

struct Choice<K> {
  number: u64,
  of: Option<K>,
  was_scrolled_to: bool,
}

#[derive(Clone)]
struct Stood<K> {
  left: Signal<Option<Left>>,
  scroll: ScrollState,
  choice: Ref<Choice<K>>,
}

impl<K> Default for Stood<K> {
  fn default() -> Self {
    Self {
      left: Signal::new(None),
      scroll: ScrollState::new(),
      choice: Ref::new(Choice {
        number: 0,
        of: None,
        was_scrolled_to: false,
      }),
    }
  }
}

struct ListView<T: Item> {
  beside: Beside,
  left: Signal<Option<Left>>,
  is_open: Ref<bool>,
  scroll: ScrollState,
  choice: Ref<Choice<T::Key>>,
  places: Places<T::Key>,
  folds: ElementRef,
  behind: ElementRef,
  holds: HoldsStill,
  /// Whether it is open, and whether somebody has pressed for that. What a choice opens is scrolled to, and is there at once.
  turned: Ref<(bool, bool)>,
  was_pressed: Ref<bool>,
  /// What the app has given last. The rows have one that stays the same, or each would render with the list.
  tells: Ref<OnPress<T::Key>>,
  on_press: OnPress<T::Key>,
}

impl<T: Item> ListView<T> {
  fn number_of(&self, chosen: Option<&T::Key>) -> u64 {
    self.choice.update(|choice| {
      if choice.of.as_ref() != chosen {
        *choice = Choice {
          number: choice.number + 1,
          of: chosen.cloned(),
          was_scrolled_to: false,
        };
      }
    });
    self.choice.with(|choice| choice.number)
  }

  fn is_open(&self, number: u64, at: Option<usize>) -> bool {
    self.left.with(|left| match left {
      Some(Left::Open) => true,
      Some(Left::Folded { choice }) if *choice == number => false,
      _ => at.is_some_and(|at| at >= FIRST),
    })
  }

  fn come_to(&self, at: Option<usize>) {
    let Some(at) = at.filter(|_| !self.choice.with(|choice| choice.was_scrolled_to)) else {
      return;
    };
    self.choice.update(|choice| choice.was_scrolled_to = true);
    let top = at as f32 * STEP;
    let (from, room) = (self.scroll.scroll_y(), self.scroll.viewport_height());
    if top < from || top + height::FIELD > from + room {
      // One sees that there are others above it.
      self.scroll.set_scroll_pending(0.0, top - STEP);
    }
  }
}

impl<T: Item> Component for ListView<T> {
  type Props = Shown<T>;

  fn create(ctx: &mut Ctx) -> Self {
    let kept = Kept::of(ctx);
    let Stood { left, scroll, choice } = kept.get(&ctx.props::<Shown<T>>().list.id, Stood::<T::Key>::default);
    let is_open = ctx.create_ref(false);
    let tells = ctx.create_ref(ctx.props::<Shown<T>>().list.on_press.clone());
    let on_press = {
      let (left, is_open, tells) = (left.clone(), is_open.clone(), tells.clone());
      Arc::new(move |picked: Picked<T::Key>| {
        // One that was open only for what was chosen would fold under the pointer.
        if matches!(picked, Picked::Chosen(_)) && is_open.get() {
          set(&left, Some(Left::Open));
        }
        let tells = tells.get();
        tells(picked);
      })
    };
    let beside = Beside::provide(ctx);
    let holds = HoldsStill::in_scroll(ctx, &scroll, beside.frame());
    Self {
      beside,
      left,
      is_open,
      folds: ElementRef::new(),
      behind: ElementRef::new(),
      holds,
      turned: Ref::new((false, false)),
      was_pressed: Ref::new(false),
      scroll,
      choice,
      places: Places::new(),
      tells,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown {
      list,
      can_be_stopped,
      refused,
    } = ctx.props::<Shown<T>>().clone();
    self.tells.set(list.on_press);
    self.holds.is_followed();
    let chosen = list.chosen.as_ref();
    let items = self.places.hold(list.items);
    let at = chosen.and_then(|chosen| items.iter().position(|item| item.key() == *chosen));
    let hidden = match list.is_whole {
      true => 0,
      false => items.len().saturating_sub(FIRST),
    };
    let choice = self.number_of(chosen);
    let is_open = hidden > 0 && self.is_open(choice, at);
    self.is_open.set(is_open);
    self.come_to(at);
    let was_pressed = self.was_pressed.get();
    self.was_pressed.set(false);
    if self.turned.get().0 != is_open {
      self.turned.set((is_open, was_pressed));
    }
    let row = |item: &T| Listed {
      item: item.clone(),
      id: list.id.clone(),
      room: Room::Pane,
      is_chosen: Some(&item.key()) == chosen,
      can_be_stopped,
      refused: refused
        .iter()
        .find(|(key, _)| *key == item.key())
        .map(|(_, why)| why.clone()),
      on_press: self.on_press.clone(),
    };
    let (first, rest) = items.split_at(items.len() - hidden);
    let spaced = |rows: &[T]| {
      let rows = rows.iter().map(row).collect::<Vec<_>>();
      Column::new().width(ALL).spacing(Space::Xxs).with_children(rows)
    };
    let rows = unfolds(
      "rows",
      is_open.then(|| spaced(rest).ref_element(self.behind.clone()).into()),
    )
    .below(vec![spaced(first).into()])
    .above(Space::Xxs.px())
    .moves(self.turned.get().1);
    let more = (hidden > 0).then(|| {
      let (left, id) = (self.left.clone(), format!("more-{}", list.id));
      let control = Keys::of(ctx).presses().control(&id);
      let (holds, was_pressed) = (self.holds.clone(), self.was_pressed.clone());
      let (folds, behind) = (self.folds.clone(), self.behind.clone());
      let more = show_more(&Words::of(ctx), &id, (!is_open).then_some(hidden), move || {
        let next = match is_open {
          true => Left::Folded { choice },
          false => Left::Open,
        };
        if control.hears() {
          match is_open {
            true => holds.folds(&folds),
            false => holds.opens(&folds, &behind),
          }
          was_pressed.set(true);
          left.set(Some(next));
        }
      });
      // Without a key it is another one after the rows that came before it, and the focus is gone.
      Column::new()
        .key("more")
        .ref_element(self.folds.clone())
        .height(height::FIELD)
        .justify(Justify::Center)
        .child(more)
    });
    let rows = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .padding(Padding::horizontal(Space::Sm).bottom(Space::Sm))
      .focus_group(FocusGroup::vertical())
      .describe("a11y_role", "list")
      .describe("a11y_name", list.label)
      .child(rows)
      .with_children(more);
    let rows = Column::new()
      .width(ALL)
      .ref_element(self.beside.content().clone())
      .child(self.places.watches(rows));
    let rows = scroll(rows)
      .max_height(ALL)
      .scroll_state(self.scroll.clone())
      .bar_in(ctx, Space::Sm);
    Column::new()
      .width(ALL)
      .max_height(ALL)
      .ref_element(self.beside.frame())
      .child(rows)
  }
}
