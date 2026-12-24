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
use crate::controls::quiet;
use crate::i18n::Words;
use crate::pane::item::{Counts, Item, Room, Runs};
use crate::pane::whole;
use crate::rows::{Entry, row};
use crate::step::State;

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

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
        move |_| on_press(Picked::Chosen(key.clone()))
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
    if let Some(runs) = says.runs {
      entry = self.runs(ctx, &words, entry, runs);
      if listed.room == Room::Pane && matches!(runs.state, State::Running { .. }) {
        let stop = quiet(&words.t("common.stop"))
          .size(ButtonSize::Sm)
          .id(format!("stop-{id}"));
        let on_press = listed.on_press.clone();
        entry = entry.control(match runs.is_stopping {
          true => stop.loading(true),
          false => stop.on_click(move |_| on_press(Picked::Stop(key.clone()))),
        });
      }
    }
    match says.whole {
      Some(all) => whole(ctx, &all, says.is_code, entry),
      None => entry.into(),
    }
  }
}

impl<T> Line<T> {
  fn runs(&self, ctx: &mut Ctx, words: &Words, entry: Entry, runs: Runs) -> Entry {
    match runs.state {
      State::Running { .. } if runs.has_left_programs => entry.running(true).note(&*words.t("pane.programs_still_run")),
      State::Running { since } => {
        let past = self.counts(ctx, since, runs.counts);
        entry.running(true).note(&*words.took(past))
      }
      State::Failed { .. } => entry.trouble(&*words.t("pane.failed")),
      State::Stopped { .. } => entry.note(&*words.t("pane.stopped")),
      State::Done { after: Some(after) } => entry.note(&*words.took(after)),
      State::Done { after: None } => entry,
    }
  }

  fn counts(&self, ctx: &mut Ctx, since: u64, counts: Counts) -> u64 {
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
    past - past % unit(past)
  }
}
