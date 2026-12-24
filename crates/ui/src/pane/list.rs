mod listed;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Ref, Signal};
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::node::Element;
use lurq::node::padding::Padding;
use lurq::ui::Length;

pub(crate) use self::listed::{Listed, TIP};
use super::ALL;
use super::item::{Item, Room};
use crate::controls::scroll;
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
  /// The ids of the rows begin with it, `helper-12` and `stop-helper-12`.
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
    Element::component_keyed::<ListView<T>>(list.id.clone(), list)
  }
}

#[derive(Clone, PartialEq)]
enum Left<K> {
  Open,
  /// It stays so only while this one is chosen, for the next one can be hidden.
  Folded(Option<K>),
}

struct ListView<T: Item> {
  left: Signal<Option<Left<T::Key>>>,
  is_open: Ref<bool>,
  scroll: ScrollState,
  scrolled_to: Ref<Option<T::Key>>,
  /// What the app has given last. The rows have one that stays the same, or each would render with the list.
  tells: Ref<OnPress<T::Key>>,
  on_press: OnPress<T::Key>,
}

impl<T: Item> ListView<T> {
  fn is_open(&self, chosen: Option<&T::Key>, at: Option<usize>) -> bool {
    self.left.with(|left| match left {
      Some(Left::Open) => true,
      Some(Left::Folded(with)) if with.as_ref() == chosen => false,
      _ => at.is_some_and(|at| at >= FIRST),
    })
  }

  fn come_to(&self, chosen: Option<&T::Key>, at: Option<usize>) {
    let Some(at) = at.filter(|_| self.scrolled_to.with(|before| before.as_ref() != chosen)) else {
      return;
    };
    self.scrolled_to.set(chosen.cloned());
    let top = at as f32 * STEP;
    let (from, room) = (self.scroll.scroll_y(), self.scroll.viewport_height());
    if top < from || top + height::FIELD > from + room {
      // One sees that there are others above it.
      self.scroll.set_scroll_pending(0.0, top - STEP);
    }
  }
}

impl<T: Item> Component for ListView<T> {
  type Props = List<T>;

  fn create(ctx: &mut Ctx) -> Self {
    let left = ctx.signal(None);
    let is_open = ctx.create_ref(false);
    let tells = ctx.create_ref(ctx.props::<List<T>>().on_press.clone());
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
      scrolled_to: ctx.create_ref(None),
      tells,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let list = ctx.props::<List<T>>().clone();
    self.tells.set(list.on_press);
    let chosen = list.chosen.as_ref();
    let at = chosen.and_then(|chosen| list.items.iter().position(|item| item.key() == *chosen));
    let hidden = match list.is_whole {
      true => 0,
      false => list.items.len().saturating_sub(FIRST),
    };
    let is_open = hidden > 0 && self.is_open(chosen, at);
    self.is_open.set(is_open);
    self.come_to(chosen, at);
    let shown = match hidden == 0 || is_open {
      true => &list.items[..],
      false => &list.items[..FIRST],
    };
    let rows = shown.iter().map(|item| Listed {
      item: item.clone(),
      id: list.id.clone(),
      room: Room::Pane,
      is_chosen: Some(&item.key()) == chosen,
      on_press: self.on_press.clone(),
    });
    let more = (hidden > 0).then(|| {
      let (left, chosen) = (self.left.clone(), list.chosen.clone());
      let more = show_more(&format!("more-{}", list.id), (!is_open).then_some(hidden), move || {
        let next = match is_open {
          true => Left::Folded(chosen.clone()),
          false => Left::Open,
        };
        left.set(Some(next));
      });
      // Without a key it is another one after the rows that came before it, and the focus is gone.
      Column::new()
        .key("more")
        .height(height::FIELD)
        .justify(Justify::Center)
        .child(more)
    });
    let rows = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .padding(Padding::horizontal(Space::Sm).bottom(Space::Sm))
      .describe("a11y_role", "list")
      .describe("a11y_name", list.label)
      .with_children(rows)
      .with_children(more);
    scroll(rows).max_height(Length::Fill).scroll_state(self.scroll.clone())
  }
}
