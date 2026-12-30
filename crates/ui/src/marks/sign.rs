use std::sync::Arc;

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::{IconSize, ShadowStyle};
use lurq::components::{self, Row, Stack, Text};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, HitTestBehavior};
use lurq::ui::{Button, ButtonShape, ButtonSize};

use super::Reach;
use crate::controls::{edge, keyed, main, quiet, symbol};
use crate::i18n::{Part, Words, parts};
use crate::keys::IS_A_MAC;
use crate::rows::Mark;
use crate::theme::{Radius, Shade, Space, Type, icon};
use crate::words::{agent_symbol, in_one_line};

const ALL: Dimension = Dimension::Pct(100.0);
const HEIGHT: f32 = 36.0;
const AROUND_A_BUTTON: f32 = 4.0;
const IN_A_BUTTON: f32 = Space::Sm.px();
const GAP: f32 = Space::Sm.px();
const BETWEEN_WORDS: f32 = Space::Xs.px();
const LONGEST_NAME: f32 = 138.0;
const JOIN: [char; 2] = ['\u{200C}', '\u{200D}'];

#[derive(Clone)]
pub struct Sign {
  pub id: Arc<str>,
  pub agent: Arc<str>,
  pub says: Says,
  /// The one that has no button keeps its words, for nothing would be left.
  pub is_small: bool,
  /// Made once, in `create`: a new one in each `render` would render the sign each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
  Starts(Arc<str>),
  Uses(Arc<str>),
  UsesMonitors(usize),
  HasYourMouse,
  WaitsForYou,
  WaitsForTheMouseOf(Arc<str>),
  NeedsYourYes,
  Asks,
  Plans,
  WasStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Words,
  Stop,
  OpenChat,
}

impl PartialEq for Sign {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.agent, &self.says, self.is_small) == (&other.id, &other.agent, &other.says, other.is_small)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl Sign {
  pub const SHADOW: Reach = Reach {
    left: 24.0,
    top: 16.0,
    right: 24.0,
    bottom: 32.0,
  };

  pub fn size_without_shadow(&self, app: &App) -> (f32, f32) {
    let words = Words::of_app(app);
    let wide = |text: &str, of: Type| app.measure_text(text, &of.style()).width;
    let lead = self.lead();
    let mut width = lead.before() + lead.side();
    if self.has_words() {
      let pieces = self.pieces(app, &words);
      let widths = pieces.iter().map(|piece| wide(&piece.text, piece.of));
      width += GAP + widths.sum::<f32>() + BETWEEN_WORDS * (pieces.len() - 1) as f32;
    }
    width += match self.to_press(&words) {
      Some(button) => GAP + button.width(app) + AROUND_A_BUTTON,
      None => Space::Lg.px(),
    };
    (width.ceil(), HEIGHT)
  }

  pub fn width_from_stop(&self, app: &App) -> Option<f32> {
    let button = self.to_press(&Words::of_app(app))?;
    (button.press == Press::Stop).then(|| button.width(app) + AROUND_A_BUTTON)
  }

  /// A window that shows the sign and its shadow would take the presses beside the sign as well.
  pub fn shadow(&self, app: &App) -> Row {
    let (width, height) = self.size_without_shadow(app);
    let casts = Row::new()
      .size(width, height)
      .rounded(Radius::Full)
      .box_shadow(ShadowStyle::Md);
    Row::new()
      .size(ALL, ALL)
      .padding_start(Self::SHADOW.left)
      .padding_top(Self::SHADOW.top)
      .pointer_events_none()
      .child(casts)
  }

  fn has_words(&self) -> bool {
    !self.is_small || self.says == Says::WasStopped
  }

  fn to_press(&self, words: &Words) -> Option<ToPress> {
    let stop = |key| ToPress {
      press: Press::Stop,
      label: words.t("common.stop"),
      key,
    };
    match self.says {
      Says::Starts(_) | Says::Uses(_) | Says::UsesMonitors(_) | Says::WaitsForTheMouseOf(_) => Some(stop(None)),
      Says::HasYourMouse | Says::WaitsForYou => Some(stop(Some(words.t("keys.esc")))),
      Says::NeedsYourYes | Says::Asks | Says::Plans => Some(ToPress {
        press: Press::OpenChat,
        label: words.t("marks.open_chat"),
        key: None,
      }),
      Says::WasStopped => None,
    }
  }

  fn lead(&self) -> Lead {
    match self.says {
      Says::WaitsForYou | Says::WaitsForTheMouseOf(_) => Lead::Pause,
      Says::NeedsYourYes | Says::Asks | Says::Plans => Lead::Dot,
      _ if self.has_words() => Lead::Symbol,
      _ => Lead::SymbolInARing,
    }
  }

  fn sentence(&self, words: &Words, agent: &str, other: &str) -> Arc<str> {
    let agent = [("agent", agent)];
    let and = |name: &'static str| agent.into_iter().chain([(name, other)]);
    match self.says {
      Says::Starts(_) => words.t_args("marks.starts", and("app")),
      Says::Uses(_) => words.t_args("marks.uses", and("app")),
      Says::UsesMonitors(many) => words.t_count_args("marks.uses_monitors", many, agent),
      Says::HasYourMouse => words.t_args("marks.has_your_mouse", agent),
      Says::WaitsForYou if IS_A_MAC => words.t_args("marks.waits_for_you_on_a_mac", agent),
      Says::WaitsForYou => words.t_args("marks.waits_for_you", agent),
      Says::WaitsForTheMouseOf(_) => words.t_args("marks.waits_for_the_mouse", and("other")),
      Says::NeedsYourYes => words.t_args("marks.needs_your_yes", agent),
      Says::Asks => words.t_args("marks.asks", agent),
      Says::Plans => words.t_args("marks.plans", agent),
      Says::WasStopped => words.t_args("marks.was_stopped", agent),
    }
  }

  fn names(&self) -> (String, String) {
    let other = match &self.says {
      Says::Starts(name) | Says::Uses(name) | Says::WaitsForTheMouseOf(name) => in_one_line(name),
      _ => String::new(),
    };
    (in_one_line(&self.agent), other)
  }

  /// Each name stands apart, so that one that is written from the right turns nothing round but itself.
  fn pieces(&self, app: &App, words: &Words) -> Vec<Piece> {
    let (agent, other) = self.names();
    let other = short(app, other, Type::Label, LONGEST_NAME);
    // With the places for the names it still says where they are.
    let sentence = self.sentence(words, "{{agent}}", "{{other}}");
    let pieces = parts(&sentence).into_iter().map(|part| match part {
      Part::Place(name) if name == "agent" => Piece {
        text: agent.clone(),
        of: Type::Name,
        shade: Shade::Text,
      },
      Part::Place(_) => Piece::quiet(&other),
      Part::Text(text) => Piece::quiet(text.trim()),
    });
    pieces.filter(|piece| !piece.text.is_empty()).collect()
  }
}

struct ToPress {
  press: Press,
  label: Arc<str>,
  key: Option<Arc<str>>,
}

impl ToPress {
  fn width(&self, app: &App) -> f32 {
    let wide = |text: &str, of: Type| app.measure_text(text, &of.style()).width;
    let key = self.key.as_ref().map_or(0.0, |key| GAP + wide(key, Type::Caption));
    IN_A_BUTTON + wide(&self.label, Type::Name) + key + IN_A_BUTTON
  }
}

struct Piece {
  text: String,
  of: Type,
  shade: Shade,
}

impl Piece {
  fn quiet(text: &str) -> Self {
    Self {
      text: text.to_owned(),
      of: Type::Label,
      shade: Shade::Soft,
    }
  }
}

impl From<Piece> for Text {
  fn from(piece: Piece) -> Self {
    Text::new(&piece.text).variant(piece.of).color(piece.shade).nowrap()
  }
}

/// lurq would keep the room of the letter that does not fit any more, and the button would stand too far away.
pub(super) fn short(app: &App, name: String, of: Type, longest: f32) -> String {
  let fits = |text: &str| app.measure_text(text, &of.style()).width <= longest;
  if fits(&name) {
    return name;
  }
  let cut = |end: usize| format!("{}…", name[..end].trim_end().trim_end_matches(JOIN));
  let ends: Vec<usize> = name.char_indices().map(|(at, _)| at).collect();
  let many = ends.partition_point(|end| fits(&cut(*end)));
  cut(ends[many.saturating_sub(1)])
}

#[derive(Clone, Copy)]
enum Lead {
  Symbol,
  SymbolInARing,
  Pause,
  Dot,
}

impl Lead {
  fn side(self) -> f32 {
    match self {
      Self::Symbol => 16.0,
      Self::SymbolInARing => 24.0,
      Self::Pause => 14.0,
      Self::Dot => 8.0,
    }
  }

  fn before(self) -> f32 {
    match self {
      Self::SymbolInARing => 6.0,
      Self::Symbol | Self::Pause | Self::Dot => Space::Md.px(),
    }
  }

  fn drawn(self, agent: &str) -> Element {
    let of_the_agent = symbol(agent_symbol(agent));
    match self {
      Self::Symbol => of_the_agent.into(),
      Self::SymbolInARing => Stack::new()
        .size(self.side(), self.side())
        .stack_align(StackAlignment::Center)
        .child(icon("loader-circle").size(self.side()).color(Shade::Soft).spin(true))
        .child(of_the_agent.size(IconSize::Xs))
        .into(),
      Self::Pause => symbol("pause").size(IconSize::Sm).into(),
      Self::Dot => Mark::Needs.into(),
    }
  }
}

impl From<Sign> for Element {
  fn from(sign: Sign) -> Self {
    Element::component_keyed::<DrawnSign>(sign.id.clone(), sign)
  }
}

struct DrawnSign;

impl Component for DrawnSign {
  type Props = Sign;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let sign = ctx.props::<Sign>().clone();
    let (width, height) = sign.size_without_shadow(ctx.app_ref());
    let words = Words::of(ctx);
    let says = |press: Press| {
      let on_press = sign.on_press.clone();
      move |_| on_press(press)
    };
    let (agent, other) = sign.names();
    let lead = sign.lead();
    let sentence = sign.has_words().then(|| {
      Row::new()
        .spacing(BETWEEN_WORDS)
        .align_items(Alignment::Center)
        .with_children(sign.pieces(ctx.app_ref(), &words).into_iter().map(Text::from))
    });
    let to_the_chat = components::Button::empty()
      .id(format!("{}-words", sign.id))
      .flex(1.0)
      .height(ALL)
      .padding_start(lead.before())
      .spacing(GAP)
      .align_items(Alignment::Center)
      .focusable(false)
      .cursor(CursorIcon::Pointer)
      .describe("a11y_role", "button")
      .describe("a11y_name", sign.sentence(&words, &agent, &other))
      .on_click(says(Press::Words))
      .child(lead.drawn(&sign.agent))
      .with_children(sentence);
    let button = sign.to_press(&words).map(|ToPress { press, label, key }| {
      let (button, id): (Button, _) = match press {
        Press::OpenChat => (main(&label), "open"),
        Press::Stop | Press::Words => (quiet(&label), "stop"),
      };
      match key {
        Some(key) => keyed(button, &key),
        None => button,
      }
      .id(format!("{}-{id}", sign.id))
      .size(ButtonSize::Sm)
      .shape(ButtonShape::Pill)
      .focusable(false)
      .on_click(says(press))
    });
    Row::new()
      .id(sign.id.clone())
      .size(width, height)
      .padding_end(if button.is_some() { AROUND_A_BUTTON } else { 0.0 })
      .align_items(Alignment::Center)
      .rounded(Radius::Full)
      .background(Shade::Raised)
      .border(edge(Shade::Edge))
      .box_shadow(ShadowStyle::Md)
      .hit_test(HitTestBehavior::ContentOnly)
      .describe("a11y_role", "status")
      .child(to_the_chat)
      .with_children(button)
  }
}
