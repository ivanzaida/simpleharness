use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};
use lurq::node::{Element, FocusGroup};
use simpleharness_link::changes::Lines;

use super::{ALL, FIRST, OnPress, Press};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::{Helper, Item, Listed, Picked, Places, Room, Task};
use crate::rows::{card, card_heading, folding};

#[derive(Clone)]
pub struct Changes {
  pub lines: Lines,
  pub on_press: OnPress,
}

impl PartialEq for Changes {
  fn eq(&self, other: &Self) -> bool {
    self.lines == other.lines && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Changes> for Element {
  fn from(card: Changes) -> Self {
    Element::component_keyed::<ChangesCard>("changes", card)
  }
}

struct ChangesCard {
  heading: ElementRef,
}

impl Component for ChangesCard {
  type Props = Changes;

  fn create(_: &mut Ctx) -> Self {
    Self {
      heading: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Changes { lines, on_press } = ctx.props::<Changes>().clone();
    let (heading, at) = (card_heading(&Words::of(ctx).t("common.changes")), self.heading.clone());
    let opens = Keys::of(ctx)
      .presses()
      .once("changes", move || on_press(Press::Changes, &at));
    let heading = heading.id("changes").lines(Some(lines)).opens();
    card().child(heading.ref_element(self.heading.clone()).on_click(opens))
  }
}

#[derive(Clone)]
pub struct Helpers {
  /// In this order, unless the pointer or the focus is in them.
  pub helpers: Arc<[Helper]>,
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

impl PartialEq for Helpers {
  fn eq(&self, other: &Self) -> bool {
    self.helpers == other.helpers
      && self.is_open.id() == other.is_open.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Helpers> for Element {
  fn from(card: Helpers) -> Self {
    Element::component_keyed::<HelpersCard>("helpers", card)
  }
}

struct HelpersCard {
  picks: Picks,
}

impl Component for HelpersCard {
  type Props = Helpers;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      picks: Picks::new(ctx.props::<Helpers>().on_press.clone(), Press::Helper),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let card = ctx.props::<Helpers>().clone();
    let words = Words::of(ctx);
    let heading = (&*words.t("common.helpers"), "helpers", Press::Helpers);
    self
      .picks
      .card(ctx, heading, "helper", card.helpers, &card.is_open, card.on_press)
  }
}

#[derive(Clone)]
pub struct Tasks {
  pub tasks: Arc<[Task]>,
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

impl PartialEq for Tasks {
  fn eq(&self, other: &Self) -> bool {
    self.tasks == other.tasks && self.is_open.id() == other.is_open.id() && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Tasks> for Element {
  fn from(card: Tasks) -> Self {
    Element::component_keyed::<TasksCard>("tasks", card)
  }
}

struct TasksCard {
  picks: Picks,
}

impl Component for TasksCard {
  type Props = Tasks;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      picks: Picks::new(ctx.props::<Tasks>().on_press.clone(), Press::Task),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let card = ctx.props::<Tasks>().clone();
    let words = Words::of(ctx);
    let heading = (&*words.t("details.tasks"), "tasks", Press::Tasks);
    self
      .picks
      .card(ctx, heading, "task", card.tasks, &card.is_open, card.on_press)
  }
}

struct Picks {
  heading: ElementRef,
  rows: Arc<Rows>,
  tells: Ref<OnPress>,
  /// Always the same one, or each row would render with its card.
  on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync>,
  places: Places<u32>,
}

impl Picks {
  fn new(on_press: OnPress, says: fn(u32) -> Press) -> Self {
    let (rows, tells) = (Arc::<Rows>::default(), Ref::new(on_press));
    let on_press = {
      let (rows, tells) = (rows.clone(), tells.clone());
      Arc::new(move |picked| {
        let (Picked::Chosen(number) | Picked::Stop(number) | Picked::GoOn(number)) = picked;
        let (row, tells) = (row_of(&rows, number), tells.get());
        tells(says(number), &row);
      })
    };
    Self {
      heading: ElementRef::new(),
      rows,
      tells,
      on_press,
      places: Places::new(),
    }
  }

  fn card<T: Item<Key = u32>>(
    &self,
    ctx: &mut Ctx,
    (title, id, opens): (&str, &str, Press),
    each: &str,
    items: Arc<[T]>,
    is_open: &Signal<bool>,
    on_press: OnPress,
  ) -> Column {
    self.tells.set(on_press.clone());
    let items = self.places.hold(items);
    lock(&self.rows).retain(|number, _| items.iter().any(|item| item.key() == *number));
    let rows = items.iter().map(|item| {
      let row = Listed {
        item: item.clone(),
        id: each.into(),
        room: Room::Card,
        is_chosen: false,
        can_be_stopped: false,
        refused: None,
        on_press: self.on_press.clone(),
      };
      Column::new()
        .key(item.key().to_string())
        .width(ALL)
        .ref_element(row_of(&self.rows, item.key()))
        .child(row)
        .into()
    });
    let rows = rows.collect();
    let at = self.heading.clone();
    let opens = Keys::of(ctx).presses().once(id, move || on_press(opens.clone(), &at));
    let heading = card_heading(title)
      .id(id)
      .ref_element(self.heading.clone())
      .opens()
      .on_click(opens);
    let rows = folding(ctx, &format!("more-{id}"), is_open, FIRST, rows);
    let rows = rows.focus_group(FocusGroup::vertical());
    card().child(heading).child(self.places.watches(rows))
  }
}

type Rows = Mutex<HashMap<u32, ElementRef>>;

fn row_of(rows: &Rows, number: u32) -> ElementRef {
  lock(rows).entry(number).or_default().clone()
}

fn lock(rows: &Rows) -> MutexGuard<'_, HashMap<u32, ElementRef>> {
  rows.lock().unwrap_or_else(PoisonError::into_inner)
}
