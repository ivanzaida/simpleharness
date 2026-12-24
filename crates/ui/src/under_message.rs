use std::sync::Arc;

use jiff::tz::TimeZone;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, Style};
use lurq::ui::{Button, ButtonPart};

use crate::clock::Clock;
use crate::controls::{icon_button, tip};
use crate::copy::copy_under_message;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::reply::block::BUTTON_EDGE_TO_SYMBOL;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::{MONTHS, local, whole};

pub const HIGH: f32 = height::PANE_BUTTON;

/// Its symbol stands below the first letter of a reply, and the button around it reaches so much further to the left. What
/// holds the row begins there.
pub const LEFT_OF_WORDS: f32 = BUTTON_EDGE_TO_SYMBOL;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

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
  /// From the left to the right.
  pub acts: Vec<Act>,
  /// Tab reaches it all the same, and with the focus in it it shows.
  pub is_shown: bool,
}

/// What `says` is for whoever listens: also which message it is about, for each of them has the same buttons.
#[derive(Clone)]
pub enum Act {
  Copies { says: Arc<str>, text: Arc<str> },
  Runs(Runs),
}

#[derive(Clone)]
pub struct Runs {
  pub id: &'static str,
  pub symbol: &'static str,
  pub label: Arc<str>,
  pub says: Arc<str>,
  /// Why it cannot be pressed now. The tip says it in the place of the label.
  pub not_now: Option<Arc<str>>,
  /// Made once, in `create`: a new one in each `render` would render the button each time.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Runs {
  fn eq(&self, other: &Self) -> bool {
    (self.id, self.symbol, &self.label, &self.says) == (other.id, other.symbol, &other.label, &other.says)
      && self.not_now == other.not_now
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<UnderMessage> for Row {
  fn from(row: UnderMessage) -> Self {
    let UnderMessage {
      id,
      under,
      at,
      acts,
      is_shown,
    } = row;
    let when = WhenProps {
      id: format!("{id}-when").into(),
      at,
    };
    // Its memo sees no props, so another time is another component.
    let when = Element::component_keyed::<When>(format!("{id}-{at}"), when);
    let has_acts = !acts.is_empty();
    let acts = acts.into_iter().map(|act| match act {
      Act::Copies { says, text } => copy_under_message(format!("{id}-copy").into(), text, says),
      Act::Runs(runs) => {
        let id: Arc<str> = format!("{id}-{}", runs.id).into();
        Element::component_keyed::<RunsButton>(id.clone(), RunsProps { id, runs })
      }
    });
    let acts: Vec<Element> = acts.collect();
    let inside = Row::new()
      .height(HIGH)
      .spacing(Space::Xxs)
      .align_items(Alignment::Center)
      .opacity(if is_shown { 1.0 } else { 0.0 })
      .within_style(Style::new().opacity(1.0));
    let (at, inside) = match under {
      Under::YourMessage => {
        let right = if has_acts { Space::Xs.px() } else { 0.0 };
        let when = Row::new().padding_right(right).child(when);
        (Justify::End, inside.child(when).with_children(acts))
      }
      Under::Reply => {
        let left = if has_acts { Space::Xs.px() } else { LEFT_OF_WORDS };
        let when = Row::new().padding_left(left).child(when);
        (Justify::Start, inside.with_children(acts).child(when))
      }
    };
    Row::new()
      .id(id)
      .width(Dimension::Pct(100.0))
      .height(HIGH)
      .interaction_group(true)
      .justify(at)
      .child(inside)
  }
}

impl From<UnderMessage> for Element {
  fn from(row: UnderMessage) -> Self {
    Row::from(row).into()
  }
}

pub(crate) fn button_under_message(symbol: &'static str, says: &str, tip_says: &str) -> Button {
  icon_button(symbol, says)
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
    let tip_says = runs.not_now.as_ref().unwrap_or(&runs.label);
    button_under_message(runs.symbol, &runs.says, tip_says)
      .disabled(runs.not_now.is_some())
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Since {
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
  fn of(at: u64, now: u64, zone: &TimeZone) -> Self {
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

impl Words {
  fn since(&self, since: Since) -> Arc<str> {
    match since {
      Since::Now => self.t("under_message.just_now"),
      Since::Minutes(many) => self.t_count("under_message.minutes", whole(many)),
      Since::Hours(many) => self.t_count("under_message.hours", whole(many)),
      Since::Days(many) => self.t_count("under_message.days", whole(many)),
      Since::On { day, month, other_year } => {
        let (day, month) = (day.to_string(), self.month(month));
        let on = [("day", &*day), ("month", &*month)];
        match other_year {
          None => self.t_args("under_message.of_this_year", on),
          Some(year) => {
            let year = year.to_string();
            self.t_args(
              "under_message.of_another_year",
              on.into_iter().chain([("year", &*year)]),
            )
          }
        }
      }
    }
  }

  fn in_full(&self, at: u64, zone: &TimeZone) -> Arc<str> {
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
