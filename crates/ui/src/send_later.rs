mod choice;

use std::sync::Arc;

use jiff::ZonedDateTime;
use jiff::civil::{Date, Time};
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Placement};
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::{ButtonPart, ButtonSize, MenuItemPart};
use simpleharness_link::later::{Every, First, Times, When};

use self::choice::{Choice, USUAL, at, written};
use crate::clock::Clock;
use crate::controls::{icon_button, main};
use crate::i18n::Words;
use crate::menu::{Handle, Line, Menu, item, menu, note, trouble};
use crate::signals::set;
use crate::theme::{Shade, Space};
use crate::time_list::{self, TimeList, time_list};
use crate::words::local;
use crate::words::planned::time_of_day;

const MENU: f32 = 260.0;
const DAYS: i32 = 31;
const HIGHEST_PAGE: f32 = 205.0;
/// Six days and a part of the next one, by which one knows that there are others.
const HIGHEST_DAYS: f32 = 204.0;
const FOUR_LINES: f32 = 120.0;
const NEAR_THE_BUTTON: f32 = Space::Md.px() + Space::Xxs.px();

const IN_AN_HOUR: u32 = 60;
const REPEATS: [Option<Every>; 7] = [
  None,
  Some(Every::Day),
  Some(Every::Weekday),
  Some(Every::Minutes(120)),
  Some(Every::Minutes(60)),
  Some(Every::Minutes(30)),
  Some(Every::Minutes(10)),
];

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
  choice: Signal<Choice>,
  /// What of it stands in no list has a row there until the menu closes.
  began: Signal<Choice>,
  /// The clock of Windows can be set between two minutes, and then only a press finds out that the time is over.
  looks_again: Signal<u32>,
}

impl Chosen {
  fn new(ctx: &mut Ctx) -> Self {
    let clock = Clock::of(ctx);
    let usual = Choice::begins_with(None, &local(clock.now(), &clock.zone()));
    Self {
      clock,
      choice: ctx.signal(usual),
      began: ctx.signal(usual),
      looks_again: ctx.signal(0),
    }
  }

  fn begins_with(&self, times: Option<&Times>) {
    let choice = Choice::begins_with(times, &self.now());
    self.began.set(choice);
    self.choice.set(choice);
  }

  fn now(&self) -> ZonedDateTime {
    local(self.clock.now(), &self.clock.zone())
  }

  fn takes(&self, change: impl FnOnce(&mut Choice)) {
    self.choice.update(|choice| {
      change(choice);
      *choice = choice.or_the_next_five(&self.now());
    });
  }

  fn repeats(&self, every: Option<Every>) {
    let was_over = self.choice.get_untracked().is_over(&self.now());
    match was_over {
      true => self.choice.update(|choice| choice.every = every),
      false => self.takes(|choice| choice.every = every),
    }
  }

  fn when(&self) -> Option<When> {
    let choice = self.choice.get_untracked();
    let is_over = choice.is_over(&self.now());
    if is_over {
      self.looks_again.update(|looks| *looks += 1);
    }
    (!is_over).then(|| choice.when())
  }
}

struct Later {
  focus: FocusHandle,
  then: ElementRef,
  handle: Handle,
  days: Handle,
  times: TimeList,
  repeats: Handle,
  send: ElementRef,
  is_at_another: Signal<bool>,
  chosen: Chosen,
  on_time: Arc<dyn Fn(Time) + Send + Sync>,
}

impl Component for Later {
  type Props = SendLater;

  fn create(ctx: &mut Ctx) -> Self {
    let chosen = Chosen::new(ctx);
    let on_time = {
      let chosen = chosen.clone();
      Arc::new(move |time| chosen.takes(|choice| choice.time = time))
    };
    Self {
      focus: ctx.focus_handle(),
      then: ctx.props::<SendLater>().then.clone(),
      handle: Handle::new(ctx),
      days: Handle::new(ctx),
      times: TimeList::new(ctx),
      repeats: Handle::new(ctx),
      send: ElementRef::new(),
      is_at_another: ctx.signal(false),
      chosen,
      on_time,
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
      let (chosen, times, is_at_another) = (self.chosen.clone(), later.times.clone(), self.is_at_another.clone());
      move || {
        chosen.begins_with(times.as_ref());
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
    self.chosen.looks_again.get();
    let now = local(clock.by_the_minute(), &clock.zone());
    let (today, choice) = (now.date(), self.chosen.choice.get());
    let is_over = choice.is_over(&now);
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
    let day = value("send_later.day", &words.name_of_day(choice.day, today), "day");
    let time = value("send_later.time", &written(choice.time), "time");
    let repeat = value("send_later.repeat", &says_how_often(words, choice.every), "repeat");
    let below = match is_over {
      false => note(&words.t("send_later.only_if_on")),
      true => {
        let (day, time) = (words.name_of_day(choice.day, today), written(choice.time));
        trouble(&words.t_args("send_later.over", [("day", &*day), ("time", &time)]))
      }
    };
    let below = Column::new()
      .id(later.part("says"))
      .describe("a11y_role", "status")
      .child(below);
    let sends = {
      let (chosen, handle, on_send) = (self.chosen.clone(), self.handle.clone(), later.on_send.clone());
      move || {
        if let Some(when) = chosen.when() {
          handle.close();
          on_send(when);
        }
      }
    };
    let send = main(&words.t("send_later.send_later"))
      .size(ButtonSize::Sm)
      .id(later.part("send"))
      .ref_element(self.send.clone())
      .disabled(is_over)
      .on_click(move |_| sends());
    let send = Row::new()
      .justify(Justify::End)
      .padding(Space::Xs)
      .child(send.mount(ctx));
    let stops = [
      self.handle.back_button(),
      self.days.button(),
      self.times.handle().button(),
      self.repeats.button(),
    ];
    let stops = stops.into_iter().chain((!is_over).then_some(&self.send)).cloned();
    menu
      .back(ctx, &later.part("back"), &words.t("send_later.another"), [], back)
      .begins_at(self.days.button())
      .tab_goes_round(stops)
      .opens(day, self.days(words, later, &now).enough_above(FOUR_LINES))
      .opens(time, self.times(later, &now).enough_above(FOUR_LINES))
      .opens(repeat, self.repeats(words, later).enough_above(FOUR_LINES))
      .child(below)
      .child(send)
  }

  fn days(&self, words: &Words, later: &SendLater, now: &ZonedDateTime) -> Menu {
    let list = menu(&self.days)
      .id(later.part("days"))
      .width(MENU)
      .highest(HIGHEST_DAYS);
    if !self.days.is_open() {
      return list;
    }
    let (today, choice, began) = (now.date(), self.chosen.choice.get(), self.chosen.began.get());
    let listed = (0..DAYS).filter_map(|after| today.checked_add(jiff::Span::new().days(after)).ok());
    let mut days: Vec<Date> = listed.collect();
    let others = [Some(began.day).filter(|day| *day > today), Some(choice.day)];
    let others: Vec<Date> = others.into_iter().flatten().filter(|day| !days.contains(day)).collect();
    days.extend(&others);
    days.sort_unstable();
    days.dedup();
    let days = days.into_iter().map(|day| {
      let after = (day - today).get_days();
      let is_over = day <= today && Choice { day, ..choice }.next_five(now).is_none();
      let name = match after {
        0 | 1 => words.name_of_day(day, today),
        _ => words.weekday(day),
      };
      let date = match others.contains(&day) {
        true => words.name_of_day(day, today),
        false => words.date(day),
      };
      let (handle, chosen) = (self.days.clone(), self.chosen.clone());
      item(&name)
        .id(later.part(&format!("day-{after}")))
        .key(day.to_string())
        .detail(&date)
        .checked(day == choice.day)
        .disabled(is_over)
        .keeps_open(true)
        .on_select(move || {
          chosen.takes(|choice| choice.day = day);
          handle.close();
        })
    });
    list.items(days)
  }

  fn times(&self, later: &SendLater, now: &ZonedDateTime) -> Menu {
    let (choice, began) = (self.chosen.choice.get(), self.chosen.began.get());
    let times = time_list::Times {
      chosen: choice.time,
      begins: choice.first_to_come(now),
      odd_minute: Some(began.time.minute()),
    };
    time_list(&self.times, &later.part("times"), times, &self.on_time)
  }

  fn repeats(&self, words: &Words, later: &SendLater) -> Menu {
    let list = menu(&self.repeats).id(later.part("repeats")).width(MENU);
    if !self.repeats.is_open() {
      return list;
    }
    let (chosen, began) = (self.chosen.choice.get().every, self.chosen.began.get().every);
    let mut all = REPEATS.to_vec();
    if !all.contains(&began) {
      let is_longer = |every: &Option<Every>| !matches!((every, began), (Some(Every::Minutes(every)), Some(Every::Minutes(began))) if *every < began);
      all.insert(all.iter().take_while(|every| is_longer(every)).count(), began);
    }
    list.items(all.into_iter().map(|every| {
      let id = match every {
        None => later.part("never"),
        Some(Every::Day) => later.part("every-day"),
        Some(Every::Weekday) => later.part("every-weekday"),
        Some(Every::Minutes(minutes)) => later.part(&format!("every-{minutes}")),
      };
      let (handle, own) = (self.repeats.clone(), self.chosen.clone());
      item(&says_how_often(words, every))
        .id(id)
        .checked(every == chosen)
        .keeps_open(true)
        .on_select(move || {
          own.repeats(every);
          handle.close();
        })
    }))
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
