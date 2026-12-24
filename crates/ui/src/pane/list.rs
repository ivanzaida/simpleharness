mod listed;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::node::Element;
use lurq::node::padding::Padding;
use lurq::ui::Length;

pub(crate) use self::listed::Listed;
use super::ALL;
use super::item::{Item, Room};
use crate::controls::scroll;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::show_more;
use crate::signals::set;
use crate::theme::{Space, height};

const FIRST: usize = 6;

const STEP: f32 = height::FIELD + Space::Xxs.px();

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked<K> {
  Chosen(K),
  Stop(K),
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

struct ListView<T: Item> {
  left: Signal<Option<Left>>,
  is_open: Ref<bool>,
  scroll: ScrollState,
  choice: Ref<Choice<T::Key>>,
  rows: ElementRef,
  has_pointer: Signal<bool>,
  order: Ref<Vec<T::Key>>,
  /// What the app has given last. The rows have one that stays the same, or each would render with the list.
  tells: Ref<OnPress<T::Key>>,
  on_press: OnPress<T::Key>,
}

impl<T: Item> ListView<T> {
  /// In the place of a row that moved away the next press would meet the "Stop" of another one, and a row that is folded away
  /// takes the focus with it.
  fn in_their_places(&self, items: Arc<[T]>) -> Arc<[T]> {
    let before = self.order.get();
    if !T::CAN_BE_STOPPED || items.iter().map(Item::key).eq(before.iter().cloned()) {
      return items;
    }
    let shown = match self.is_in_use() {
      true => {
        let place = |item: &T| before.iter().position(|key| *key == item.key());
        let mut kept = items.to_vec();
        kept.sort_by_cached_key(|item| place(item).unwrap_or(before.len()));
        kept.into()
      }
      false => items,
    };
    self.order.set(shown.iter().map(Item::key).collect());
    shown
  }

  /// A focus that came with a press of the mouse does not count: it stays on the chosen row for as long as one reads.
  fn is_in_use(&self) -> bool {
    self.has_pointer.get() || self.rows.focus_visible_within()
  }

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
    let left = ctx.signal(None);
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
    Self {
      left,
      is_open,
      scroll: ScrollState::new(),
      choice: ctx.create_ref(Choice {
        number: 0,
        of: None,
        was_scrolled_to: false,
      }),
      rows: ElementRef::new(),
      has_pointer: Signal::new(false),
      order: ctx.create_ref(Vec::new()),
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
    let chosen = list.chosen.as_ref();
    let items = self.in_their_places(list.items);
    let at = chosen.and_then(|chosen| items.iter().position(|item| item.key() == *chosen));
    let hidden = match list.is_whole {
      true => 0,
      false => items.len().saturating_sub(FIRST),
    };
    let choice = self.number_of(chosen);
    let is_open = hidden > 0 && self.is_open(choice, at);
    self.is_open.set(is_open);
    self.come_to(at);
    let shown = match hidden == 0 || is_open {
      true => &items[..],
      false => &items[..FIRST],
    };
    let rows = shown.iter().map(|item| Listed {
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
    });
    let more = (hidden > 0).then(|| {
      let (left, keys, id) = (self.left.clone(), Keys::of(ctx), format!("more-{}", list.id));
      let more = show_more(&Words::of(ctx), &id.clone(), (!is_open).then_some(hidden), move || {
        let next = match is_open {
          true => Left::Folded { choice },
          false => Left::Open,
        };
        if keys.presses().hears(&id) {
          left.set(Some(next));
        }
      });
      // Without a key it is another one after the rows that came before it, and the focus is gone.
      Column::new()
        .key("more")
        .height(height::FIELD)
        .justify(Justify::Center)
        .child(more)
    });
    let has_pointer = |is_there| {
      let has_pointer = self.has_pointer.clone();
      move || set(&has_pointer, is_there)
    };
    let rows = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .padding(Padding::horizontal(Space::Sm).bottom(Space::Sm))
      .describe("a11y_role", "list")
      .describe("a11y_name", list.label)
      .ref_element(self.rows.clone())
      .on_mouse_enter(has_pointer(true))
      .on_mouse_leave(has_pointer(false))
      .with_children(rows)
      .with_children(more);
    scroll(rows).max_height(Length::Fill).scroll_state(self.scroll.clone())
  }
}
