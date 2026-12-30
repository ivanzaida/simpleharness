use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::crash::{Broke, Crash};

use crate::controls::{main, plain, quiet, switch};
use crate::dialog::refused;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Radius, Shade, Space, Type, height};

const ALL: Dimension = Dimension::Pct(100.0);
const NAMES: f32 = 96.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Send { crash: Arc<Crash>, always: bool },
  Forget,
}

/// `on_press` is compared by what it is and not by what it does, so it is made once.
#[derive(Clone)]
pub struct CrashReport {
  pub crash: Arc<Crash>,
  pub is_busy: bool,
  pub refused: Option<Arc<str>>,
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for CrashReport {
  fn eq(&self, other: &Self) -> bool {
    self.crash == other.crash
      && self.is_busy == other.is_busy
      && self.refused == other.refused
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<CrashReport> for Element {
  fn from(report: CrashReport) -> Self {
    Self::component_keyed::<Card>("crash-report", report)
  }
}

struct Card {
  is_open: Signal<bool>,
  always: Signal<bool>,
}

impl Component for Card {
  type Props = CrashReport;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_open: ctx.signal(false),
      always: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (report, words) = (ctx.props::<CrashReport>().clone(), Words::of(ctx));
    let is_open = self.is_open.get();
    let says = Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .child(Text::new(&words.t("crash_report.title")).variant(Type::Strong.wrapped()))
      .child(
        Text::new(&words.t("crash_report.says"))
          .variant(Type::Label.wrapped())
          .color(Shade::Soft),
      );
    Column::new()
      .id("crash-report")
      .width(ALL)
      .spacing(Space::Sm)
      .padding(Space::Md)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .child(says)
      .with_children(is_open.then(|| facts(&words, &report.crash)))
      .with_children(report.refused.as_deref().map(refused))
      .child(self.buttons(ctx, &words, &report, is_open))
  }
}

impl Card {
  fn buttons(&self, ctx: &mut Ctx, words: &Words, report: &CrashReport, is_open: bool) -> Row {
    let keys = Keys::of(ctx);
    let presses = keys.presses();
    let opens = self.is_open.clone();
    let what = plain(&words.t("crash_report.what"))
      .size(ButtonSize::Sm)
      .trailing_icon(if is_open { "chevron-up" } else { "chevron-down" })
      .id("crash-what")
      .on_click(presses.once("crash-what", move || opens.update(|is_open| *is_open = !*is_open)));
    let label = words.t("crash_report.always");
    let always = {
      let always = self.always.clone();
      let turn = switch(&label)
        .id("crash-always")
        .on(self.always.get())
        .disabled(report.is_busy)
        .on_change(move |is_on| always.set(is_on));
      Row::new()
        .height(height::ROW)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .child(Text::new(&label).variant(Type::Label))
        .child(turn)
    };
    let forget = {
      let press = report.on_press.clone();
      quiet(&words.t("crash_report.forget"))
        .size(ButtonSize::Sm)
        .id("crash-forget")
        .disabled(report.is_busy)
        .on_click(presses.once("crash-forget", move || press(Press::Forget)))
    };
    let send = {
      let (press, crash, always) = (report.on_press.clone(), report.crash.clone(), self.always.clone());
      let sends = move || {
        press(Press::Send {
          crash: crash.clone(),
          always: always.get_untracked(),
        });
      };
      main(&words.t("crash_report.send"))
        .size(ButtonSize::Sm)
        .id("crash-send")
        .loading(report.is_busy)
        .on_click(presses.once("crash-send", sends))
    };
    Row::new()
      .width(ALL)
      .wrap()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(what)
      .child(Row::new().flex(1.0))
      .child(always)
      .child(forget)
      .child(send)
  }
}

fn facts(words: &Words, crash: &Crash) -> Column {
  let program = format!("{} {}, {}", crash.program, crash.version, crash.arch);
  let build = crash.build.as_deref();
  let build = build.map(|build| words.t_args("crash_report.build_is", [("build", build)]));
  let when = i64::try_from(crash.second()).ok();
  let when = when.and_then(|when| Timestamp::from_second(when).ok());
  let when = when.map(|when| {
    let when = TimeZone::UTC.to_datetime(when);
    words.t_args(
      "crash_report.when_is",
      [("day", when.date().to_string()), ("time", when.time().to_string())],
    )
  });
  let at = match &crash.broke {
    Broke::At(place) => place.as_str().into(),
    Broke::Somewhere => words.t("crash_report.somewhere"),
    Broke::EndedWith(code) => words.t_args("crash_report.ended", [("code", code.as_str())]),
  };
  let way = (!crash.way.is_empty()).then(|| {
    let places: Vec<_> = crash.way.iter().map(|place| format!("{place:#x}")).collect();
    format!(
      "{}\n{}",
      words.t_count("crash_report.places", places.len()),
      places.join(" ")
    )
    .into()
  });
  let number = words.t_args("crash_report.number_is", [("number", crash.number.as_str())]);
  let facts: [(&str, Option<Arc<str>>); 8] = [
    ("crash_report.program", Some(program.into())),
    ("crash_report.build", build),
    ("crash_report.system", Some(crash.system.as_str().into())),
    ("crash_report.when", when),
    ("crash_report.at", Some(at)),
    ("crash_report.way", way),
    ("crash_report.number", Some(number)),
    ("crash_report.address", Some(words.t("crash_report.address_is"))),
  ];
  let lines = facts.into_iter().filter_map(|(name, fact)| {
    let name = Text::new(&words.t(name))
      .variant(Type::Caption.wrapped())
      .color(Shade::Soft)
      .width(NAMES);
    let fact = Text::new(&fact?)
      .variant(Type::Code.wrapped())
      .selectable(true)
      .flex(1.0);
    Some(
      Row::new()
        .width(ALL)
        .spacing(Space::Md)
        .align_items(Alignment::Start)
        .child(name)
        .child(fact),
    )
  });
  Column::new()
    .id("crash-facts")
    .width(ALL)
    .spacing(Space::Xs)
    .padding(Space::Md)
    .rounded(Radius::Lg)
    .background(Shade::Frame)
    .with_children(lines)
}
