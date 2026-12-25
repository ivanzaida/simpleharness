mod typed;

use std::sync::Arc;
use std::time::Duration;

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Placement, Timeout};
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent, TextInputEvent};
use lurq::components::{Column, Row, Text, TextInput, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::{TextAlign, TextStyle};
use lurq::node::{CursorIcon, Element};
use lurq::ui::{ButtonPart, ButtonSize, MenuItemPart};
use simpleharness_link::later::{Every, First, Times, When};

use self::typed::{time_typed, written};
use crate::clock::Clock;
use crate::controls::{edge, edge_in_focus, icon_button, main};
use crate::i18n::{Part, Words};
use crate::menu::{DIVIDER, Handle, Line, Menu, item, menu, note, trouble};
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::local;
use crate::words::planned::time_of_day;

const MENU: f32 = 260.0;
/// With a part of one more day, by which one knows that there are others.
const HIGHEST_LIST: f32 = 232.0;
const DAYS: i32 = 31;
const TIME_FIELD: f32 = 64.0;
const MINUTES_FIELD: f32 = 40.0;
const BETWEEN: f32 = Space::Xxs.px();
const ABOVE_THE_DAY: f32 = height::ROW + 3.0 * Space::Xs.px() + DIVIDER + 2.0 * BETWEEN;
const HIGHEST_PAGE: f32 = 226.0;
const NEAR_THE_BUTTON: f32 = Space::Md.px() + Space::Xxs.px();

const USUAL: Time = Time::constant(9, 0, 0, 0);
const IN_AN_HOUR: u32 = 60;
const LEAST_MINUTES: u32 = 5;
const USUAL_MINUTES: &str = "30";
const MOST_DIGITS: usize = 5;
/// Whoever types "18:30" has typed "1" before, and is told nothing of what is wrong with that.
const SETTLES: Duration = Duration::from_millis(800);

#[derive(Clone)]
pub struct SendLater {
  pub id: Arc<str>,
  /// The menu stands above it, for what is sent is to be seen meanwhile.
  pub above: ElementRef,
  /// Gets the focus if this goes while the focus is in it.
  pub then: ElementRef,
  /// Of the planned message that is changed. For another one it needs another key.
  pub times: Option<Times>,
  pub is_disabled: bool,
  /// Made once, in `create`.
  pub on_send: Arc<dyn Fn(When) + Send + Sync>,
}

impl PartialEq for SendLater {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.times, self.is_disabled) == (&other.id, &other.times, other.is_disabled)
      && Arc::ptr_eq(&self.on_send, &other.on_send)
  }
}

impl From<SendLater> for Element {
  fn from(later: SendLater) -> Self {
    Element::component_keyed::<Later>(later.id.clone(), later)
  }
}

#[derive(Clone)]
struct Chosen {
  clock: Clock,
  day: Signal<Date>,
  time: Signal<String>,
  every: Signal<Option<Every>>,
  minutes: Signal<String>,
}

enum Wrong {
  NoTime,
  Over(Date, Time),
}

impl Chosen {
  fn new(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      day: ctx.signal(Date::default()),
      time: ctx.signal(String::new()),
      every: ctx.signal(None),
      minutes: ctx.signal(String::new()),
    }
  }

  fn begins_with(&self, times: Option<&Times>) {
    let zone = self.clock.zone();
    let today = local(self.clock.now(), &zone).date();
    let day = match times {
      Some(times) => local(times.next, &zone).date(),
      None => today.tomorrow().unwrap_or(today),
    };
    let time = times.and_then(|times| time_typed(&times.clock)).unwrap_or(USUAL);
    let every = times.and_then(|times| times.every);
    self.day.set(day);
    self.time.set(written(time));
    self.every.set(every);
    self.minutes.set(match every {
      Some(Every::Minutes(minutes)) => minutes.to_string(),
      _ => USUAL_MINUTES.to_owned(),
    });
  }

  fn minutes_typed(&self) -> Option<u32> {
    let minutes = self.minutes.with(|minutes| minutes.trim().parse().ok())?;
    (minutes >= LEAST_MINUTES).then_some(minutes)
  }

  fn when(&self, now: u64, zone: &TimeZone) -> Result<When, Wrong> {
    let (day, every) = (self.day.get(), self.every.get());
    let time = self.time.with(|time| time_typed(time)).ok_or(Wrong::NoTime)?;
    let begins = day.to_datetime(time).to_zoned_datetime(zone.clone());
    let is_put_off = every == Some(Every::Weekday) && matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
    let is_over = begins.is_ok_and(|begins| begins.timestamp() <= local(now, zone).timestamp());
    if is_over && !is_put_off {
      return Err(Wrong::Over(day, time));
    }
    Ok(When {
      first: at(day, time),
      every,
    })
  }
}

fn at(day: Date, time: Time) -> First {
  First::At(day.to_datetime(time).strftime("%Y-%m-%dT%H:%M").to_string())
}

struct Later {
  focus: FocusHandle,
  then: ElementRef,
  handle: Handle,
  days: Handle,
  repeats: Handle,
  is_at_another: Signal<bool>,
  chosen: Chosen,
  /// Nothing is said of what is typed while that goes on.
  is_settled: Signal<bool>,
  settles: Timeout,
  time: TextInputController,
  minutes: TextInputController,
}

impl Component for Later {
  type Props = SendLater;

  fn create(ctx: &mut Ctx) -> Self {
    let is_settled = ctx.signal(true);
    let settles = {
      let is_settled = is_settled.clone();
      ctx.create_timeout(SETTLES, move || set(&is_settled, true))
    };
    Self {
      focus: ctx.focus_handle(),
      then: ctx.props::<SendLater>().then.clone(),
      handle: Handle::new(ctx),
      days: Handle::new(ctx),
      repeats: Handle::new(ctx),
      is_at_another: ctx.signal(false),
      chosen: Chosen::new(ctx),
      is_settled,
      settles,
      time: TextInputController::new(),
      minutes: TextInputController::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let later = ctx.props::<SendLater>().clone();
    let words = Words::of(ctx);
    let is_open = self.handle.is_open();
    let button = icon_button("clock", &words.t("send_later.send_later"))
      .id(&*later.id)
      .disabled(later.is_disabled);
    let button = match is_open {
      true => button.style(ButtonPart::Root, |root| {
        root.background(Shade::Raised2).foreground(Shade::Text)
      }),
      false => button,
    };
    let button = self.handle.on(button).mount(ctx);
    let mut menu = menu(&self.handle).id(later.part("menu")).width(MENU);
    if is_open {
      menu = menu
        .placement(Placement::TopStart)
        .offset(0.0, self.away(ctx, &later.above));
      menu = match self.is_at_another.get() {
        true => self.at_another(ctx, &words, menu, &later),
        false => self.usual(&words, menu, &later),
      };
    }
    Column::new().child(button).child(menu)
  }

  fn on_unmounted(&self) {
    let has_focus = self.handle.button().focus_signal().get_untracked();
    if has_focus || self.handle.is_open_or_still_drawn() {
      self.focus.focus(&self.then);
    }
  }
}

impl SendLater {
  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }
}

impl Later {
  fn away(&self, ctx: &Ctx, above: &ElementRef) -> f32 {
    let (button, above) = (self.handle.button().bounds(), above.bounds());
    let has_room = above.y - Space::Sm.px() - ctx.window().title_bar_inset() - Space::Sm.px() >= HIGHEST_PAGE;
    match has_room {
      true => button.y - above.y + Space::Sm.px(),
      false => NEAR_THE_BUTTON,
    }
  }

  fn usual(&self, words: &Words, menu: Menu, later: &SendLater) -> Menu {
    let (now, zone) = (self.chosen.clock.by_the_minute(), self.chosen.clock.zone());
    let in_an_hour = local(now + u64::from(IN_AN_HOUR) * 60_000, &zone);
    let today = local(now, &zone).date();
    let tomorrow = today.tomorrow().unwrap_or(today);
    let sends = |first: First| {
      let on_send = later.on_send.clone();
      move || {
        on_send(When {
          first: first.clone(),
          every: None,
        });
      }
    };
    let another = {
      let (chosen, times) = (self.chosen.clone(), later.times.clone());
      let (is_at_another, is_settled) = (self.is_at_another.clone(), self.is_settled.clone());
      move || {
        chosen.begins_with(times.as_ref());
        set(&is_settled, true);
        set(&is_at_another, true);
      }
    };
    menu
      .item(
        item(&words.t("send_later.in_an_hour"))
          .id(later.part("hour"))
          .detail(&time_of_day(&in_an_hour))
          .on_select(sends(First::InMinutes(IN_AN_HOUR))),
      )
      .item(
        item(&words.t_args("send_later.tomorrow", [("time", written(USUAL))]))
          .id(later.part("tomorrow"))
          .detail(&words.weekday(tomorrow))
          .on_select(sends(at(tomorrow, USUAL))),
      )
      .item(
        item(&words.t("send_later.at_another"))
          .id(later.part("another"))
          .opens()
          .keeps_open(true)
          .on_select(another),
      )
  }

  fn at_another(&self, ctx: &mut Ctx, words: &Words, menu: Menu, later: &SendLater) -> Menu {
    let clock = &self.chosen.clock;
    let (now, zone) = (clock.by_the_minute(), clock.zone());
    let today = local(now, &zone).date();
    let when = self.chosen.when(now, &zone);
    let is_settled = self.is_settled.get();
    let wrong = when.as_ref().err().filter(|_| is_settled);
    let sends = {
      let (chosen, handle, on_send) = (self.chosen.clone(), self.handle.clone(), later.on_send.clone());
      let is_settled = self.is_settled.clone();
      Arc::new(move || {
        set(&is_settled, true);
        let (now, zone) = (chosen.clock.now(), chosen.clock.zone());
        if let Ok(when) = chosen.when(now, &zone) {
          handle.close();
          on_send(when);
        }
      })
    };
    let back = {
      let is_at_another = self.is_at_another.clone();
      move || set(&is_at_another, false)
    };
    let value = |label: &str, says: &str, id: &str| {
      item(&words.t(label))
        .id(later.part(id))
        .detail(says)
        .style(MenuItemPart::Detail, |detail| detail.foreground(Shade::Text))
    };
    let day = self.chosen.day.get();
    let day = value("send_later.day", &words.name_of_day(day, today), "day");
    let repeat = value(
      "send_later.repeat",
      &says_how_often(words, self.chosen.every.get()),
      "repeat",
    );
    let time = Row::new()
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceBetween)
      .on_mouse_down(|event: MouseEvent| {
        // Every press that the menu hears of ends the typing.
        if event.button == MouseButton::Left {
          event.stop_propagation();
        }
      })
      .child(
        Text::new(&words.t("send_later.time"))
          .variant(Type::Label)
          .color(Shade::Soft),
      )
      .child(self.time_field(ctx, words, later, wrong.is_some(), &sends));
    let below = match wrong {
      None => note(&words.t("send_later.only_if_on")),
      Some(Wrong::NoTime) => trouble(&words.t("send_later.no_time")),
      Some(Wrong::Over(day, time)) => {
        let (day, now) = (words.name_of_day(*day, today), time_of_day(&local(now, &zone)));
        let values = [("day", &*day), ("time", &written(*time)), ("now", &now)];
        trouble(&words.t_args("send_later.over", values))
      }
    };
    let below = Column::new()
      .id(later.part("says"))
      .describe("a11y_role", "status")
      .child(below);
    let send = main(&words.t("send_later.send_later"))
      .size(ButtonSize::Sm)
      .id(later.part("send"))
      .disabled(when.is_err())
      .on_click(move |_| sends());
    let send = Row::new()
      .justify(Justify::End)
      .padding(Space::Xs)
      .child(send.mount(ctx));
    let begins = BeginsIn {
      field: self.time.element_ref().clone(),
      typed_in: self.handle.is_typed_in.clone(),
    };
    let begins = Element::component_keyed::<Begins>("begins", begins);
    let days = self.days(words, later, today);
    let repeats = self.repeats(ctx, words, later);
    menu
      .back(ctx, &later.part("back"), &words.t("send_later.another"), [begins], back)
      .opens(day, days)
      .child(time)
      .opens(repeat, repeats)
      .child(below)
      .child(send)
  }

  fn days(&self, words: &Words, later: &SendLater, today: Date) -> Menu {
    let list = menu(&self.days)
      .id(later.part("days"))
      .width(MENU)
      .highest(HIGHEST_LIST)
      .offset(0.0, ABOVE_THE_DAY);
    if !self.days.is_open() {
      return list;
    }
    let chosen = self.chosen.day.get();
    let days = (0..DAYS).filter_map(|after| {
      let day = today.checked_add(jiff::Span::new().days(after)).ok()?;
      let (handle, chosen_day) = (self.days.clone(), self.chosen.day.clone());
      let name = match after {
        0 | 1 => words.name_of_day(day, today),
        _ => words.weekday(day),
      };
      let line = item(&name)
        .id(later.part(&format!("day-{after}")))
        .key(day.to_string())
        .detail(&words.date(day))
        .checked(day == chosen)
        .keeps_open(true)
        .on_select(move || {
          chosen_day.set(day);
          handle.close();
        });
      Some(line)
    });
    list.items(days)
  }

  fn repeats(&self, ctx: &mut Ctx, words: &Words, later: &SendLater) -> Menu {
    let list = menu(&self.repeats)
      .id(later.part("repeats"))
      .width(MENU)
      .offset(0.0, ABOVE_THE_DAY + 2.0 * (height::ROW + BETWEEN));
    if !self.repeats.is_open() {
      return list;
    }
    let chosen = self.chosen.every.get();
    let choice = |every: Option<Every>, id: &str| {
      let (handle, chosen_every) = (self.repeats.clone(), self.chosen.every.clone());
      item(&says_how_often(words, every))
        .id(later.part(id))
        .checked(every == chosen)
        .keeps_open(true)
        .on_select(move || {
          chosen_every.set(every);
          handle.close();
        })
    };
    let is_wrong = self.chosen.minutes_typed().is_none() && self.is_settled.get();
    let takes = {
      let (handle, chosen, is_settled) = (self.repeats.clone(), self.chosen.clone(), self.is_settled.clone());
      Arc::new(move || {
        set(&is_settled, true);
        if let Some(minutes) = chosen.minutes_typed() {
          chosen.every.set(Some(Every::Minutes(minutes)));
          handle.close();
        }
      })
    };
    let field = self.minutes_field(ctx, words, later, is_wrong, &takes);
    let mut field = Some(field);
    let parts = words.t_parts("send_later.every_so_many");
    let parts = parts.into_iter().filter_map(|part| match part {
      Part::Text(text) => Some(Text::new(text.trim()).variant(Type::Label).color(Shade::Text).into()),
      Part::Place(_) => field.take().map(Element::from),
    });
    let minutes = Row::new()
      .id(later.part("every-so-many"))
      .height(height::ROW)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .cursor(CursorIcon::Pointer)
      .on_mouse_down(|event: MouseEvent| {
        if event.button == MouseButton::Left {
          event.stop_propagation();
        }
      })
      .on_click(move |_: MouseEvent| takes())
      .with_children(parts.collect::<Vec<Element>>());
    let list = list
      .item(choice(None, "never"))
      .item(choice(Some(Every::Day), "every-day"))
      .item(choice(Some(Every::Weekday), "every-weekday"))
      .child(minutes);
    match is_wrong {
      true => list.child(trouble(&words.t("send_later.too_often"))),
      false => list,
    }
  }

  fn time_field(
    &self,
    ctx: &Ctx,
    words: &Words,
    later: &SendLater,
    is_wrong: bool,
    sends: &Arc<impl Fn() + Send + Sync + 'static>,
  ) -> TextInput {
    let time = self.chosen.time.clone();
    let field = Field {
      id: later.part("time"),
      label: words.t("send_later.time"),
      text: time.clone(),
      controller: &self.time,
      width: TIME_FIELD,
      is_wrong,
      typed_in: &self.handle,
    };
    let (up, down) = (self.days.button().clone(), self.repeats.button().clone());
    let (moves, typed_in) = (self.focus.clone(), self.handle.is_typed_in.clone());
    let leads = move |event: &KeyboardEvent| {
      // Until then no line can have the focus.
      set(&typed_in, false);
      moves.focus(if event.key == "ArrowUp" { &up } else { &down });
    };
    self.field(ctx, field, sends).on_key_down(leaves_with(leads)).on_blur({
      let (typed_in, is_settled) = (self.handle.is_typed_in.clone(), self.is_settled.clone());
      move || {
        set(&typed_in, false);
        set(&is_settled, true);
        if let Some(typed) = time.with_untracked(|time| time_typed(time)) {
          set(&time, written(typed));
        }
      }
    })
  }

  fn minutes_field(
    &self,
    ctx: &Ctx,
    words: &Words,
    later: &SendLater,
    is_wrong: bool,
    takes: &Arc<impl Fn() + Send + Sync + 'static>,
  ) -> TextInput {
    let field = Field {
      id: later.part("minutes"),
      label: words.t("send_later.minutes"),
      text: self.chosen.minutes.clone(),
      controller: &self.minutes,
      width: MINUTES_FIELD,
      is_wrong,
      typed_in: &self.repeats,
    };
    let ends_typing = {
      let typed_in = self.repeats.is_typed_in.clone();
      move |event: KeyboardEvent| {
        if event.focus_within && matches!(&*event.key, "ArrowUp" | "ArrowDown") {
          set(&typed_in, false);
        }
      }
    };
    self
      .field(ctx, field, takes)
      .on_key_down(ends_typing)
      .on_input(|event: TextInputEvent| {
        let is_number = event.new_value.bytes().all(|byte| byte.is_ascii_digit());
        if !is_number || event.new_value.len() > MOST_DIGITS {
          event.prevent_default();
        }
      })
      // The row takes a press for its choice.
      .on_click(|event: MouseEvent| event.stop_propagation())
      .on_blur({
        let (typed_in, is_settled) = (self.repeats.is_typed_in.clone(), self.is_settled.clone());
        move || {
          set(&typed_in, false);
          set(&is_settled, true);
        }
      })
  }

  fn field(&self, ctx: &Ctx, field: Field<'_>, enters: &Arc<impl Fn() + Send + Sync + 'static>) -> TextInput {
    let (at_rest, focused) = match field.is_wrong {
      true => (Shade::Attention, Shade::Attention),
      false => (Shade::Edge, Shade::Focus),
    };
    let look = ctx.theme();
    let style = TextStyle {
      color: look.palette_color(Shade::Text),
      ..look.typography_style(Type::Label)
    };
    let (enters, typed_in, pressed_in) = (
      enters.clone(),
      field.typed_in.is_typed_in.clone(),
      field.typed_in.is_typed_in.clone(),
    );
    let (is_settled, settles) = (self.is_settled.clone(), self.settles.clone());
    TextInput::new(field.text)
      .single_line()
      .controller(field.controller.clone())
      .select_on_focus(true)
      .text_style(style)
      .text_align(TextAlign::Right)
      .cursor(CursorIcon::Text)
      .width(field.width)
      .height(height::PANE_BUTTON)
      .padding_horizontal(Space::Xs)
      .rounded(Radius::Md)
      .background(Shade::Frame)
      .border(edge(at_rest))
      .focus_visible(move |style| style.outline(edge_in_focus(focused)))
      .tab_index(0)
      .describe("a11y_role", "textbox")
      .describe("a11y_name", field.label)
      .describe("a11y_invalid", if field.is_wrong { "true" } else { "false" })
      .on_input(move |_: TextInputEvent| {
        set(&typed_in, true);
        set(&is_settled, false);
        settles.restart();
      })
      .on_mouse_down(move |_: MouseEvent| set(&pressed_in, true))
      .on_key_down(move |event: KeyboardEvent| {
        let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
        let is_own = event.focus_within && !event.composing && !event.default_prevented();
        if is_own && is_plain && event.key == "Enter" {
          event.stop_propagation();
          event.prevent_default();
          enters();
        }
      })
      .id(field.id)
  }
}

struct Field<'a> {
  id: String,
  label: Arc<str>,
  text: Signal<String>,
  controller: &'a TextInputController,
  width: f32,
  is_wrong: bool,
  /// Unless this knows of it, lurq gives the focus to each line that the pointer comes over.
  typed_in: &'a Handle,
}

/// By itself a field of lurq takes the arrow keys for its caret.
fn leaves_with(
  leads: impl Fn(&KeyboardEvent) + Send + Sync + 'static,
) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
  move |event: KeyboardEvent| {
    let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
    let is_arrow = matches!(&*event.key, "ArrowUp" | "ArrowDown");
    if event.focus_within && is_plain && is_arrow && !event.composing {
      event.stop_propagation();
      event.prevent_default();
      leads(&event);
    }
  }
}

fn says_how_often(words: &Words, every: Option<Every>) -> Arc<str> {
  let whole = |number: u32| usize::try_from(number).unwrap_or(usize::MAX);
  match every {
    None => words.t("send_later.never"),
    Some(Every::Day) => words.t("send_later.every_day"),
    Some(Every::Weekday) => words.t("send_later.every_weekday"),
    Some(Every::Minutes(minutes)) if minutes > 0 && minutes.is_multiple_of(60) => {
      words.t_count("send_later.every_hours", whole(minutes / 60))
    }
    Some(Every::Minutes(minutes)) => words.t_count("send_later.every_minutes", whole(minutes)),
  }
}

#[derive(Clone)]
struct BeginsIn {
  field: ElementRef,
  typed_in: Signal<bool>,
}

impl PartialEq for BeginsIn {
  fn eq(&self, other: &Self) -> bool {
    self.typed_in.id() == other.typed_in.id()
  }
}

/// A page of a menu gives the focus to what comes first in it, and that is the way back.
struct Begins;

impl Component for Begins {
  type Props = BeginsIn;

  fn create(ctx: &mut Ctx) -> Self {
    let BeginsIn { field, typed_in } = ctx.props::<BeginsIn>().clone();
    set(&typed_in, true);
    ctx.focus(&field);
    Self
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Row::new()
  }
}
