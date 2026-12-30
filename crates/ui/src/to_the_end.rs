use std::sync::Arc;
use std::time::Duration;

use lurq::animation::{Animation, AnimationFillMode, Easing, Keyframes, KeyframesId, Transition};
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Row, Stack};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::ui::{ButtonPart, ButtonSize, FADE_IN, FADE_OUT};
use simpleharness_link::visible::written_out;

use crate::controls::icon_button;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::marks::{Colours, theme};
use crate::theme::{Radius, Shade, Space, height, icon};

const SIDE: f32 = height::LINE;
const DOT: f32 = 8.0 / 3.0;
const BETWEEN_DOTS: f32 = 2.0;
const MARK: f32 = Space::Sm.px();
const MARK_FROM_THE_RIGHT: f32 = 1.0;

const AFTER_THE_DOT_BEFORE: Duration = Duration::from_millis(160);
const PASSES_OVER: Duration = Duration::from_millis(160);

const BRIGHTENS: KeyframesId = KeyframesId::new(4);
const GROWS: KeyframesId = KeyframesId::new(5);
const HOPS: KeyframesId = KeyframesId::new(6);

/// The third dot begins 0.32 s after the first and still has to come to rest within it.
const AT_ITS_MOST: f32 = 0.3;
const AT_REST: f32 = 0.6;

#[derive(Clone)]
pub struct ToTheEnd {
  pub id: Arc<str>,
  pub works: Option<Arc<str>>,
  pub has_new_answer: bool,
  /// Made once, in `create`: a new one in each `render` would render the button each time.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for ToTheEnd {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.works, self.has_new_answer) == (&other.id, &other.works, other.has_new_answer)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<ToTheEnd> for Element {
  fn from(button: ToTheEnd) -> Self {
    Element::component_keyed::<Drawn>(button.id.clone(), button)
  }
}

impl ToTheEnd {
  fn says(&self, words: &Words) -> Arc<str> {
    let agent = self.works.as_deref().map(written_out);
    match (agent, self.has_new_answer) {
      (None, false) => words.t("to_the_end.at_rest"),
      (None, true) => words.t("to_the_end.answered"),
      (Some(agent), false) => words.t_args("to_the_end.works", [("agent", agent)]),
      (Some(agent), true) => words.t_args("to_the_end.answered_and_works", [("agent", agent)]),
    }
  }
}

struct Drawn {
  is_under_the_pointer: Signal<bool>,
}

impl Component for Drawn {
  type Props = ToTheEnd;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_under_the_pointer: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<ToTheEnd>().clone();
    let is_still = ctx.reduced_motion();
    let on_press = shown.on_press.clone();
    let button = icon_button("arrow-down", &shown.says(&Words::of(ctx)))
      .size(ButtonSize::Md)
      .style(ButtonPart::Root, |root| {
        root
          .background(Shade::Raised)
          .foreground(Shade::Text)
          .border(Border::inside(1.0, Shade::Edge))
          .radius(Radius::Full)
          .shadow(ShadowStyle::Md)
      })
      // The arrow that is seen lies over it, for it fades.
      .style(ButtonPart::Icon, |part| part.opacity(0.0))
      .id(shown.id.clone())
      .on_click(Keys::of(ctx).presses().once(&shown.id, move || on_press()))
      .mount(ctx);
    // Whoever is about to press sees where it leads.
    let works = shown.works.as_deref().filter(|_| !self.is_under_the_pointer.get());
    let arrow = Row::new()
      .child(icon("arrow-down").color(Shade::Text))
      .opacity(if works.is_some() { 0.0 } else { 1.0 })
      .transition(Transition::opacity().duration(PASSES_OVER));
    let dots = works.map(|agent| dots_over_the_button(agent, is_still));
    let mark = shown.has_new_answer.then(|| {
      Row::new()
        .absolute(SIDE - MARK - MARK_FROM_THE_RIGHT, 0.0, MARK, MARK)
        .rounded(Radius::Full)
        .background(Shade::Link)
        .pointer_events_none()
    });
    let points = |is_there| {
      let is_under_the_pointer = self.is_under_the_pointer.clone();
      move || is_under_the_pointer.set(is_there)
    };
    Stack::new()
      .size(SIDE, SIDE)
      .on_mouse_enter(points(true))
      .on_mouse_leave(points(false))
      .overflow_visible()
      .presence()
      .child(button)
      .child(over_the_button("arrow").child(arrow))
      .with_children(dots)
      .with_children(mark)
  }
}

fn over_the_button(key: &'static str) -> Row {
  Row::new()
    .key(key)
    .absolute(0.0, 0.0, SIDE, SIDE)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .pointer_events_none()
}

const HIGH_AT_WORK: f32 = 20.0;
const DOT_AT_WORK: f32 = 3.0;
const BETWEEN_THOSE_AT_WORK: f32 = 2.5;
const HOP: f32 = 3.0;

pub(crate) fn dots(agent: Arc<str>) -> Element {
  Element::component_keyed::<Dots>("dots", agent)
}

/// By itself, or each word of the line would have them begin anew.
struct Dots;

impl Component for Dots {
  type Props = Arc<str>;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (colours, is_still) = (Colours::of(ctx.props::<Arc<str>>(), theme(ctx)), ctx.reduced_motion());
    let dots = (0..3).map(|before| {
      let dot = Row::new()
        .size(DOT_AT_WORK, DOT_AT_WORK)
        .rounded(Radius::Full)
        .background(colours.agent);
      match is_still {
        true => dot,
        false => dot.animation(goes_round(HOPS, 1200).delay(AFTER_THE_DOT_BEFORE * before)),
      }
    });
    Row::new()
      .height(HIGH_AT_WORK)
      .flex_shrink(0.0)
      .overflow_visible()
      .align_items(Alignment::Center)
      .spacing(BETWEEN_THOSE_AT_WORK)
      // While they move they stand lower, for each only hops up.
      .padding_top(if is_still { 0.0 } else { HOP })
      .with_children(dots)
  }
}

fn dots_over_the_button(agent: &str, is_still: bool) -> Row {
  let dots = (0..3).map(|before| {
    let dot = Row::new().size(DOT, DOT).rounded(Radius::Full).background(Shade::Text);
    match is_still {
      true => dot,
      false => dot.animation(moves(agent).delay(AFTER_THE_DOT_BEFORE * before)),
    }
  });
  let dots = over_the_button("dots").spacing(BETWEEN_DOTS).with_children(dots);
  if is_still {
    return dots;
  }
  let fades = |frames| Animation::new(frames).duration(PASSES_OVER);
  dots
    .animation(fades(FADE_IN).plays_with_parent(false))
    .exit_animation(fades(FADE_OUT))
}

fn moves(agent: &str) -> Animation {
  let (frames, round) = match agent {
    "Codex" => (BRIGHTENS, 1200),
    "Claude Code" => (GROWS, 1400),
    _ => (HOPS, 1200),
  };
  goes_round(frames, round)
}

fn goes_round(frames: KeyframesId, round: u64) -> Animation {
  Animation::new(frames)
    .duration_ms(round)
    .easing(Easing::EASE_IN_OUT)
    .fill_mode(AnimationFillMode::Backwards)
    .infinite()
}

pub(crate) fn keyframes() -> [Keyframes; 3] {
  let round = |id, (rest, most): (Pose, Pose)| {
    [(0.0, rest), (AT_ITS_MOST, most), (AT_REST, rest), (1.0, rest)]
      .into_iter()
      .fold(Keyframes::new(id), |frames, (at, pose)| {
        frames.frame(at, |frame| {
          frame.opacity(pose.opacity).scale(pose.scale).translate(0.0, -pose.up);
        })
      })
  };
  let pose = |opacity, scale, up| Pose { opacity, scale, up };
  [
    round(BRIGHTENS, (pose(0.3, 1.0, 0.0), pose(1.0, 1.0, 0.0))),
    round(GROWS, (pose(0.35, 0.7, 0.0), pose(1.0, 1.25, 0.0))),
    round(HOPS, (pose(0.45, 1.0, 0.0), pose(1.0, 1.0, HOP))),
  ]
}

#[derive(Clone, Copy)]
struct Pose {
  opacity: f32,
  scale: f32,
  up: f32,
}
