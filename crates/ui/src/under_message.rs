use std::sync::Arc;

use jiff::tz::TimeZone;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::{Element, Style};
use lurq::ui::{Button, ButtonPart};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{icon_button, tip};
use crate::copy::copy_under_message;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion;
use crate::reply::block::BUTTON_EDGE_TO_SYMBOL;
use crate::rows::changed_in;
use crate::theme::{Radius, Shade, Space, Type, even_digits, height};
use crate::words::{MONTHS, local, whole};

pub const HIGH: f32 = height::PANE_BUTTON;

/// Its symbol stands below the first letter of a reply, and the button around it reaches so much further to the left. What
/// holds the row begins there.
pub const LEFT_OF_WORDS: f32 = BUTTON_EDGE_TO_SYMBOL;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

const AGO: Past = Past {
  now: "under_message.just_now",
  minutes: "under_message.minutes",
  hours: "under_message.hours",
  days: "under_message.days",
  of_this_year: "under_message.of_this_year",
  of_another_year: "under_message.of_another_year",
};

const FROM_MONDAY: [&str; 7] = [
  "under_message.in_full.monday",
  "under_message.in_full.tuesday",
  "under_message.in_full.wednesday",
  "under_message.in_full.thursday",
  "under_message.in_full.friday",
  "under_message.in_full.saturday",
  "under_message.in_full.sunday",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
  YourMessage,
  Reply,
}

#[derive(Clone)]
pub struct UnderMessage {
  pub id: Arc<str>,
  pub under: Under,
  /// In milliseconds since 1970.
  pub at: u64,
  pub acts: Vec<Act>,
  pub sum: Option<Sum>,
  /// The phone on which your message was written. It is always seen.
  pub from: Option<Arc<str>>,
  pub shows: Shows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sum {
  pub steps: usize,
  pub lines: Option<Lines>,
  /// In milliseconds.
  pub after: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
  /// For one that can come under a pointer at rest: lurq shows at once what an element has in the frame it comes in. Whoever
  /// holds it says `Always` for the pointer, and then it fades in.
  WithTheFocus,
  /// Or with the focus in it, for Tab reaches it all the same.
  WithThePointer,
  Always,
}

#[derive(Clone)]
pub enum Act {
  Copies { label_read_out: Arc<str>, text: Arc<str> },
  Runs(Runs),
}

#[derive(Clone)]
pub struct Runs {
  pub id: &'static str,
  pub symbol: &'static str,
  pub label: Arc<str>,
  pub label_read_out: Arc<str>,
  pub why_not_now: Option<Arc<str>>,
  /// Made once, in `create`: a new one in each `render` would render the button each time.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Runs {
  fn eq(&self, other: &Self) -> bool {
    (self.id, self.symbol) == (other.id, other.symbol)
      && (&self.label, &self.label_read_out) == (&other.label, &other.label_read_out)
      && self.why_not_now == other.why_not_now
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<UnderMessage> for Element {
  fn from(row: UnderMessage) -> Self {
    let UnderMessage {
      id,
      under,
      at,
      acts,
      sum,
      from,
      shows,
    } = row;
    let when = WhenProps {
      id: format!("{id}-when").into(),
      at,
    };
    // Its memo sees no props, so another time is another component.
    let when = Element::component_keyed::<When>(format!("{id}-{at}"), when);
    let sum = sum.map(|sum| {
      let id = format!("{id}-sum").into();
      let sum = Element::component_keyed::<Summed>("sum", SummedProps { id, sum });
      Row::new().flex_shrink(1.0).shrink_limit(ShrinkLimit::Drop).child(sum)
    });
    let from = from.map(|device| {
      let id = format!("{id}-from").into();
      Element::component_keyed::<FromDevice>("from", FromProps { id, device })
    });
    let has_acts = !acts.is_empty();
    let acts = acts.into_iter().map(|act| match act {
      Act::Copies { label_read_out, text } => copy_under_message(format!("{id}-copy").into(), text, label_read_out),
      Act::Runs(runs) => {
        let id: Arc<str> = format!("{id}-{}", runs.id).into();
        Element::component_keyed::<RunsButton>(id.clone(), RunsProps { id, runs })
      }
    });
    let acts: Vec<Element> = acts.collect();
    let row = Row::new()
      .id(id)
      .height(HIGH)
      .spacing(Space::Xxs)
      .align_items(Alignment::Center)
      .interaction_group(true)
      .opacity(if shows == Shows::Always { 1.0 } else { 0.0 })
      .transition(motion::fades());
    let row = row.within_style(Style::new().opacity(1.0));
    let row = match shows {
      Shows::WithTheFocus => row.within_hovered_style(Style::new().opacity(0.0)),
      Shows::WithThePointer | Shows::Always => row,
    };
    let row = match under {
      Under::YourMessage => {
        let right = if has_acts { Space::Xs.px() } else { 0.0 };
        let when = Row::new().padding_right(right).child(when);
        let row = row.child(when).with_children(acts);
        match from {
          None => row,
          Some(from) => Row::new()
            .height(HIGH)
            .spacing(Space::Xs)
            .align_items(Alignment::Center)
            .child(row)
            .child(from),
        }
      }
      Under::Reply => {
        let left = if has_acts { Space::Xs.px() } else { LEFT_OF_WORDS };
        let when = Row::new().padding_left(left).child(when);
        // Beside a long reason in a narrow window the sum goes, and the buttons stay.
        let row = row.min_width(0.0).flex_shrink(1.0);
        let acts = Row::new().flex_shrink(0.0).spacing(Space::Xxs).with_children(acts);
        row
          .with_children(has_acts.then_some(acts))
          .child(when)
          .with_children(sum)
      }
    };
    row.into()
  }
}

pub(crate) fn button_under_message(symbol: &'static str, label_read_out: &str, tip_says: &str) -> Button {
  icon_button(symbol, label_read_out)
    .style(ButtonPart::Root, |part| {
      part.square(height::PANE_BUTTON).radius(Radius::Md)
    })
    .style(ButtonPart::Icon, |part| part.square(IconSize::Sm))
    .tooltip(below(tip_says))
}

/// Above it a tip would lie over the last words of the message.
fn below(says: &str) -> lurq::ui::Tooltip {
  tip(says).placement(Placement::Bottom)
}

#[derive(Clone, PartialEq)]
struct RunsProps {
  id: Arc<str>,
  runs: Runs,
}

struct RunsButton;

impl Component for RunsButton {
  type Props = RunsProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RunsProps { id, runs } = ctx.props::<RunsProps>().clone();
    let on_press = runs.on_press;
    let tip_says = runs.why_not_now.as_ref().unwrap_or(&runs.label);
    button_under_message(runs.symbol, &runs.label_read_out, tip_says)
      .disabled(runs.why_not_now.is_some())
      .on_click(Keys::of(ctx).presses().once(&id, move || on_press()))
      .id(id)
      .mount(ctx)
  }
}

#[derive(Clone, PartialEq)]
struct WhenProps {
  id: Arc<str>,
  at: u64,
}

struct When {
  clock: Clock,
  at: u64,
  since: Memo<Since>,
}

impl Component for When {
  type Props = WhenProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (clock, at) = (Clock::of(ctx), ctx.props::<WhenProps>().at);
    let since = {
      let clock = clock.clone();
      ctx.memo(move || Since::of(at, clock.by_the_minute(), &clock.zone()))
    };
    Self { clock, at, since }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (id, words) = (ctx.props::<WhenProps>().id.clone(), Words::of(ctx));
    let says = Text::new(&words.since(self.since.get()))
      .id(id)
      .variant(Type::Caption)
      .color(Shade::Soft)
      .nowrap();
    below(&words.in_full(self.at, &self.clock.zone())).mount(ctx, says)
  }
}

#[derive(Clone, PartialEq)]
struct FromProps {
  id: Arc<str>,
  device: Arc<str>,
}

struct FromDevice;

impl Component for FromDevice {
  type Props = FromProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, FromProps { id, device }) = (Words::of(ctx), ctx.props::<FromProps>().clone());
    let says = words.t_args("under_message.from", [("device", &*written_out(&device))]);
    Text::new(&says)
      .id(id)
      .variant(Type::Caption)
      .color(Shade::Soft)
      .nowrap()
  }
}

#[derive(Clone, PartialEq)]
struct SummedProps {
  id: Arc<str>,
  sum: Sum,
}

struct Summed;

impl Component for Summed {
  type Props = SummedProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, SummedProps { id, sum }) = (Words::of(ctx), ctx.props::<SummedProps>().clone());
    let says = |says: Arc<str>| even_digits(Text::new(&says).variant(Type::Caption).color(Shade::Soft).nowrap());
    let lines = sum.lines.filter(|lines| lines.added + lines.removed > 0);
    Row::new()
      .id(id)
      .padding_left(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(says(words.t_count("step.steps", sum.steps)))
      .with_children(lines.map(|lines| changed_in(Type::Caption, lines)))
      .child(says(words.took(sum.after)))
  }
}

/// Whoever says this in `render` says it anew with each minute.
pub(crate) fn since(words: &Words, clock: &Clock, at: u64) -> Arc<str> {
  words.since(Since::of(at, clock.by_the_minute(), &clock.zone()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Since {
  Now,
  Minutes(u64),
  Hours(u64),
  Days(u64),
  On {
    day: i8,
    month: i8,
    other_year: Option<i16>,
  },
}

impl Since {
  pub fn of(at: u64, now: u64, zone: &TimeZone) -> Self {
    let past = now.saturating_sub(at);
    match past {
      _ if past < MINUTE => Self::Now,
      _ if past < HOUR => Self::Minutes(past / MINUTE),
      _ if past < DAY => Self::Hours(past / HOUR),
      _ if past < 7 * DAY => Self::Days(past / DAY),
      _ => {
        let (at, now) = (local(at, zone), local(now, zone));
        Self::On {
          day: at.day(),
          month: at.month(),
          other_year: (at.year() != now.year()).then_some(at.year()),
        }
      }
    }
  }
}

/// A sentence for each, because in another language a time has another form in the middle of one.
pub(crate) struct Past {
  pub now: &'static str,
  pub minutes: &'static str,
  pub hours: &'static str,
  pub days: &'static str,
  pub of_this_year: &'static str,
  pub of_another_year: &'static str,
}

impl Words {
  fn since(&self, since: Since) -> Arc<str> {
    self.past(&AGO, since)
  }

  pub(crate) fn past(&self, says: &Past, since: Since) -> Arc<str> {
    match since {
      Since::Now => self.t(says.now),
      Since::Minutes(many) => self.t_count(says.minutes, whole(many)),
      Since::Hours(many) => self.t_count(says.hours, whole(many)),
      Since::Days(many) => self.t_count(says.days, whole(many)),
      Since::On { day, month, other_year } => {
        let (day, month) = (day.to_string(), self.month(month));
        let on = [("day", &*day), ("month", &*month)];
        match other_year {
          None => self.t_args(says.of_this_year, on),
          Some(year) => {
            let year = year.to_string();
            self.t_args(says.of_another_year, on.into_iter().chain([("year", &*year)]))
          }
        }
      }
    }
  }

  pub(crate) fn in_full(&self, at: u64, zone: &TimeZone) -> Arc<str> {
    let at = local(at, zone);
    let (day, month, year) = (at.day().to_string(), self.month(at.month()), at.year().to_string());
    let time = at.strftime("%H:%M").to_string();
    let says = [("day", &*day), ("month", &*month), ("year", &*year), ("time", &*time)];
    self.t_args(FROM_MONDAY[at.weekday().to_monday_zero_offset() as usize], says)
  }

  fn month(&self, month: i8) -> Arc<str> {
    self.t(MONTHS[month as usize - 1])
  }
}
