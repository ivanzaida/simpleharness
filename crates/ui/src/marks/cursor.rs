use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use lurq::animation::{Animation, Easing, Keyframes, KeyframesId, StepPosition, Transition};
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Row, Stack, Svg};
use lurq::core::Ref;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::border::BorderRadius;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use lurq::node::transform::Transform2D;
use lurq::svg::SvgData;
use simpleharness_link::settings::Theme;

use super::frame::{Line, lines};
use super::{Colours, FAINT, theme};
use crate::controls::{edge, symbol};
use crate::theme::{Radius, Shade, Space, icon};
use crate::words::agent_symbol;

const ALL: Dimension = Dimension::Pct(100.0);

const ARROW: &str = include_str!("../../marks/arrow.svg");
const ARROW_SIDE: f32 = 24.0;
const BEFORE_THE_TIP: f32 = 4.0;
const SHADOW_BELOW: f32 = 2.0;
const SHADOW_BLUR: f32 = 6.0;

const BADGE_FROM_THE_TIP: f32 = 17.0;
const BADGE: f32 = 24.0;
const IN_BADGE: f32 = 5.0;

const HOLDS: f32 = 14.0;
const DISC: f32 = 12.0;
const OUTER_RING: f32 = 34.0;
const INNER_RING: f32 = 20.0;
const OUTER_IS_SEEN: f32 = 0.5;

const SPREADS: KeyframesId = KeyframesId::new(2);
const STANDS: KeyframesId = KeyframesId::new(3);
const RINGS_LAST: Duration = Duration::from_millis(500);

const SHORTEST_GLIDE: f32 = 100.0;
const LONGEST_GLIDE: f32 = 250.0;
const MILLIS_PER_PIXEL: f32 = 0.2;

/// It fills what it stands in, and `at` is a point in there. It goes only where it is told, so one whose point stays the same
/// can be moved together with what it stands in.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
  pub agent: Arc<str>,
  pub does: Does,
  pub at: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
  Moves,
  /// A press is new if its number is not that of the agent's last one, also at the same place. One that the cursor is mounted
  /// with is not new: it was played before.
  Presses(u64),
  Types,
  Scrolls,
  Holds,
  Waits,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
  pub left: f32,
  pub top: f32,
  pub right: f32,
  pub bottom: f32,
}

impl Reach {
  pub const fn width(self) -> f32 {
    self.left + self.right
  }

  pub const fn height(self) -> f32 {
    self.top + self.bottom
  }
}

impl Cursor {
  /// Each is a whole number of pixels at 125, 150 and 200 percent as well.
  pub const REACH_AROUND_TIP: Reach = Reach {
    left: 20.0,
    top: 20.0,
    right: 60.0,
    bottom: 44.0,
  };

  /// Its tip is there so long after the first frame that was told of `to`. It is there at once from one point of a drag to the
  /// next, as the pointer of Windows under it is, and with the animations of Windows off.
  pub fn glide(from: (f32, f32), to: (f32, f32)) -> Duration {
    let far = (to.0 - from.0).hypot(to.1 - from.1);
    if far == 0.0 {
      return Duration::ZERO;
    }
    let millis = (SHORTEST_GLIDE + far * MILLIS_PER_PIXEL).min(LONGEST_GLIDE);
    Duration::from_secs_f32(millis / 1000.0)
  }
}

impl From<Cursor> for Element {
  fn from(cursor: Cursor) -> Self {
    Element::component::<DrawnCursor>(cursor)
  }
}

#[derive(Clone)]
struct Press {
  number: u64,
  at: (f32, f32),
  after: Duration,
  spreads: bool,
}

#[derive(Default)]
struct Kept {
  shown: Option<Cursor>,
  last_numbers: HashMap<Arc<str>, u64>,
  presses: u64,
  last_press: Option<Press>,
}

impl Kept {
  fn goes_on(&mut self, cursor: &Cursor, is_still: bool) -> Duration {
    let before = self.shown.replace(cursor.clone());
    let glide = match &before {
      Some(before) if before.does == Does::Holds && cursor.does == Does::Holds => Duration::ZERO,
      Some(before) if !is_still => Cursor::glide(before.at, cursor.at),
      _ => Duration::ZERO,
    };
    // Once the animations are switched on again, lurq would play rings that are still there from their beginning.
    if is_still && self.last_press.as_ref().is_some_and(|press| press.spreads) {
      self.last_press = None;
    }
    if let Does::Presses(number) = cursor.does {
      let is_new = self.last_numbers.insert(cursor.agent.clone(), number) != Some(number);
      if is_new && before.is_some() {
        self.presses += 1;
        self.last_press = Some(Press {
          number: self.presses,
          at: cursor.at,
          after: glide,
          spreads: !is_still,
        });
      }
    }
    glide
  }
}

struct DrawnCursor {
  kept: Ref<Kept>,
}

impl Component for DrawnCursor {
  type Props = Cursor;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      kept: ctx.create_ref(Kept::default()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let cursor = ctx.props::<Cursor>().clone();
    let (is_still, theme) = (ctx.reduced_motion(), theme(ctx));
    let colours = Colours {
      agent: Shade::Strong.value(theme),
      ..Colours::of(&cursor.agent, theme)
    };
    let mut glide = Duration::ZERO;
    self.kept.update(|kept| glide = kept.goes_on(&cursor, is_still));
    let rings = self
      .kept
      .with(|kept| kept.last_press.as_ref().map(|press| rings(press, colours)));
    let reach = Cursor::REACH_AROUND_TIP;
    let (left, top) = (cursor.at.0 - reach.left, cursor.at.1 - reach.top);
    let mut goes = Stack::new()
      .key("goes")
      .absolute(0.0, 0.0, reach.width(), reach.height())
      .transform(Transform2D::translate(left, top))
      .opacity(if cursor.does == Does::Waits { FAINT } else { 1.0 })
      .with_children((cursor.does == Does::Holds).then(|| holds(colours)))
      .child(shadow(theme))
      .child(arrow(colours.agent, colours.contrast, 0.0))
      .child(badge(&cursor));
    if !is_still {
      goes = goes.transition(Transition::transform().duration(glide).easing(Easing::EASE_IN_OUT));
    }
    Stack::new()
      .size(ALL, ALL)
      .pointer_events_none()
      .with_children(rings)
      .child(goes)
  }
}

fn arrow(fill: Color, line: Color, below: f32) -> Svg {
  let (left, top) = (
    Cursor::REACH_AROUND_TIP.left - BEFORE_THE_TIP,
    Cursor::REACH_AROUND_TIP.top - BEFORE_THE_TIP,
  );
  let arrow = SvgData::from_str(ARROW).with_fill(fill).with_stroke(line);
  Svg::new(arrow).absolute(left, top + below, ARROW_SIDE, ARROW_SIDE)
}

/// Its line lies over its body, so one could see through both where they meet if the colour itself were not solid.
fn shadow(theme: Theme) -> Svg {
  let shade = Shade::Shadow.value(theme);
  let solid = shade.with_alpha(u8::MAX);
  arrow(solid, solid, SHADOW_BELOW)
    .blur(SHADOW_BLUR)
    .opacity(f32::from(shade.a()) / f32::from(u8::MAX))
}

fn holds(colours: Colours) -> Row {
  let (left, top) = (
    Cursor::REACH_AROUND_TIP.left - HOLDS / 2.0,
    Cursor::REACH_AROUND_TIP.top - HOLDS / 2.0,
  );
  let disc = Row::new()
    .size(ALL, ALL)
    .rounded(Radius::Full)
    .background(colours.agent);
  Row::new()
    .absolute(left, top, HOLDS, HOLDS)
    .padding((HOLDS - DISC) / 2.0)
    .rounded(Radius::Full)
    .background(colours.contrast)
    .child(disc)
}

fn badge(cursor: &Cursor) -> Row {
  let does = match cursor.does {
    Does::Moves | Does::Presses(_) => None,
    Does::Types => Some("keyboard"),
    Does::Scrolls => Some("chevrons-up-down"),
    Does::Holds => Some("move"),
    Does::Waits => Some("pause"),
  };
  let (left, top) = (
    Cursor::REACH_AROUND_TIP.left + BADGE_FROM_THE_TIP,
    Cursor::REACH_AROUND_TIP.top + BADGE_FROM_THE_TIP,
  );
  Row::new()
    .absolute_position(left, top)
    .height(BADGE)
    .padding_horizontal(IN_BADGE)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .rounded(Radius::Full)
    .background(Shade::Raised)
    .border(edge(Shade::Edge))
    .child(symbol(agent_symbol(&cursor.agent)).size(IconSize::Sm))
    .with_children(does.map(|does| icon(does).size(IconSize::Xs).color(Shade::Text)))
}

fn rings(press: &Press, colours: Colours) -> Stack {
  let ring = |side: f32| {
    let within = (OUTER_RING - side) / 2.0;
    lines(BorderRadius::all(side / 2.0), Line::Thin, colours).absolute(within, within, side, side)
  };
  let half = OUTER_RING / 2.0;
  let plays = match press.spreads {
    true => SPREADS,
    false => STANDS,
  };
  Stack::new()
    .key(format!("press-{}", press.number))
    .absolute(press.at.0 - half, press.at.1 - half, OUTER_RING, OUTER_RING)
    .opacity(0.0)
    .animation(Animation::new(plays).duration(RINGS_LAST).delay(press.after))
    .child(ring(OUTER_RING).opacity(OUTER_IS_SEEN))
    .child(ring(INNER_RING))
}

pub(crate) fn keyframes() -> [Keyframes; 2] {
  let spreads = Keyframes::new(SPREADS)
    .frame(0.0, |frame| {
      frame.opacity(1.0).scale(0.4).easing(Easing::EASE_OUT);
    })
    .frame(0.4, |frame| {
      frame.opacity(1.0).scale(1.0);
    })
    .frame(0.6, |frame| {
      frame.opacity(1.0).scale(1.0).easing(Easing::EASE_IN);
    })
    .frame(1.0, |frame| {
      frame.opacity(0.0).scale(1.0);
    });
  // In one step lurq draws no frame between the first and the last.
  let at_once = Easing::Steps {
    count: 1,
    position: StepPosition::JumpEnd,
  };
  let stands = Keyframes::new(STANDS)
    .frame(0.0, |frame| {
      frame.opacity(1.0).easing(at_once);
    })
    .frame(1.0, |frame| {
      frame.opacity(1.0);
    });
  [spreads, stands]
}
