use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::IconSize;
use lurq::components::Row;
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonPart, ButtonSize, MenuKeys, Recipe};
use simpleharness_link::goal::{Check, Run};
use simpleharness_link::visible::written_out;

use crate::agent_menu::name_field;
use crate::clock::Clock;
use crate::controls::{icon_button, plain, quiet, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::{self, Handle, Line as _, Menu, item, menu};
use crate::pane::in_one_line;
use crate::rows::{LEAST_OF_A_NAME, cut};
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, even_digits, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const HIGH: f32 = 44.0;
const CHECKS: f32 = 300.0;
const MORE: f32 = 320.0;
const WIDEST_CHECK: f32 = 220.0;
const WIDEST_WITH_FOLDER: f32 = 320.0;
const LEAST_OF_A_CHECK: f32 = 60.0;
const MINUTE: u64 = 60_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  AtWork { time: Worked, said: Option<Arc<str>> },
  WaitsForOthers { time: Worked },
  WaitsForYou,
  Checking,
  Paused,
  Reached { after: u64, judged: Option<Judged> },
  StandsStill { why: Arc<str>, can_go_on: bool },
}

/// All in milliseconds, and `since` since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Worked {
  pub before: u64,
  pub since: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
  pub model: String,
  /// 0 if nobody has said it.
  pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Pause,
  GoOn,
  Change,
  End,
  LooksForCommands,
  CheckWith(Check),
}

pub type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

#[derive(Clone)]
pub struct GoalLine {
  pub id: Arc<str>,
  pub condition: String,
  pub stands: Stands,
  pub check: Check,
  pub commands: Arc<[Run]>,
  pub can_change: bool,
  /// Made once, in `create`: a new one in each `render` would render the line each time.
  pub on_press: OnPress,
}

impl PartialEq for GoalLine {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.condition, &self.stands) == (&other.id, &other.condition, &other.stands)
      && (&self.check, &self.commands, self.can_change) == (&other.check, &other.commands, other.can_change)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<GoalLine> for Element {
  fn from(goal: GoalLine) -> Self {
    Element::component_keyed::<Line>(goal.id.clone(), goal)
  }
}

impl GoalLine {
  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }

  fn is_over(&self) -> bool {
    matches!(self.stands, Stands::Reached { .. })
  }

  fn can_pause(&self) -> bool {
    matches!(
      self.stands,
      Stands::AtWork { .. } | Stands::WaitsForOthers { .. } | Stands::WaitsForYou | Stands::Checking
    )
  }

  fn can_go_on(&self) -> bool {
    matches!(
      self.stands,
      Stands::Paused | Stands::StandsStill { can_go_on: true, .. }
    )
  }

  fn symbol(&self) -> Element {
    let (name, shade) = match &self.stands {
      Stands::AtWork { .. } | Stands::WaitsForOthers { .. } => ("target", Shade::Soft),
      Stands::WaitsForYou => ("target", Shade::Attention),
      Stands::Checking => ("loader-circle", Shade::Soft),
      Stands::Paused => ("pause", Shade::Soft),
      Stands::Reached { judged: None, .. } => ("circle-check", Shade::Added),
      Stands::Reached { judged: Some(_), .. } => ("circle-check", Shade::Soft),
      Stands::StandsStill { .. } => ("circle-alert", Shade::Attention),
    };
    let symbol = icon(name).size(IconSize::Sm).color(shade);
    match self.stands {
      Stands::Checking => symbol.spin(true).into(),
      _ => symbol.into(),
    }
  }
}

struct Line {
  checks: Handle,
  more: Handle,
  keys: MenuKeys,
  is_another: Signal<bool>,
  typed: Signal<String>,
  pause: ElementRef,
  go_on: ElementRef,
}

impl Component for Line {
  type Props = GoalLine;

  fn create(ctx: &mut Ctx) -> Self {
    let (checks, more) = (Handle::new(ctx), Handle::new(ctx));
    let on_press = ctx.props::<GoalLine>().on_press.clone();
    let is_another = ctx.signal(false);
    ctx.on_effect({
      let (checks, more, is_another) = (checks.clone(), more.clone(), is_another.clone());
      move || match checks.is_open() || more.is_open() {
        true => on_press(Press::LooksForCommands),
        false => set(&is_another, false),
      }
    });
    Self {
      checks,
      more,
      keys: MenuKeys::new(ElementRef::new()),
      is_another,
      typed: ctx.signal(String::new()),
      pause: ElementRef::new(),
      go_on: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let goal = ctx.props::<GoalLine>().clone();
    let words = Words::of(ctx);
    self.leads_the_focus_on(ctx, &goal);
    let condition = Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
      .child(
        cut(&in_one_line(&goal.condition), Type::Label)
          .name()
          .color(Shade::Text),
      );
    let note = Note {
      stands: goal.stands.clone(),
      check: goal.check.clone(),
    };
    let checks = self.checks(ctx, &words, &goal);
    let turns = self.turns(ctx, &words, &goal);
    let ends = self.ends(ctx, &words, &goal);
    Row::new()
      .id(goal.id.clone())
      .width(ALL)
      .height(HIGH)
      .padding_left(Space::Md)
      .padding_right(Space::Xs)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .describe("a11y_name", words.t("goal.goal"))
      .child(goal.symbol())
      .child(condition)
      .child(Element::component_keyed::<Says>("says", note))
      .with_children(checks)
      .with_children(turns)
      .child(ends)
  }
}

impl Line {
  /// "Pause" and "Go on" take the place of each other, and the focus would go with the one that goes.
  fn leads_the_focus_on(&self, ctx: &Ctx, goal: &GoalLine) {
    let has = |button: &ElementRef| button.focus_signal().get_untracked();
    if goal.can_go_on() && has(&self.pause) {
      ctx.focus(&self.go_on);
    } else if goal.can_pause() && has(&self.go_on) {
      ctx.focus(&self.pause);
    }
  }

  fn turns(&self, ctx: &mut Ctx, words: &Words, goal: &GoalLine) -> Option<Element> {
    if goal.can_pause() {
      let button = icon_button("pause", &words.t("goal.pause")).ref_element(self.pause.clone());
      Some(pressed(ctx, goal, "pause", button, Press::Pause))
    } else if goal.can_go_on() {
      let button = quiet(&words.t("goal.go_on"))
        .size(ButtonSize::Sm)
        .style(ButtonPart::Label, |label| label.typography(Type::Label))
        .ref_element(self.go_on.clone());
      let button = pressed(ctx, goal, "go-on", button, Press::GoOn);
      Some(Row::new().flex_shrink(0.0).child(button).into())
    } else {
      None
    }
  }

  fn ends(&self, ctx: &mut Ctx, words: &Words, goal: &GoalLine) -> Element {
    if !goal.can_pause() && goal.stands != Stands::Paused {
      let label = if goal.is_over() { "common.close" } else { "goal.end" };
      return pressed(ctx, goal, "end", icon_button("x", &words.t(label)), Press::End);
    }
    let button = icon_button("ellipsis", &words.t("goal.more")).id(goal.part("more"));
    let button = self.more.on(button).mount(ctx);
    let does = |press: Press| {
      let on_press = goal.on_press.clone();
      move || on_press(press.clone())
    };
    let mut shown = above(menu(&self.more).id(goal.part("more-menu")).width(MORE));
    if self.more.is_open() {
      let change = item(&words.t("goal.change")).id(goal.part("change"));
      shown = shown.item(match goal.can_change {
        true => change.on_select(does(Press::Change)),
        false => change.unavailable(&words.t("goal.box_is_used")),
      });
      if goal.stands == Stands::Checking {
        let line = item(&words.t("goal.check_otherwise")).id(goal.part("check-otherwise"));
        let choices = menu(&self.checks).id(goal.part("checks-menu")).width(CHECKS);
        shown = shown.opens(line, choices.items(choices_of(words, goal)));
      }
      shown = shown.item(
        item(&words.t("goal.end"))
          .id(goal.part("end"))
          .on_select(does(Press::End)),
      );
    }
    Row::new().flex_shrink(0.0).child(button).child(shown).into()
  }

  fn checks(&self, ctx: &mut Ctx, words: &Words, goal: &GoalLine) -> Option<Element> {
    // Its words say already with what it is checked just now.
    if goal.is_over() || goal.stands == Stands::Checking {
      return None;
    }
    let (says, of) = match &goal.check {
      Check::ByModel => (words.t("goal.model"), Type::Label),
      Check::Command(run) => (in_full(words, run), Type::Code),
    };
    let shade = if self.checks.is_open() {
      Shade::Text
    } else {
      Shade::Soft
    };
    let button = plain(&says)
      .id(goal.part("check"))
      .size(ButtonSize::Sm)
      .trailing(icon("chevron-down").size(IconSize::Xs).color(Shade::Soft))
      .style(ButtonPart::Root, |root| {
        root.padding_x(Space::Xs).gap(Space::Xs).radius(Radius::Md)
      })
      .style(ButtonPart::Label, move |label| label.typography(of))
      .rules(
        &Recipe::new()
          .base(ButtonPart::Root, move |root| root.foreground(shade))
          .hovered(ButtonPart::Root, |root| root.foreground(Shade::Text)),
      )
      .tooltip(tip(&words.t_args("goal.checked_with", [("check", &*says)])));
    let button = self.checks.on(button).mount(ctx);
    let mut shown = above(menu(&self.checks).id(goal.part("checks-menu")).width(CHECKS));
    if self.checks.is_open() {
      shown = match self.is_another.get() {
        true => self.another(words, shown, goal),
        false => {
          let is_another = self.is_another.clone();
          let another = item(&words.t("goal.another"))
            .id(goal.part("check-another"))
            .keeps_open(true)
            .on_select(move || set(&is_another, true));
          shown.lines(choices_of(words, goal)).item(another)
        }
      };
    }
    let widest = match &goal.check {
      Check::Command(Run { folder: Some(_), .. }) => WIDEST_WITH_FOLDER,
      _ => WIDEST_CHECK,
    };
    let shown = Row::new()
      .max_width(widest)
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_CHECK))
      .child(button)
      .child(shown);
    Some(shown.into())
  }

  fn another(&self, words: &Words, shown: Menu, goal: &GoalLine) -> Menu {
    let typed = self.typed.with(|typed| typed.trim().to_owned());
    let back = {
      let is_another = self.is_another.clone();
      move || set(&is_another, false)
    };
    let field = name_field(&words.t("goal.command"), &self.typed, &self.keys).id(&goal.part("command"));
    let shown = shown.page("another", back).keeps_focus(&self.keys).child(field);
    if typed.is_empty() {
      return shown;
    }
    let says = words.t_args("goal.check_with", [("command", in_one_line(&typed))]);
    let on_press = goal.on_press.clone();
    let takes = item(&says)
      .id(goal.part("check-typed"))
      .on_select(move || on_press(Press::CheckWith(Check::Command(Run::in_folder_of_chat(typed.clone())))));
    shown.separator().item(takes)
  }
}

fn pressed(ctx: &mut Ctx, goal: &GoalLine, name: &str, button: Button, press: Press) -> Element {
  let (id, on_press) = (goal.part(name), goal.on_press.clone());
  let hears = Keys::of(ctx)
    .presses()
    .clone()
    .once(&id, move || on_press(press.clone()));
  button.id(id).on_click(hears).mount(ctx)
}

fn above(menu: Menu) -> Menu {
  menu
    .placement(Placement::TopEnd)
    .offset(0.0, Space::Sm.px() + Space::Xs.px())
}

fn choices_of(words: &Words, goal: &GoalLine) -> Vec<lurq::ui::MenuItem> {
  let takes = |check: Check| {
    let on_press = goal.on_press.clone();
    move || on_press(Press::CheckWith(check.clone()))
  };
  let by_model = item(&words.t("goal.by_model"))
    .id(goal.part("check-by-model"))
    .checked(goal.check == Check::ByModel)
    .on_select(takes(Check::ByModel));
  let chosen = match &goal.check {
    Check::Command(run) => Some(run),
    Check::ByModel => None,
  };
  let is_chosen = |run: &Run| chosen.is_some_and(|chosen| chosen.looks_like(run));
  let is_missing = !goal.commands.iter().any(is_chosen);
  let commands = chosen.filter(|_| is_missing).into_iter().chain(&*goal.commands);
  let commands = commands.enumerate().map(|(at, run)| {
    let line = item(&in_one_line(&run.command))
      .id(goal.part(&format!("check-{at}")))
      .key(in_full(words, run))
      .state(menu::CODE, true)
      .checked(is_chosen(run))
      .on_select(takes(Check::Command(run.clone())));
    match &run.folder {
      Some(folder) => line.named(&in_one_line(folder)),
      None => line,
    }
  });
  [by_model].into_iter().chain(commands).collect()
}

fn in_full(words: &Words, run: &Run) -> Arc<str> {
  let command = in_one_line(&run.command);
  match &run.folder {
    Some(folder) => words.t_args(
      "goal.command_in",
      [("command", command), ("folder", in_one_line(folder))],
    ),
    None => command.into(),
  }
}

#[derive(Clone, PartialEq)]
struct Note {
  stands: Stands,
  check: Check,
}

/// By itself, because the time goes on with each minute.
struct Says {
  clock: Clock,
}

impl Component for Says {
  type Props = Note;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Note { stands, check } = ctx.props::<Note>().clone();
    let words = Words::of(ctx);
    let with_time = |time: &Worked, says: Option<Arc<str>>| {
      let time = self.so_far(&words, time);
      match says {
        Some(says) => words.t_args("goal.time_and", [("time", time), ("says", says)]),
        None => time,
      }
    };
    let (says, shade) = match &stands {
      Stands::AtWork { time, said } => (with_time(time, said.clone()), Shade::Soft),
      Stands::WaitsForOthers { time } => (with_time(time, Some(words.t("goal.waits_for_others"))), Shade::Soft),
      Stands::WaitsForYou => (words.t("goal.waits_for_you"), Shade::Attention),
      Stands::Checking => {
        let says = match &check {
          Check::ByModel => words.t("goal.judging"),
          Check::Command(run) => words.t_args("goal.checking_with", [("command", in_full(&words, run))]),
        };
        (says, Shade::Soft)
      }
      Stands::Paused => (words.t("goal.paused"), Shade::Soft),
      Stands::Reached { after, judged: None } => {
        let time = words.took(whole_minutes(*after));
        (words.t_args("goal.reached", [("time", time)]), Shade::Soft)
      }
      Stands::Reached {
        judged: Some(judged), ..
      } => {
        let model = written_out(&judged.model);
        (words.t_args("goal.reached_as_judged", [("model", model)]), Shade::Soft)
      }
      Stands::StandsStill { why, .. } => (why.clone(), Shade::Attention),
    };
    let shown = Row::new()
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
      .describe("a11y_role", "status")
      .child(even_digits(cut(&says, Type::Label).color(shade)));
    match &stands {
      Stands::Reached {
        judged: Some(judged), ..
      } => tip(&about(&words, judged)).mount(ctx, shown),
      _ => shown.into(),
    }
  }
}

impl Says {
  fn so_far(&self, words: &Words, time: &Worked) -> Arc<str> {
    let now = self.clock.by_the_minute();
    let since = time.since.map_or(0, |since| now.saturating_sub(since));
    match time.before + since {
      worked if worked < MINUTE => words.t("goal.less_than_a_minute"),
      worked => words.took(whole_minutes(worked)),
    }
  }
}

fn whole_minutes(millis: u64) -> u64 {
  if millis < MINUTE {
    millis
  } else {
    millis / MINUTE * MINUTE
  }
}

fn about(words: &Words, judged: &Judged) -> Arc<str> {
  let model = written_out(&judged.model);
  if judged.tokens == 0 {
    return words.t_args("goal.can_be_wrong", [("model", model)]);
  }
  let tokens = words.number(usize::try_from(judged.tokens).unwrap_or(usize::MAX));
  words.t_args("goal.can_be_wrong_with", [("model", &*model), ("tokens", &*tokens)])
}
