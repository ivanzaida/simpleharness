use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Timeout};
use lurq::app::theme::IconSize;
use lurq::components::{self, Column};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{ScrollState, ShrinkLimit};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::later::Times;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{icon_button, scroll, tip};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::pane::{begin, in_one_line, joined};
use crate::rows::{Tip, cut, noted};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
/// With more than three a part of one more is seen, by which one knows that there are others.
const MOST: f32 = 3.5 * height::FIELD;
const READ_OUT: usize = 60;
const RESTS: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
  pub number: u64,
  pub agent: String,
  /// Empty if there are only pictures.
  pub words: String,
  pub pictures: usize,
  pub goes: Goes,
  pub can_go_now: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
  Now,
  AfterStep,
  AfterTurn {
    agent: String,
  },
  NotSent {
    why: Option<Arc<str>>,
  },
  /// Whether the agent has it can stay unsure until its turn ends.
  Asked {
    agent: String,
  },
  Planned {
    times: Times,
  },
  /// It was for a time that is over, in milliseconds since 1970, and somebody has to send it now.
  Missed {
    was_for: u64,
    why: Option<Missed>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missed {
  ComputerWasOff,
  Said(Arc<str>),
}

impl Goes {
  fn is_waiting(&self) -> bool {
    !matches!(self, Self::Planned { .. })
  }

  fn repeats(&self) -> bool {
    matches!(self, Self::Planned { times } if times.every.is_some())
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  SendNow,
  Change,
  Remove,
}

impl Press {
  fn name(self) -> &'static str {
    match self {
      Self::SendNow => "send",
      Self::Change => "change",
      Self::Remove => "remove",
    }
  }
}

pub type OnPress = Arc<dyn Fn(u64, Press) + Send + Sync>;

#[derive(Clone)]
pub struct Waiting {
  pub id: Arc<str>,
  pub messages: Arc<[Message]>,
  /// Made once, in `create`: a new one in each `render` would render all rows each time.
  pub on_press: OnPress,
}

impl PartialEq for Waiting {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.messages) == (&other.id, &other.messages) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Waiting> for Element {
  fn from(waiting: Waiting) -> Self {
    Element::component_keyed::<Rows>(waiting.id.clone(), waiting)
  }
}

/// As long as the pointer is over the rows, one that goes leaves its place empty, so that no other comes under the next press.
#[derive(Default)]
struct Places {
  is_pointed: AtomicBool,
  kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
  places: Vec<u64>,
  there: Vec<u64>,
}

impl Places {
  fn kept(&self) -> MutexGuard<'_, Kept> {
    self.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn is_empty(&self) -> bool {
    self.kept().places.is_empty()
  }

  fn is_new(&self, number: u64) -> bool {
    !self.kept().places.contains(&number)
  }

  fn take(&self, there: Vec<u64>) -> Vec<u64> {
    let mut kept = self.kept();
    kept.places = match self.is_pointed.load(Ordering::Relaxed) {
      true => with_places_left(&kept.places, &there),
      false => there.clone(),
    };
    kept.there = there;
    kept.places.clone()
  }

  fn has_empty(&self) -> bool {
    let kept = self.kept();
    kept.places.len() > kept.there.len()
  }

  fn closes(&self) -> bool {
    let has_empty = self.has_empty();
    let mut kept = self.kept();
    kept.places = kept.there.clone();
    has_empty
  }
}

fn with_places_left(before: &[u64], there: &[u64]) -> Vec<u64> {
  let mut places = there.to_vec();
  let mut next = 0;
  for number in before {
    match places.iter().position(|place| place == number) {
      Some(at) => next = at + 1,
      None => {
        places.insert(next, *number);
        next += 1;
      }
    }
  }
  places
}

struct Rows {
  places: Arc<Places>,
  scrolled: ScrollState,
  /// Has the focus once the row that had it goes: an Enter that was meant for it must press nothing else.
  rest: ElementRef,
  closed: Signal<()>,
  rested: Timeout,
}

impl Component for Rows {
  type Props = Waiting;

  fn create(ctx: &mut Ctx) -> Self {
    let (places, closed) = (Arc::<Places>::default(), ctx.signal(()));
    let rested = ctx.create_timeout(RESTS, closes(&places, &closed));
    Self {
      places,
      scrolled: ScrollState::new(),
      rest: ElementRef::new(),
      closed,
      rested,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Waiting { id, messages, on_press } = ctx.props::<Waiting>().clone();
    let new = messages.iter().rposition(|message| self.places.is_new(message.number));
    let is_first = self.places.is_empty();
    let places = self
      .places
      .take(messages.iter().map(|message| message.number).collect());
    if let Some(new) = new {
      // Those that are planned stand below, and what was sent just now is among the others.
      let waiting = messages.iter().filter(|message| message.goes.is_waiting()).count();
      let shown = if is_first { waiting.saturating_sub(1) } else { new };
      let place = places.iter().position(|place| *place == messages[shown].number);
      self.brings_into_view(place.unwrap_or_default());
    }
    match self.places.has_empty() {
      true => self.rested.restart(),
      false => self.rested.cancel(),
    }
    let rest = components::Row::new()
      .absolute_position(0.0, 0.0)
      .size(0.0, 0.0)
      .tab_index(-1)
      .ref_element(self.rest.clone());
    let card = Column::new().id(id.clone()).width(ALL).child(rest);
    if places.is_empty() {
      // It hears of no pointer that leaves it.
      self.places.is_pointed.store(false, Ordering::Relaxed);
      return card;
    }
    let rows = places.into_iter().map(|number| {
      let id = format!("{id}-{number}");
      match messages.iter().find(|message| message.number == number) {
        Some(message) => {
          let row = RowProps {
            id: id.as_str().into(),
            message: message.clone(),
            rest: self.rest.clone(),
            on_press: on_press.clone(),
          };
          Element::component_keyed::<Row>(id, row)
        }
        None => components::Row::new().key(id).height(height::FIELD).into(),
      }
    });
    let rows = Column::new()
      .width(ALL)
      .padding(Space::Xs)
      .with_children(rows.collect::<Vec<Element>>());
    let moves = {
      let (places, rested) = (self.places.clone(), self.rested.clone());
      move |_| {
        if places.has_empty() {
          rested.restart();
        }
      }
    };
    let (comes, leaves) = (self.places.clone(), closes(&self.places, &self.closed));
    let leaving = self.places.clone();
    card
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "list")
      .describe("a11y_name", Words::of(ctx).t("waiting.messages"))
      .on_mouse_enter(move || comes.is_pointed.store(true, Ordering::Relaxed))
      .on_mouse_move(moves)
      .on_mouse_leave(move || {
        leaving.is_pointed.store(false, Ordering::Relaxed);
        leaves();
      })
      .child(scroll(rows).max_height(MOST).scroll_state(self.scrolled.clone()))
  }
}

impl Rows {
  fn brings_into_view(&self, place: usize) {
    let top = Space::Xs.px() + place as f32 * height::FIELD;
    let bottom = top + height::FIELD + Space::Xs.px();
    let seen = self.scrolled.scroll_y();
    if top < seen + Space::Xs.px() {
      self.scrolled.set_scroll_pending(0.0, top - Space::Xs.px());
    } else if bottom > seen + MOST {
      self.scrolled.set_scroll_pending(0.0, bottom - MOST);
    }
  }
}

fn closes(places: &Arc<Places>, closed: &Signal<()>) -> impl Fn() + Send + Sync + use<> {
  let (places, closed) = (places.clone(), closed.clone());
  move || {
    if places.closes() {
      closed.set(());
    }
  }
}

#[derive(Clone)]
struct RowProps {
  id: Arc<str>,
  message: Message,
  rest: ElementRef,
  on_press: OnPress,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.message) == (&other.id, &other.message) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct Row {
  focus: FocusHandle,
  buttons: [ElementRef; 3],
  rest: ElementRef,
}

impl Component for Row {
  type Props = RowProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      focus: ctx.focus_handle(),
      buttons: Default::default(),
      rest: ctx.props::<RowProps>().rest.clone(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RowProps { id, message, .. } = ctx.props::<RowProps>().clone();
    let words = Words::of(ctx);
    let symbol = icon(words::agent_symbol(&message.agent))
      .size(IconSize::Sm)
      .color(Shade::Text);
    let pictures = (message.pictures > 0).then(|| words.t_count("waiting.pictures", message.pictures));
    let line = in_one_line(&message.words);
    let says = (!message.words.trim().is_empty()).then(|| cut(&line, Type::Label).name().color(Shade::Text));
    let about = components::Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .shrink_limit(ShrinkLimit::Content)
      .shrink_then(2, ShrinkLimit::MinSize)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(says)
      .with_children(pictures.map(|many| noted(&many, Type::Label, Shade::Soft)));
    // The arrow comes and goes, so all that is always there is mounted before it.
    let controls = self.controls(ctx, &words);
    let goes = goes(ctx, &words, &message.goes);
    components::Row::new()
      .id(id)
      .width(ALL)
      .height(height::FIELD)
      .padding_left(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .describe("a11y_role", "listitem")
      .child(symbol)
      .child(about)
      .child(goes)
      .child(controls)
  }

  fn on_unmounted(&self) {
    if self.buttons.iter().any(|button| button.focus_signal().get_untracked()) {
      self.focus.focus(&self.rest);
    }
  }
}

impl Row {
  fn controls(&self, ctx: &mut Ctx, words: &Words) -> components::Row {
    let RowProps {
      id, message, on_press, ..
    } = ctx.props::<RowProps>().clone();
    let begins = match message.words.trim().is_empty() {
      true => words.t_count("waiting.pictures", message.pictures),
      false => begin(&joined(&message.words), READ_OUT).into(),
    };
    let is_asked = matches!(message.goes, Goes::Asked { .. });
    let presses = Keys::of(ctx).presses().clone();
    let mut button = |press: Press, symbol, label, says: Arc<str>| {
      let (id, on_press, number) = (format!("{id}-{}", press.name()), on_press.clone(), message.number);
      icon_button(symbol, &words.t_args(label, [("begins", &begins)]))
        .size(ButtonSize::Xs)
        .disabled(is_asked)
        .tooltip(tip(&says))
        .ref_element(self.buttons[press as usize].clone())
        .on_click(presses.once(&id, move || on_press(number, press)))
        .id(id)
        .mount(ctx)
    };
    let (change, remove, removes) = match &message.goes {
      goes if goes.repeats() => (
        "waiting.change_planned",
        "waiting.stop_series",
        "waiting.stop_repeating",
      ),
      Goes::Planned { .. } => ("waiting.change_planned", "waiting.remove_planned", "common.remove"),
      Goes::Missed { .. } => (
        "waiting.change_planned",
        "waiting.remove_planned",
        "waiting.remove_this_one",
      ),
      _ => ("waiting.change_message", "waiting.remove_message", "common.remove"),
    };
    let changes = button(Press::Change, "pencil", change, words.t("waiting.change"));
    let removes = button(Press::Remove, "x", remove, words.t(removes));
    let sends = message.can_go_now.then(|| {
      button(
        Press::SendNow,
        "arrow-up",
        "waiting.send_message_now",
        words.t("waiting.send_now"),
      )
    });
    components::Row::new()
      .with_children(sends)
      .child(changes)
      .child(removes)
  }
}

fn goes(ctx: &mut Ctx, words: &Words, goes: &Goes) -> Element {
  let says = match goes {
    Goes::Planned { .. } | Goes::Missed { .. } => return ctx.mount_keyed::<AtItsTime>("time", goes.clone()),
    Goes::Now => words.t("waiting.now"),
    Goes::AfterStep => words.t("waiting.after_step"),
    Goes::AfterTurn { agent } => words.t_args("waiting.after_turn", [("agent", written_out(agent))]),
    Goes::NotSent { .. } => words.t("waiting.not_sent"),
    Goes::Asked { agent } => words.t_args("waiting.asked", [("agent", written_out(agent))]),
  };
  match goes {
    Goes::NotSent { why: Some(why) } => tip(why).mount(ctx, noted(&says, Type::Label, Shade::Soft)),
    _ => cut(&says, Type::Label).detail().into(),
  }
}

/// By itself, because "tomorrow" is "today" at midnight.
struct AtItsTime {
  clock: Clock,
}

impl Component for AtItsTime {
  type Props = Goes;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (goes, words) = (ctx.props::<Goes>().clone(), Words::of(ctx));
    let (now, zone) = (self.clock.by_the_minute(), self.clock.zone());
    let (parts, more) = match goes {
      Goes::Planned { times } => {
        let says = words.planned_with_the_next(&times, now, &zone).to_string();
        (vec![(says, Shade::Soft)], words.planned_end(&times, now, &zone))
      }
      Goes::Missed { was_for, why } => {
        let why = why.map(|why| match why {
          Missed::ComputerWasOff => words.t("waiting.computer_was_off"),
          Missed::Said(why) => why,
        });
        (was_for_then(&words, &words.for_time(was_for, now, &zone)), why)
      }
      _ => return Element::from(Column::new()),
    };
    let has = if more.is_some() { Tip::Never } else { Tip::WhenCut };
    let parts = parts.into_iter().map(|(says, shade)| match shade {
      Shade::Attention => noted(&says, Type::Label, shade).into(),
      _ => Element::from(cut(&says, Type::Label).color(shade).tip(has)),
    });
    let line = components::Row::new()
      .min_width(0.0)
      .flex_shrink(1.0)
      .shrink_order(1)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .with_children(parts.collect::<Vec<_>>());
    match more {
      Some(more) => tip(&more).mount(ctx, line),
      None => line.into(),
    }
  }
}

/// "not sent" is a part of its own, for it is never cut.
fn was_for_then(words: &Words, when: &str) -> Vec<(String, Shade)> {
  let mut parts: Vec<(String, Shade)> = Vec::new();
  for part in words.t_parts("waiting.was_for") {
    let (says, shade) = match part {
      Part::Text(text) => (text, Shade::Soft),
      Part::Place(name) if name == "when" => (when.to_owned(), Shade::Soft),
      Part::Place(_) => (words.t("waiting.not_sent").to_string(), Shade::Attention),
    };
    match parts.last_mut() {
      Some((before, same)) if *same == shade => before.push_str(&says),
      _ => parts.push((says, shade)),
    }
  }
  for (says, _) in &mut parts {
    *says = says.trim().to_owned();
  }
  parts.retain(|(says, _)| !says.is_empty());
  parts
}
