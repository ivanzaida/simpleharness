use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Column, Row};
use lurq::core::{Date, Signal, Time, Weekday, YearMonth};
use lurq::layout::Alignment;
use lurq::node::color::Color;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize, Calendar, ColorPicker, MonthPicker, TimePicker, TimePickerPart};

use super::{Chosen, Picker, Picks};
use crate::controls::{edge, plain, quiet};
use crate::i18n::Words;
use crate::theme::{Radius, Shade, Space};

pub(super) struct Chooses {
  tells: Box<dyn Fn(Option<Chosen>) + Send + Sync>,
  is_color: bool,
  date: Signal<Option<Date>>,
  month: Signal<Option<YearMonth>>,
  time: Signal<Option<Time>>,
  color: Signal<Color>,
}

impl Chooses {
  pub fn new(picker: Option<&Picker>, tells: impl Fn(Option<Chosen>) + Send + Sync + 'static) -> Self {
    let (picks, value) = picker.map_or((Picks::Date, ""), |picker| (picker.picks, &*picker.value));
    Self {
      tells: Box::new(tells),
      is_color: picker.is_some_and(|picker| picker.picks == Picks::Color),
      date: Signal::new(date(picks, value)),
      month: Signal::new(month(value)),
      time: Signal::new(time(value.split('T').next_back().unwrap_or_default())),
      color: Signal::new(Color::parse(value).unwrap_or(Color::new(0, 0, 0, 255))),
    }
  }

  pub fn gives(&self, chosen: Chosen) {
    (self.tells)(Some(chosen));
  }

  fn gives_value(&self, value: String) {
    self.gives(Chosen::Value(value));
  }

  /// In a color picker nothing says that one is done, so what is chosen is given as it is closed.
  pub fn closes(&self) {
    match self.is_color {
      true => self.gives_value(self.color.get_untracked().to_hex()),
      false => (self.tells)(None),
    }
  }

  pub fn drawn(self: &Arc<Self>, ctx: &mut Ctx, picker: &Picker) -> Element {
    match picker.picks {
      Picks::Date | Picks::Week | Picks::DateTime => self.days(ctx, picker),
      Picks::Month => self.months(ctx, picker),
      Picks::Time => self.hours(ctx, picker),
      Picks::Color => {
        let suggested = picker.suggested.iter().filter_map(|color| Color::parse(color));
        let colors = ColorPicker::new(self.color.clone())
          .alpha(false)
          .bare(true)
          .swatches(suggested);
        panel(colors).into()
      }
    }
  }

  fn button(self: &Arc<Self>, button: Button, id: &str, does: impl Fn(&Self) + Send + Sync + 'static) -> Button {
    let own = self.clone();
    button.size(ButtonSize::Sm).id(id).on_click(move |_| does(&own))
  }

  fn clears(self: &Arc<Self>, words: &Words, picker: &Picker) -> Option<Button> {
    let clears = || {
      let clear = plain(&words.t("browser.picker.clear"));
      self.button(clear, "browser-picker-clear", |own| own.gives_value(String::new()))
    };
    picker.can_be_empty.then(clears)
  }

  fn days(self: &Arc<Self>, ctx: &mut Ctx, picker: &Picker) -> Element {
    let (words, picks) = (Words::of(ctx), picker.picks);
    let limit = |text: &Option<String>| text.as_deref().and_then(|text| date(picks, text));
    let (least, most) = (limit(&picker.min), limit(&picker.max));
    let most = most.map(|day| match picks {
      Picks::Week => day.add_days(6),
      _ => day,
    });
    let steps = picker.clone();
    let mut days = Calendar::new(self.date.clone())
      .autofocus(true)
      .week_numbers(picks == Picks::Week)
      .disabled_days(move |day| !is_a_step(&steps, day));
    if let Some(least) = least {
      days = days.min(least);
    }
    if let Some(most) = most {
      days = days.max(most);
    }
    // As wide as what is in it: the panel would take all the width that a footer asks for.
    let foot = Row::new()
      .align_items(Alignment::Center)
      .spacing(Space::Sm)
      .with_children(self.clears(&words, picker));
    let foot = if picks == Picks::DateTime {
      let done = quiet(&words.t("browser.picker.done"));
      let done = self.button(done, "browser-picker-done", |own| {
        let day = own.date.get_untracked().unwrap_or_else(Date::today);
        let time = own.time.get_untracked();
        let time = time.unwrap_or_else(|| Time::now().without_seconds());
        own.gives_value(format!("{day}T{}", written(time)));
      });
      foot.child(self.clock(&words, picker).mount(ctx)).child(done)
    } else {
      let write = move |day: Date| match picks {
        Picks::Week => week_of(day),
        _ => day.to_string(),
      };
      let today = Date::today();
      let can_be = today.clamp_to(least, most) == today && is_a_step(picker, today);
      let own = self.clone();
      days = days.on_choose(move |day: Date| own.gives_value(write(day)));
      let now = plain(&words.t("browser.picker.today")).disabled(!can_be);
      foot.child(self.button(now, "browser-picker-today", move |own| own.gives_value(write(today))))
    };
    days.footer(foot).mount(ctx)
  }

  fn months(self: &Arc<Self>, ctx: &mut Ctx, picker: &Picker) -> Element {
    let words = Words::of(ctx);
    let mut months = MonthPicker::optional(self.month.clone());
    if let Some(least) = picker.min.as_deref().and_then(month) {
      months = months.min(least);
    }
    if let Some(most) = picker.max.as_deref().and_then(month) {
      months = months.max(most);
    }
    let own = self.clone();
    let months = months.on_change(move |month: Option<YearMonth>| {
      if let Some(month) = month {
        own.gives_value(month.to_string());
      }
    });
    Column::new()
      .spacing(Space::Sm)
      .child(months.mount(ctx))
      .with_children(self.clears(&words, picker))
      .into()
  }

  fn clock(&self, words: &Words, picker: &Picker) -> TimePicker<Option<Time>> {
    let of_day = |text: &Option<String>| text.as_deref().filter(|text| !text.contains('T')).and_then(time);
    let mut clock = TimePicker::optional(self.time.clone());
    if let Some(least) = of_day(&picker.min) {
      clock = clock.min(least);
    }
    if let Some(most) = of_day(&picker.max) {
      clock = clock.max(most);
    }
    // The step of a page is in seconds. Without one it takes every minute, of which each fifth is offered.
    let minutes = picker.step.map_or(5.0, |step| step / 60.0).clamp(1.0, 60.0);
    clock.step(minutes).label(&words.t("browser.picker.time"))
  }

  fn hours(self: &Arc<Self>, ctx: &mut Ctx, picker: &Picker) -> Element {
    let (words, own) = (Words::of(ctx), self.clone());
    let clock = self
      .clock(&words, picker)
      .inline(true)
      .on_submit(move |time: Option<Time>| {
        if let Some(time) = time {
          own.gives_value(written(time));
        }
      });
    // Where the hours stand below the field already, its button opens nothing.
    let clock = clock.style(TimePickerPart::Trigger, |button| button.cursor(CursorIcon::Default));
    let done = quiet(&words.t("browser.picker.done"));
    let done = self.button(done, "browser-picker-done", |own| match own.time.get_untracked() {
      Some(time) => own.gives_value(written(time)),
      None => own.closes(),
    });
    let foot = Row::new()
      .spacing(Space::Sm)
      .with_children(self.clears(&words, picker))
      .child(done);
    panel(clock.mount(ctx)).child(foot).into()
  }
}

/// The others bring one of their own.
fn panel(holds: impl Into<Element>) -> Column {
  Column::new()
    .padding(Space::Md)
    .spacing(Space::Sm)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .border(edge(Shade::Edge))
    .box_shadow(ShadowStyle::Md)
    .child(holds)
}

fn month(text: &str) -> Option<YearMonth> {
  let (year, month) = text.split_once('-')?;
  YearMonth::new(year.parse().ok()?, month.parse().ok()?)
}

/// The Monday of `2026-W52`.
fn week(text: &str) -> Option<Date> {
  let (year, week) = text.split_once("-W")?;
  // The fourth of January is always in the first week.
  let first = Date::new(year.parse().ok()?, 1, 4)?.start_of_week(Weekday::Monday);
  Some(first.add_days((week.parse::<i64>().ok()? - 1) * 7))
}

/// HTML allows parts of a second.
fn time(text: &str) -> Option<Time> {
  text.split('.').next()?.parse().ok()
}

fn date(picks: Picks, text: &str) -> Option<Date> {
  match picks {
    Picks::Week => week(text),
    Picks::DateTime => text.split('T').next()?.parse().ok(),
    _ => text.parse().ok(),
  }
}

/// With seconds only where there are some.
fn written(time: Time) -> String {
  let text = time.to_string();
  text.strip_suffix(":00").map(str::to_owned).unwrap_or(text)
}

fn week_of(date: Date) -> String {
  let (year, week) = date.iso_week();
  format!("{year:04}-W{week:02}")
}

/// The steps of a page are counted from the least that it takes, and else from the first of January 1970.
fn is_a_step(picker: &Picker, day: Date) -> bool {
  let days = match picker.picks {
    Picks::Date => picker.step.unwrap_or(1.0),
    Picks::Week => picker.step.unwrap_or(1.0) * 7.0,
    _ => 1.0,
  };
  let days = days.max(1.0) as i64;
  let from = picker.min.as_deref().and_then(|min| date(picker.picks, min));
  let week = |day: Date| day.start_of_week(Weekday::Monday).unix_days();
  match (picker.picks, from) {
    (Picks::Week, Some(from)) => (week(day) - week(from)) % days == 0,
    // The first week of 1970 begins on Monday, 29 December 1969.
    (Picks::Week, None) => (week(day) + 3) % days == 0,
    (_, from) => (day.unix_days() - from.map_or(0, Date::unix_days)) % days == 0,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn day(text: &str) -> Date {
    text.parse().unwrap()
  }

  #[test]
  fn browser_picker_reads_and_writes_as_html_does() {
    assert_eq!(week("2026-W53"), Some(day("2026-12-28")));
    assert_eq!(week("2021-W01"), Some(day("2021-01-04")));
    assert_eq!(week_of(day("2027-01-01")), "2026-W53");
    assert_eq!(month("2026-12"), YearMonth::new(2026, 12));
    assert_eq!(date(Picks::DateTime, "2026-12-24T13:30"), Some(day("2026-12-24")));
    for (text, back) in [("13:30", "13:30"), ("13:30:15", "13:30:15"), ("09:05:00.000", "09:05")] {
      assert_eq!(time(text).map(written).as_deref(), Some(back));
    }
  }

  #[test]
  fn browser_picker_offers_no_day_that_the_page_does_not_take() {
    let of = |picks, min: Option<&str>, step| Picker {
      picks,
      value: String::new(),
      min: min.map(str::to_owned),
      max: None,
      step,
      suggested: Arc::default(),
      can_be_empty: true,
    };
    let weekly = of(Picks::Date, Some("2026-12-03"), Some(7.0));
    assert!(is_a_step(&weekly, day("2026-12-24")) && !is_a_step(&weekly, day("2026-12-25")));
    let second = of(Picks::Week, Some("2026-W50"), Some(2.0));
    assert!(is_a_step(&second, day("2026-12-27")) && !is_a_step(&second, day("2026-12-17")));
    assert!(is_a_step(&of(Picks::Date, None, None), day("1960-01-01")));
  }
}
