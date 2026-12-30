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
use lurq::ui::{ButtonPart, ButtonSize, Styled};
use simpleharness_link::visible::written_out;

use super::Picked;
use crate::accounts::Becomes;
use crate::clock::Clock;
use crate::controls::quiet;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::ALL;
use crate::pane::item::{Button, Item, Note, Room, Runs};
use crate::rows::{Entry, noted, row};
use crate::sight::InPlace;
use crate::theme::{Shade, Space, Type};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
/// A person has named the account in it.
const WIDEST_BUTTON: f32 = 180.0;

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
  in_place: InPlace,
  button_in_place: InPlace,
  stop: Becomes<()>,
  go_on: Becomes<()>,
  of: PhantomData<fn() -> T>,
}

impl<T: Item> Component for Line<T> {
  type Props = Listed<T>;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, clock) = (ElementRef::new(), Clock::of(ctx));
    let (in_place, button_in_place) = (InPlace::new(clock.clone()), InPlace::new(clock));
    InPlace::follow(ctx, &row, [&in_place, &button_in_place]);
    Self {
      keys: Keys::of(ctx),
      row,
      in_place,
      button_in_place,
      stop: Becomes::new(),
      go_on: Becomes::new(),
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
      .in_place(&self.in_place)
      .on_click({
        let (key, on_press) = (key.clone(), listed.on_press.clone());
        let presses = self.keys.presses();
        presses.once_in_place(&id, &self.in_place, move || on_press(Picked::Chosen(key.clone())))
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
    if let Some(read_as) = says.read_as {
      entry = entry.read_as(read_as);
    }
    let mut can_be_pressed = None;
    if let Some(Runs {
      spins,
      note,
      button,
      awaits_answer,
    }) = says.runs
    {
      entry = with_note(entry.running(spins), note);
      if let Some(button) = button {
        let is_free = listed.can_be_stopped || awaits_answer;
        let name = ("name", &*says.name);
        let account = says.goes_on_with.as_deref().map(written_out);
        let (named, label, read_as, picked) = match (button, &account) {
          (Button::Stop, _) => {
            let read_as = words.t_args("pane.of.stop", [name]);
            ("stop", words.t("common.stop"), read_as, Picked::Stop(key))
          }
          (Button::GoOn, None) => {
            let read_as = words.t_args("pane.of.go_on", [name]);
            ("go-on", words.t("pane.go_on"), read_as, Picked::GoOn(key))
          }
          (Button::GoOn, Some(account)) => {
            let account = ("account", &**account);
            let read_as = words.t_args("pane.of.go_on_with", [name, account]);
            (
              "go-on",
              words.t_args("pane.go_on_with", [account]),
              read_as,
              Picked::GoOn(key),
            )
          }
        };
        let own = format!("{named}-{id}");
        let shown = quiet(&label)
          .size(ButtonSize::Sm)
          .id(&*own)
          .ref_element(match button {
            Button::Stop => self.stop.at.clone(),
            Button::GoOn => self.go_on.at.clone(),
          })
          .describe("a11y_name", read_as)
          .style(ButtonPart::Root, |root| root.max_width(WIDEST_BUTTON))
          .tooltip_when_cut(true)
          .disabled(!is_free);
        let on_press = listed.on_press.clone();
        // The account can change under the pointer.
        let control = format!("{own}-{label}");
        self.button_in_place.shows(&control);
        let presses = self.keys.presses();
        let presses = presses.once_in_place(&control, &self.button_in_place, move || on_press(picked.clone()));
        let shown = match awaits_answer {
          true => shown.loading(true),
          false => shown.on_click(presses),
        };
        entry = match account {
          Some(_) => entry.control_to_cut(shown),
          None => entry.control(shown),
        };
        entry = entry.controls_in_place(&self.button_in_place);
        can_be_pressed = is_free.then_some(button);
      } else {
        self.button_in_place.shows("");
      }
    }
    // Not from one to the other: a second Enter would undo the first.
    for (own, button) in [(&self.stop, Button::Stop), (&self.go_on, Button::GoOn)] {
      let is_there = can_be_pressed == Some(button);
      own.hands_on_the_focus(ctx, is_there.then_some(()), &self.row);
    }
    if let Some(all) = says.whole {
      entry = match says.is_whole_code {
        true => entry.whole_code(all),
        false => entry.whole(all),
      }
      .said(says.said);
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

fn with_note(entry: Entry, note: Note) -> Entry {
  match note {
    Note::Nothing => entry,
    Note::Quiet(says) => entry.note(&*says),
    Note::Trouble(says) => entry.trouble(&*says),
    Note::Since(since) => entry.note_drawn(Element::component::<Counting>(Since(since))),
  }
}

#[derive(Clone, Copy, PartialEq)]
struct Since(u64);

fn unit(past: u64) -> u64 {
  if past >= MINUTE { MINUTE } else { SECOND }
}

struct Counting {
  clock: Clock,
}

impl Component for Counting {
  type Props = Since;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let counted = *ctx.props::<Since>();
    let clock = self.clock.clone();
    ctx.stream(counted, move |Since(since), told: StreamEmitter<u64, Infallible>| {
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
    let past = self.clock.now().saturating_sub(counted.0);
    let took = Words::of(ctx).took(past - past % unit(past));
    noted(&took, Type::Label, Shade::Soft)
  }
}
