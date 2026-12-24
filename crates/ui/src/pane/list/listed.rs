use std::convert::Infallible;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::components::{Column, Text};
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::node::padding::Padding;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use super::Picked;
use crate::accounts::Becomes;
use crate::clock::Clock;
use crate::controls::quiet;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::ALL;
use crate::pane::item::{Counts, Item, Room, Runs};
use crate::rows::{Entry, noted, row};
use crate::step::State;
use crate::theme::{Shade, Space, Type};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

#[derive(Clone)]
pub struct Listed<T: Item> {
  pub item: T,
  pub id: Arc<str>,
  pub room: Room,
  pub is_chosen: bool,
  pub can_be_stopped: bool,
  pub refused: Option<Arc<str>>,
  pub on_press: Arc<dyn Fn(Picked<T::Key>) + Send + Sync>,
}

impl<T: Item> PartialEq for Listed<T> {
  fn eq(&self, other: &Self) -> bool {
    (&self.item, &self.id, self.room, self.is_chosen) == (&other.item, &other.id, other.room, other.is_chosen)
      && (self.can_be_stopped, &self.refused) == (other.can_be_stopped, &other.refused)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl<T: Item> From<Listed<T>> for Element {
  fn from(listed: Listed<T>) -> Self {
    Element::component_keyed::<Line<T>>(listed.item.key().to_string(), listed)
  }
}

struct Line<T> {
  keys: Keys,
  row: ElementRef,
  stop: Becomes<()>,
  of: PhantomData<fn() -> T>,
}

impl<T: Item> Component for Line<T> {
  type Props = Listed<T>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keys: Keys::of(ctx),
      row: ElementRef::new(),
      stop: Becomes::new(),
      of: PhantomData,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let listed = ctx.props::<Listed<T>>().clone();
    let words = Words::of(ctx);
    let (key, says) = (listed.item.key(), listed.item.says(listed.room, &words));
    let id = format!("{}-{key}", listed.id);
    let mut entry = row(&says.name)
      .id(id.clone())
      .symbol(says.symbol)
      .lines(says.lines)
      .selected(listed.is_chosen)
      .on_click({
        let (key, on_press) = (key.clone(), listed.on_press.clone());
        let presses = self.keys.presses();
        presses.once(&id, move || on_press(Picked::Chosen(key.clone())))
      });
    if says.is_code {
      entry = entry.code();
    }
    if !says.detail.is_empty() {
      entry = entry.detail(says.detail);
    }
    if listed.room == Room::Pane {
      entry = entry.in_pane();
    }
    let mut has_stop = false;
    if let Some(runs) = says.runs {
      entry = running(&words, entry, runs);
      if listed.room == Room::Pane && matches!(runs.state, State::Running { .. }) {
        let can_be_pressed = listed.can_be_stopped || runs.is_stopping;
        let stop = quiet(&words.t("common.stop"))
          .size(ButtonSize::Sm)
          .id(format!("stop-{id}"))
          .ref_element(self.stop.at.clone())
          .disabled(!can_be_pressed);
        let (on_press, presses) = (listed.on_press.clone(), self.keys.presses());
        let stops = presses.once(&format!("stop-{id}"), move || on_press(Picked::Stop(key.clone())));
        entry = entry.control(match runs.is_stopping {
          true => stop.loading(true),
          false => stop.on_click(stops),
        });
        has_stop = can_be_pressed;
      }
    }
    self.stop.hands_on_the_focus(ctx, has_stop.then_some(()), &self.row);
    if let Some(all) = says.whole {
      entry = entry.whole(all);
    }
    Column::new()
      .width(ALL)
      .ref_element(self.row.clone())
      .child(entry)
      .with_children(listed.refused.as_deref().map(refusal))
  }
}

fn refusal(why: &str) -> Column {
  let names_begin = 2.0 * Space::Sm.px() + Space::Lg.px();
  Column::new()
    .width(ALL)
    .padding(Padding::new().left(names_begin).right(Space::Sm).bottom(Space::Xs))
    .describe("a11y_role", "alert")
    .child(
      Text::new(&written_out(why))
        .variant(Type::Label.wrapped())
        .color(Shade::Attention),
    )
}

fn running(words: &Words, entry: Entry, runs: Runs) -> Entry {
  match runs.state {
    State::Running { .. } if runs.has_left_programs => entry.running(true).note(&*words.t("pane.programs_still_run")),
    State::Running { since } => {
      let past = Past {
        since,
        counts: runs.counts,
      };
      entry.running(true).note_drawn(Element::component::<Counting>(past))
    }
    State::Failed { .. } => entry.trouble(&*words.t("pane.failed")),
    State::Stopped { .. } => entry.note(&*words.t("pane.stopped")),
    State::Done { after: Some(after) } => entry.note(&*words.took(after)),
    State::Done { after: None } => entry,
  }
}

#[derive(Clone, Copy, PartialEq)]
struct Past {
  since: u64,
  counts: Counts,
}

impl Past {
  fn unit(&self, past: u64) -> u64 {
    match self.counts {
      Counts::Minutes if past >= MINUTE => MINUTE,
      _ => SECOND,
    }
  }
}

/// By itself, because it renders with each second.
struct Counting {
  clock: Clock,
}

impl Component for Counting {
  type Props = Past;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let counted = *ctx.props::<Past>();
    let clock = self.clock.clone();
    ctx.stream(counted, move |counted, told: StreamEmitter<u64, Infallible>| {
      let clock = clock.clone();
      async move {
        loop {
          let past = clock.now().saturating_sub(counted.since);
          let unit = counted.unit(past);
          clock.after(Duration::from_millis(unit - past % unit)).await;
          told.emit(clock.now());
        }
      }
    });
    let past = self.clock.now().saturating_sub(counted.since);
    let took = Words::of(ctx).took(past - past % counted.unit(past));
    noted(&took, Type::Label, Shade::Soft)
  }
}
