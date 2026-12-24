use std::convert::Infallible;
use std::marker::PhantomData;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, StreamEmitter};
use lurq::node::Element;
use lurq::ui::ButtonSize;

use super::Picked;
use crate::clock::Clock;
use crate::controls::{quiet, tip};
use crate::pane::item::{Counts, Item, Room, Runs};
use crate::rows::{Entry, row};
use crate::step::State;
use crate::words;

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

/// A path of 250 letters then takes three lines.
pub(crate) const TIP: f32 = 480.0;

#[derive(Clone)]
pub struct Listed<T: Item> {
  pub item: T,
  pub id: Arc<str>,
  pub room: Room,
  pub is_chosen: bool,
  pub on_press: Arc<dyn Fn(Picked<T::Key>) + Send + Sync>,
}

impl<T: Item> PartialEq for Listed<T> {
  fn eq(&self, other: &Self) -> bool {
    (&self.item, &self.id, self.room, self.is_chosen) == (&other.item, &other.id, other.room, other.is_chosen)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl<T: Item> From<Listed<T>> for Element {
  fn from(listed: Listed<T>) -> Self {
    Element::component_keyed::<Line<T>>(listed.item.key().to_string(), listed)
  }
}

struct Line<T> {
  clock: Clock,
  of: PhantomData<fn() -> T>,
}

impl<T: Item> Component for Line<T> {
  type Props = Listed<T>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      of: PhantomData,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let listed = ctx.props::<Listed<T>>().clone();
    let (key, says) = (listed.item.key(), listed.item.says(listed.room));
    let id = format!("{}-{key}", listed.id);
    let mut entry = row(&says.name)
      .id(id.clone())
      .symbol(says.symbol)
      .lines(says.lines)
      .selected(listed.is_chosen)
      .on_click({
        let (key, on_press) = (key.clone(), listed.on_press.clone());
        move |_| on_press(Picked::Chosen(key.clone()))
      });
    if says.is_code {
      entry = entry.code();
    }
    if !says.detail.is_empty() {
      entry = entry.detail(says.detail);
    }
    if listed.room == Room::Pane {
      entry = entry.tall();
    }
    if let Some(runs) = says.runs {
      entry = self.runs(ctx, entry, runs);
      if listed.room == Room::Pane && matches!(runs.state, State::Running { .. }) {
        let stop = quiet("Stop").size(ButtonSize::Sm).id(format!("stop-{id}"));
        let on_press = listed.on_press.clone();
        entry = entry.control(match runs.is_stopping {
          true => stop.loading(true),
          false => stop.on_click(move |_| on_press(Picked::Stop(key.clone()))),
        });
      }
    }
    match says.tip {
      Some(whole) => tip(&whole).max_width(TIP).mount(ctx, entry),
      None => entry.into(),
    }
  }
}

impl<T> Line<T> {
  fn runs(&self, ctx: &mut Ctx, entry: Entry, runs: Runs) -> Entry {
    match runs.state {
      State::Running { .. } if runs.has_left_programs => entry.running(true).note("Programs still run"),
      State::Running { since } => entry.running(true).note(self.counts(ctx, since, runs.counts)),
      State::Failed { .. } => entry.trouble("Failed"),
      State::Stopped { .. } => entry.note("Stopped"),
      State::Done { after: Some(after) } => entry.note(words::took(after)),
      State::Done { after: None } => entry,
    }
  }

  fn counts(&self, ctx: &mut Ctx, since: u64, counts: Counts) -> String {
    let unit = move |past: u64| match counts {
      Counts::Minutes if past >= MINUTE => MINUTE,
      _ => SECOND,
    };
    let clock = self.clock.clone();
    ctx.stream(since, move |since, told: StreamEmitter<u64, Infallible>| {
      let clock = clock.clone();
      async move {
        loop {
          let past = clock.now().saturating_sub(since);
          let unit = unit(past);
          clock.after(Duration::from_millis(unit - past % unit)).await;
          told.emit(clock.now());
        }
      }
    });
    let past = self.clock.now().saturating_sub(since);
    words::took(past - past % unit(past))
  }
}
