use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::app::theme::MotionDuration;
use lurq::components::{self, Column, Row, ScrollHorizontal, Text};
use lurq::core::{ElementRect, Signal};
use lurq::layout::Alignment;
use lurq::layout::render_list::GlyphCmd;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::{
  CODE, ON, Rename, chooser, field, growing, icon_button, input, main, menu_button, plain, quiet, scroll, secret,
  segments, split_button, switch, tip, working,
};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::theme::{Radius, Shade, Type};

use crate::support::Screen;

const SIZE: (u32, u32) = (900, 600);
const ALL: Dimension = Dimension::Pct(100.0);

fn shown(control: impl Into<Element>) -> Element {
  Column::new()
    .align_items(Alignment::Start)
    .padding(20.0)
    .child(control)
    .into()
}

fn alone<E: Into<Element>>(draws: impl Fn() -> E + Send + Sync + 'static) -> Screen {
  Screen::of(SIZE, move |_| shown(draws()))
}

#[track_caller]
fn about(is: f32, drawn: f32, what: &str) {
  assert!((is - drawn).abs() <= 1.0, "{what} is {is} and drawn {drawn}");
}

pub struct Paper(pub Screen);

pub struct Drawn {
  rects: Vec<Painted>,
  shadows: usize,
  fades: Vec<f32>,
  pub inks: Vec<(f32, f32, [u8; 3])>,
}

#[derive(Clone, Copy, Debug)]
struct Painted {
  at: ElementRect,
  fill: Color,
  corner: f32,
  line: f32,
  line_color: Color,
}

/// The colour of a letter goes to the graphics card as light, which is not what a theme has.
pub fn as_written(light: f32) -> u8 {
  let part = if light <= 0.003_130_8 {
    light * 12.92
  } else {
    1.055 * light.powf(1.0 / 2.4) - 0.055
  };
  (part * 255.0).round() as u8
}

#[derive(Clone)]
struct Draws(Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>);

impl PartialEq for Draws {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct Sheet;

impl Component for Sheet {
  type Props = Draws;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Draws(draws) = ctx.props::<Draws>().clone();
    draws(ctx)
  }
}

fn mounted(draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Element {
  Element::component::<Sheet>(Draws(Arc::new(draws)))
}

impl Paper {
  pub fn of<E: Into<Element>>(theme: Theme, draws: impl Fn() -> E + Send + Sync + 'static) -> Self {
    let mut screen = Screen::in_theme(theme, SIZE, move |_| shown(draws()));
    screen.hold_still();
    Self(screen)
  }

  pub fn read(&self) -> Drawn {
    let list = self.drawn();
    let (shadows, rects): (Vec<_>, Vec<_>) = list.rects.iter().partition(|rect| rect.shadow.is_some());
    let rects = rects.into_iter().map(|rect| Painted {
      at: ElementRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        relative_x: 0.0,
        relative_y: 0.0,
      },
      fill: rect.color,
      corner: rect.radii[0],
      line: rect.stroke[0],
      line_color: rect.stroke_color,
    });
    let is_seen = |glyph: &&GlyphCmd| !glyph.clip.active || glyph.x < glyph.clip.x + glyph.clip.width;
    let inks = list.glyphs.iter().filter(is_seen).map(|glyph| {
      let [red, green, blue, _] = glyph.color.map(as_written);
      (glyph.x, glyph.y, [red, green, blue])
    });
    Drawn {
      rects: rects.collect(),
      shadows: shadows.len(),
      fades: list.layers.iter().map(|layer| layer.opacity).collect(),
      inks: inks.collect(),
    }
  }

  pub fn lines(&self) -> Vec<ElementRect> {
    let rects = self.read().rects.into_iter();
    rects.filter(|rect| rect.line > 0.0).map(|rect| rect.at).collect()
  }

  pub fn shades_of(&self, theme: Theme) -> Vec<Shade> {
    let Drawn { rects, inks, .. } = self.read();
    let is_there = |shade: &Shade| {
      let color = shade.value(theme);
      let is_drawn = |rect: &Painted| rect.fill == color || rect.line > 0.0 && rect.line_color == color;
      rects.iter().any(is_drawn) || inks.iter().any(|(_, _, ink)| *ink == rgb(*shade, theme))
    };
    Shade::ALL.into_iter().filter(is_there).collect()
  }

  /// No shade of the one theme is one of the other as well.
  #[track_caller]
  pub fn follows_the_theme(&mut self) {
    self.hold_still();
    for (theme, other) in [
      (Theme::Dark, Theme::Light),
      (Theme::Light, Theme::Dark),
      (Theme::Dark, Theme::Light),
    ] {
      self.theme.set(theme);
      self.rest();
      assert!(self.shades_of(theme).len() > 2, "{theme:?}");
      assert_eq!(self.shades_of(other), [], "of the other theme, in {theme:?}");
    }
  }

  #[track_caller]
  fn painted(&mut self, id: &str, wider_by: f32) -> Vec<Painted> {
    let bounds = self.bounds(id);
    let is_near = |one: f32, other: f32| (one - other).abs() < 1.0;
    let mut rects = self.read().rects;
    rects.retain(|rect| {
      is_near(rect.at.x, bounds.x - wider_by)
        && is_near(rect.at.y, bounds.y - wider_by)
        && is_near(rect.at.width, bounds.width + 2.0 * wider_by)
        && is_near(rect.at.height, bounds.height + 2.0 * wider_by)
    });
    rects
  }

  #[track_caller]
  fn fill(&mut self, id: &str) -> Option<Color> {
    let painted = self.painted(id, 0.0);
    painted.iter().map(|rect| rect.fill).find(|fill| fill.a() > 0)
  }

  /// Of segments, whose own fill would lie over it.
  #[track_caller]
  fn mark(&mut self, theme: Theme) -> Painted {
    let places = self.bounds("places");
    let mut marks = self.read().rects;
    marks.retain(|rect| rect.fill == Shade::Raised2.value(theme) && rect.at.width < places.width);
    assert_eq!(marks.len(), 1, "{marks:?}");
    marks[0]
  }

  #[track_caller]
  fn corner(&mut self, id: &str) -> f32 {
    self.painted(id, 0.0).first().unwrap().corner
  }

  /// The topmost one.
  #[track_caller]
  pub fn edge(&mut self, id: &str) -> Option<Color> {
    let painted = self.painted(id, 0.0);
    let lines = painted.iter().rev().filter(|rect| rect.line > 0.0);
    lines
      .inspect(|rect| assert_eq!(rect.line, 1.0))
      .map(|rect| rect.line_color)
      .find(|color| color.a() > 0)
  }

  #[track_caller]
  fn ring(&mut self, id: &str) -> Option<Color> {
    self.ring_beyond(id, 2.0)
  }

  #[track_caller]
  fn ring_beyond(&mut self, id: &str, wider_by: f32) -> Option<Color> {
    let painted = self.painted(id, wider_by);
    painted.iter().find(|rect| rect.line == 2.0).map(|rect| rect.line_color)
  }

  #[track_caller]
  pub fn ink(&mut self, id: &str) -> [u8; 3] {
    let bounds = self.bounds(id);
    let is_in = |x: f32, y: f32| {
      (bounds.x - 1.0..bounds.x + bounds.width).contains(&x) && (bounds.y - 4.0..bounds.y + bounds.height).contains(&y)
    };
    let inks = self.read().inks;
    let found = inks.into_iter().find(|(x, y, _)| is_in(*x, *y));
    found.map(|(_, _, color)| color).unwrap()
  }
}

impl Deref for Paper {
  type Target = Screen;

  fn deref(&self) -> &Screen {
    &self.0
  }
}

impl DerefMut for Paper {
  fn deref_mut(&mut self) -> &mut Screen {
    &mut self.0
  }
}

pub fn both() -> [Theme; 2] {
  [Theme::Dark, Theme::Light]
}

pub fn rgb(shade: Shade, theme: Theme) -> [u8; 3] {
  let color = shade.value(theme);
  [color.r(), color.g(), color.b()]
}

type Makes = fn() -> Button;

#[test]
fn controls_buttons_have_the_measures_of_the_drawing() {
  let of: [(Makes, f32, f32, f32); 11] = [
    (|| quiet("Reconnect"), 91.0, 32.0, 12.0),
    (|| quiet("Reconnect").size(ButtonSize::Sm), 83.0, 28.0, 8.0),
    (|| main("Add server"), 93.0, 32.0, 12.0),
    (|| main("Add server").size(ButtonSize::Sm), 85.0, 28.0, 8.0),
    (|| plain("Deny"), 57.0, 32.0, 12.0),
    (|| plain("Deny").size(ButtonSize::Sm), 49.0, 28.0, 8.0),
    (|| menu_button("Opus 5.6 High"), 132.0, 32.0, 12.0),
    (|| menu_button("Opus 5.6 High").size(ButtonSize::Sm), 132.0, 28.0, 12.0),
    (|| menu_button("Work").size(ButtonSize::Xs), 77.0, 24.0, 12.0),
    (|| main("Add server").icon("plus"), 115.0, 32.0, 12.0),
    (|| working(quiet("Connecting")), 118.0, 32.0, 12.0),
  ];
  for (button, width, height, before) in of {
    let mut screen = alone(move || button().id("button"));
    let what = screen.text("button");
    let bounds = screen.bounds("button");
    about(bounds.width, width, &what);
    assert_eq!(bounds.height, height, "{what}");
    let first = ["button-icon", "button-spinner"].into_iter().find(|id| {
      let is_first = |screen: &mut Screen| screen.bounds(id).x < screen.bounds("button-label").x;
      screen.is_there(id) && is_first(&mut screen)
    });
    let label = screen.bounds("button-label");
    assert_eq!(
      screen.bounds(first.unwrap_or("button-label")).x - bounds.x,
      before,
      "{what}"
    );
    if let Some(symbol) = first {
      let symbol = screen.bounds(symbol);
      assert_eq!((symbol.width, symbol.height), (14.0, 14.0), "{what}");
      assert_eq!(label.x - symbol.x - symbol.width, 8.0, "{what}");
    }
  }
}

#[test]
fn controls_write_in_the_type_of_the_drawing() {
  const WORDS: &str = "Read the winter timetable first";
  type Writes = fn() -> Element;
  fn empty() -> Signal<String> {
    Signal::new(String::new())
  }
  fn filled() -> Signal<String> {
    Signal::new(WORDS.to_owned())
  }
  let of: [(Writes, &str, Type); 13] = [
    (|| quiet(WORDS).id("it").into(), "it", Type::Name),
    (|| main(WORDS).size(ButtonSize::Sm).id("it").into(), "it", Type::Name),
    (|| plain(WORDS).id("it").into(), "it", Type::Name),
    (|| menu_button(WORDS).id("it").into(), "it-label", Type::Label),
    (
      || {
        let choices = [(0, WORDS)];
        mounted(move |ctx| segments(ctx, "Where it runs", 0, choices, |_| {}, |it| it.id("it")))
      },
      "it",
      Type::Name,
    ),
    (|| input("Name", &filled()).id("it").into(), "it", Type::Label),
    (
      || input("Name", &empty()).placeholder(WORDS).id("it").into(),
      "it",
      Type::Label,
    ),
    (
      || input("Name", &filled()).state(CODE, true).id("it").into(),
      "it",
      Type::Code,
    ),
    (
      || secret("Key", &empty()).placeholder(WORDS).id("it").into(),
      "it",
      Type::Code,
    ),
    (|| growing("Name", &filled(), 4).id("it").into(), "it", Type::Label),
    (|| rename(WORDS, None, false).into(), "name", Type::Body),
    (
      || field(WORDS, input("Name", &empty()).id("input")).id("it").into(),
      "it-label",
      Type::Name,
    ),
    (
      || {
        let field = field("Name", input("Name", &empty())).description(WORDS);
        field.id("it").into()
      },
      "it-description",
      Type::Caption,
    ),
  ];
  // The lock of a secret stands behind its words, and is no letter of them.
  let letters = WORDS.replace(' ', "").len();
  let length = |paper: &mut Paper, id: &str| {
    let bounds = paper.bounds(id);
    let (left, right) = (bounds.x - 1.0, bounds.x + bounds.width);
    let (top, bottom) = (bounds.y - 4.0, bounds.y + bounds.height);
    let inks = paper.read().inks.into_iter();
    let inside = inks.filter(|(x, y, _)| (left..right).contains(x) && (top..bottom).contains(y));
    let mut begins: Vec<f32> = inside.map(|ink| ink.0).collect();
    begins.sort_by(f32::total_cmp);
    begins[letters - 1] - begins[0]
  };
  for (index, (writes, id, kind)) in of.into_iter().enumerate() {
    let mut drawn = Paper::of(Theme::Dark, move || Text::new(WORDS).variant(kind).id("text"));
    let mut paper = Paper::of(Theme::Dark, move || Column::new().width(500.0).child(writes()));
    let (is, wanted) = (length(&mut paper, id), length(&mut drawn, "text"));
    about(is, wanted, &format!("{index} in {kind:?}"));
  }
}

#[test]
fn controls_symbols_have_the_measures_of_the_drawing() {
  for (size, symbol) in [(ButtonSize::Sm, 16.0), (ButtonSize::Xs, 14.0)] {
    let mut screen = alone(move || icon_button("pin", "Keep open").size(size).id("button"));
    let (button, icon) = (screen.bounds("button"), screen.bounds("button-icon"));
    assert_eq!((button.width, button.height), (28.0, 28.0));
    assert_eq!((icon.width, icon.height), (symbol, symbol));
    assert_eq!(icon.center(), button.center());
    assert_eq!(screen.label("button"), "Keep open");
  }
  let mut screen = alone(|| menu_button("Opus 5.6 High").id("menu"));
  let (menu, label, chevron) = (
    screen.bounds("menu"),
    screen.bounds("menu-label"),
    screen.bounds("menu-icon"),
  );
  assert_eq!((chevron.width, chevron.height), (12.0, 12.0));
  about(chevron.x - label.x - label.width, 8.0, "what is before the chevron");
  about(
    menu.x + menu.width - chevron.x - chevron.width,
    12.0,
    "what is after the chevron",
  );
}

#[test]
fn controls_buttons_have_the_colours_of_the_drawing() {
  use Shade::{OnStrong, Raised, Raised2, Soft, Strong, Text};
  let of: [(Makes, Option<Shade>, Shade); 6] = [
    (|| quiet("Reconnect"), Some(Raised2), Text),
    (|| main("Reconnect"), Some(Strong), OnStrong),
    (|| plain("Reconnect"), None, Soft),
    (|| menu_button("Opus 5.6 High"), Some(Raised2), Text),
    (|| icon_button("panel-right", "Details"), None, Soft),
    (
      || icon_button("panel-right", "Details").state(ON, true),
      Some(Raised),
      Text,
    ),
  ];
  for theme in both() {
    for (index, (button, fill, ink)) in of.into_iter().enumerate() {
      let mut paper = Paper::of(theme, move || button().id("button"));
      let what = format!("{index}, {theme:?}");
      assert_eq!(paper.fill("button"), fill.map(|fill| fill.value(theme)), "{what}");
      assert_eq!(paper.ink("button"), rgb(ink, theme), "{what}");
      if fill.is_some() {
        assert_eq!(paper.corner("button"), Radius::Lg.px(), "{what}");
      }
    }
    let mut paper = Paper::of(theme, || menu_button("Opus 5.6 High").id("menu"));
    assert_eq!(paper.ink("menu-icon"), rgb(Soft, theme), "the chevron is quiet");
  }
}

#[test]
fn controls_buttons_answer_the_pointer_and_the_keyboard() {
  let of: [(Makes, Shade); 5] = [
    (|| quiet("Reconnect"), Shade::QuietHover),
    (|| main("Reconnect"), Shade::StrongHover),
    (|| plain("Reconnect"), Shade::Raised2),
    (|| menu_button("Opus 5.6 High"), Shade::QuietHover),
    (|| icon_button("panel-right", "Details").state(ON, true), Shade::Raised2),
  ];
  for theme in both() {
    for (index, (button, hovered)) in of.into_iter().enumerate() {
      let what = format!("{index}, {theme:?}");
      let mut paper = Paper::of(theme, move || button().id("button"));
      paper.hover("button");
      paper.rest();
      assert_eq!(paper.fill("button"), Some(hovered.value(theme)), "{what}");
      assert_eq!(paper.ring("button"), None, "{what}");
      let before = paper.read().shadows;
      paper.hold_down("button");
      paper.rest();
      assert!(paper.read().shadows > before, "nothing shows the press: {what}");

      let mut paper = Paper::of(theme, move || button().id("button"));
      paper.key("Tab");
      paper.rest();
      assert_eq!(paper.ring("button"), Some(Shade::Focus.value(theme)), "{what}");
    }
  }
}

#[test]
fn controls_are_dimmed_when_they_cannot_be_used() {
  let text = || Signal::new("Sentry".to_owned());
  type Draws = fn() -> Element;
  let of: [(Draws, &[f32]); 10] = [
    (|| quiet("Reconnect").disabled(true).into(), &[0.45]),
    (|| main("Reconnect").disabled(true).into(), &[0.45]),
    (
      || icon_button("x", "Close").state(ON, true).disabled(true).into(),
      &[0.45],
    ),
    (|| menu_button("Opus 5.6 High").disabled(true).into(), &[0.45]),
    (|| switch("Web search").disabled(true).into(), &[0.45]),
    (|| places(Signal::new(WEB), true), &[0.45]),
    (|| working(quiet("Connecting")).into(), &[]),
    (|| working(main("Connecting")).into(), &[0.45]),
    (|| working(quiet("Connecting")).disabled(true).into(), &[0.45]),
    (|| quiet("Reconnect").into(), &[]),
  ];
  for (index, (control, fades)) in of.into_iter().enumerate() {
    let paper = Paper::of(Theme::Dark, control);
    assert_eq!(paper.read().fades, fades, "{index}");
  }
  for id in ["input", "secret", "growing"] {
    let paper = Paper::of(Theme::Dark, move || {
      let (input, secret, growing) = (
        input("Name", &text()).disabled(true),
        secret("Name", &text()).disabled(true),
        growing("Name", &text(), 4).disabled(true),
      );
      Element::from(match id {
        "input" => Row::new().child(input),
        "secret" => Row::new().child(secret),
        _ => Row::new().child(growing),
      })
    });
    assert_eq!(paper.read().fades, [0.45], "{id}");
  }
}

#[test]
fn controls_that_cannot_be_used_are_silent() {
  let (presses, chosen) = (Signal::new(0), Signal::new(WEB));
  let (counts, own) = (presses.clone(), chosen.clone());
  let mut screen = alone(move || {
    let press = counts.clone();
    Column::new()
      .child(
        quiet("Reconnect")
          .id("button")
          .disabled(true)
          .on_click(move |_| press.update(|presses| *presses += 1)),
      )
      .child(switch("Web search").id("switch").disabled(true))
      .child(places(own.clone(), true))
  });
  screen.click("button");
  screen.click("switch");
  screen.click(COMPUTER);
  screen.key("Tab");
  assert_eq!(screen.focus(), None);
  assert_eq!(presses.get_untracked(), 0);
  assert_eq!(chosen.get_untracked(), WEB);
}

#[test]
fn controls_keep_their_width_while_they_are_busy() {
  let of: [Makes; 7] = [
    || quiet("Reconnect"),
    || main("Add server").size(ButtonSize::Sm),
    || plain("Deny"),
    || quiet("Add folder").icon("plus"),
    || menu_button("Opus 5.6 High"),
    || menu_button("Opus 5.6 High").size(ButtonSize::Sm),
    || icon_button("panel-right", "Details"),
  ];
  for (index, button) in of.into_iter().enumerate() {
    let is_busy = Signal::new(false);
    let busy = is_busy.clone();
    let mut screen = alone(move || button().id("button").loading(busy.get()));
    let (before, name) = (screen.bounds("button"), screen.label("button"));
    assert_eq!(screen.said("button", "a11y_busy"), None);
    is_busy.set(true);
    screen.settle();
    assert_eq!(screen.bounds("button"), before, "{index}");
    assert_eq!(screen.said("button", "a11y_busy").as_deref(), Some("true"));
    let busy = screen.said("button", "a11y_name").unwrap_or_default();
    assert!(!busy.is_empty() && name.contains(&busy), "{busy:?} was {name}");
    assert!(screen.is_there("button-spinner"));
  }
  let mut screen = alone(|| quiet("Reconnect").id("button").loading(true));
  assert_eq!(
    screen.bounds("button-spinner").center().0,
    screen.bounds("button").center().0
  );
}

#[test]
fn controls_that_are_busy_cannot_be_pressed() {
  let (is_busy, presses) = (Signal::new(false), Signal::new(Vec::new()));
  let (busy, counts) = (is_busy.clone(), presses.clone());
  let mut screen = alone(move || {
    let presses = |what: &'static str| {
      let counts = counts.clone();
      move |_: MouseEvent| counts.update(|all| all.push(what))
    };
    let around = presses("what it stands in");
    components::Button::empty()
      .child(
        quiet("Reconnect")
          .id("button")
          .loading(busy.get())
          .on_click(presses("the button")),
      )
      .on_click(around)
  });
  screen.click("button");
  assert_eq!(presses.get_untracked().first(), Some(&"the button"));
  presses.set(Vec::new());
  is_busy.set(true);
  screen.click("button");
  assert_eq!(screen.focus().as_deref(), Some("button"));
  for key in ["Enter", "Space"] {
    screen.key(key);
    screen.hold(key, 3);
  }
  assert_eq!(presses.get_untracked(), [""; 0]);
}

#[test]
fn controls_that_are_busy_look_the_same_under_the_pointer() {
  let of: [(Makes, Option<Shade>); 4] = [
    (|| quiet("Reconnect"), Some(Shade::Raised2)),
    (|| main("Reconnect"), Some(Shade::Strong)),
    (|| plain("Reconnect"), None),
    (
      || icon_button("panel-right", "Details").state(ON, true),
      Some(Shade::Raised),
    ),
  ];
  for theme in both() {
    for (button, fill) in of {
      let mut paper = Paper::of(theme, move || button().id("button").loading(true));
      paper.hover("button");
      paper.rest();
      assert_eq!(paper.fill("button"), fill.map(|fill| fill.value(theme)));
      let before = paper.read().shadows;
      paper.hold_down("button");
      paper.rest();
      assert_eq!(paper.fill("button"), fill.map(|fill| fill.value(theme)));
      assert_eq!(paper.read().shadows, before);
    }
  }
}

#[test]
fn controls_stay_in_their_place_with_a_long_name() {
  let long = "Read the winter timetable ".repeat(8);
  let hebrew = "לקרוא את לוח הזמנים של החורף ".repeat(8);
  for name in [long, hebrew] {
    for is_busy in [false, true] {
      let own = name.clone();
      let mut screen = alone(move || {
        let made = [
          quiet(&own).id("quiet"),
          main(&own).icon("plus").id("main"),
          menu_button(&own).id("menu"),
          menu_button(&own).size(ButtonSize::Sm).id("small"),
        ];
        Column::new()
          .width(200.0)
          .align_items(Alignment::Start)
          .with_children(made.map(|button| button.loading(is_busy)))
      });
      for (id, height) in [("quiet", 32.0), ("main", 32.0), ("menu", 32.0), ("small", 28.0)] {
        let (bounds, label) = (screen.bounds(id), screen.bounds(&format!("{id}-label")));
        assert_eq!((bounds.width, bounds.height), (200.0, height), "{id}, busy {is_busy}");
        assert!(label.x >= bounds.x + 12.0, "{id}, busy {is_busy}");
        assert!(
          label.x + label.width <= bounds.x + bounds.width - 11.0,
          "{id}, busy {is_busy}: {label:?}"
        );
      }
    }
  }
}

#[derive(Clone, PartialEq)]
struct SplitProps {
  has_arrow: bool,
  is_dimmed: bool,
}

struct Split {
  menu: Handle,
}

impl Component for Split {
  type Props = SplitProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { menu: Handle::new(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SplitProps { has_arrow, is_dimmed } = ctx.props::<SplitProps>().clone();
    let mut button = split_button("Start and allow edits", |button| button.id("does").on_click(|_| {}));
    if has_arrow {
      button = button.arrow(
        &self.menu,
        "Other ways to start",
        move || !is_dimmed,
        |arrow| arrow.id("ways"),
      );
    }
    let ways = menu(&self.menu).id("menu").item(item("Start and ask").id("ask"));
    Row::new()
      .child(button.dimmed(is_dimmed).mount(ctx).id("whole"))
      .with_children(has_arrow.then_some(ways))
  }
}

fn split(has_arrow: bool, is_dimmed: bool) -> Screen {
  Screen::of(SIZE, move |ctx| {
    shown(ctx.mount::<Split>(SplitProps { has_arrow, is_dimmed }))
  })
}

#[test]
fn controls_a_button_with_an_arrow_is_one_shape_of_two_buttons() {
  let mut screen = split(true, false);
  let [does, ways, whole] = ["does", "ways", "whole"].map(|id| screen.bounds(id));
  assert_eq!((does.height, ways.height, ways.width), (28.0, 28.0, 24.0));
  assert_eq!(ways.x, does.x + does.width + 1.0, "a line stands between them");
  assert_eq!((whole.x, whole.width), (does.x, does.width + 25.0));
  assert_eq!(screen.label("ways"), "Other ways to start");
  screen.click("ways");
  screen.settle();
  assert!(screen.is_there("menu"));

  let alone = split(false, false).bounds("whole");
  assert_eq!((alone.width, alone.height), (does.width, 28.0));
}

#[test]
fn controls_a_dimmed_button_with_an_arrow_keeps_the_focus_and_opens_nothing() {
  let mut screen = split(true, true);
  for id in ["does", "ways"] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Enter");
  screen.click("ways");
  screen.settle();
  assert!(!screen.is_there("menu"));
}

#[test]
fn controls_switch_is_that_of_the_drawing() {
  let is_on = Signal::new(true);
  let on = is_on.clone();
  let mut screen = alone(move || switch("Web search").bind(on.clone()).id("switch"));
  let bounds = screen.bounds("switch");
  assert_eq!((bounds.width, bounds.height), (28.0, 16.0));
  assert_eq!(screen.label("switch"), "Web search");
  assert_eq!(screen.said("switch", "a11y_checked").as_deref(), Some("true"));
  screen.click("switch");
  assert!(!is_on.get_untracked());
  assert_eq!(screen.said("switch", "a11y_checked").as_deref(), Some("false"));
  screen.key("Space");
  assert!(is_on.get_untracked());

  for theme in both() {
    for (is_on, track, knob, left) in [
      (true, Shade::Strong, Shade::OnStrong, 14.0),
      (false, Shade::Edge, Shade::Soft, 2.0),
    ] {
      let mut paper = Paper::of(theme, move || switch("Web search").on(is_on).id("switch"));
      assert_eq!(paper.fill("switch"), Some(track.value(theme)));
      let bounds = paper.bounds("switch");
      let knobs: Vec<_> = paper.read().rects;
      let knob_there = knobs.iter().find(|rect| rect.at.width == 12.0).unwrap();
      assert_eq!(knob_there.fill, knob.value(theme));
      assert_eq!(
        (
          knob_there.at.x - bounds.x,
          knob_there.at.y - bounds.y,
          knob_there.at.height
        ),
        (left, 2.0, 12.0)
      );
      paper.key("Tab");
      paper.rest();
      assert_eq!(paper.ring("switch"), Some(Shade::Focus.value(theme)));
    }
  }
}

const WEB: &str = "places-segment";
const COMPUTER: &str = "places-segment-2";

fn places(chosen: Signal<&'static str>, is_disabled: bool) -> Element {
  let segments = mounted(move |ctx| {
    let (now, chooses) = (chosen.get(), chosen.clone());
    let choices = [(WEB, "On the web"), (COMPUTER, "On this computer")];
    segments(
      ctx,
      "Where it runs",
      now,
      choices,
      move |place| chooses.set(*place),
      |places| places.id("places").disabled(is_disabled),
    )
  });
  Row::new().width(656.0).child(segments).into()
}

#[test]
fn controls_segments_are_those_of_the_drawing() {
  let mut screen = alone(|| places(Signal::new(WEB), false));
  let whole = screen.bounds("places");
  assert_eq!((whole.width, whole.height), (656.0, 36.0));
  assert_eq!(screen.ids("places-segment"), [WEB, COMPUTER]);
  let (web, computer) = (screen.bounds(WEB), screen.bounds(COMPUTER));
  assert_eq!(
    (web.x - whole.x, web.y - whole.y, web.width, web.height),
    (2.0, 2.0, 325.0, 32.0)
  );
  assert_eq!((computer.x - web.x - web.width, computer.width), (2.0, 325.0));

  for theme in both() {
    let mut paper = Paper::of(theme, || places(Signal::new(WEB), false));
    assert_eq!(paper.fill("places"), Some(Shade::Frame.value(theme)));
    assert_eq!(paper.corner("places"), Radius::Lg.px());
    let (web, mark) = (paper.bounds(WEB), paper.mark(theme));
    assert_eq!((mark.at.x, mark.at.y), (web.x, web.y));
    assert_eq!((mark.at.width, mark.at.height), (web.width, web.height));
    assert_eq!(mark.corner, Radius::Md.px());
    assert_eq!(paper.fill(COMPUTER), None);
    assert_eq!(paper.ink(WEB), rgb(Shade::Text, theme));
    assert_eq!(paper.ink(COMPUTER), rgb(Shade::Soft, theme));
  }
}

#[test]
fn controls_segments_are_chosen_by_a_press_and_by_a_key() {
  let chosen = Signal::new(WEB);
  let own = chosen.clone();
  let mut screen = alone(move || places(own.clone(), false));
  screen.click(COMPUTER);
  assert_eq!(chosen.get_untracked(), COMPUTER);
  for (key, place) in [("Left", WEB), ("Right", COMPUTER)] {
    screen.key(key);
    assert_eq!(chosen.get_untracked(), place);
    assert_eq!(screen.focus().as_deref(), Some(place));
  }
}

#[test]
fn controls_mark_slides_to_the_segment_that_is_chosen() {
  for theme in both() {
    let mut paper = Paper::of(theme, || places(Signal::new(WEB), false));
    let fast = paper.lasts(MotionDuration::Fast);
    for (from, to) in [(WEB, COMPUTER), (COMPUTER, WEB)] {
      let (from, middle) = (paper.bounds(from).x, paper.bounds("places").center().0);
      paper.click(to);
      let to = paper.bounds(to);
      assert_eq!(paper.mark(theme).at.x, from);
      paper.after(fast / 2);
      let half = paper.mark(theme).at;
      assert!(
        (half.x..half.x + half.width).contains(&middle) && half.x != from && half.x != to.x,
        "{half:?} between {from} and {}",
        to.x
      );
      paper.after(fast / 2);
      let mark = paper.mark(theme).at;
      assert_eq!((mark.x, mark.width), (to.x, to.width));
    }
  }
}

#[test]
fn controls_mark_is_there_at_once_with_reduced_motion() {
  let mut paper = Paper::of(Theme::Dark, || places(Signal::new(WEB), false));
  paper.reduce_motion();
  paper.click(COMPUTER);
  assert_eq!(paper.mark(Theme::Dark).at.x, paper.bounds(COMPUTER).x);
}

#[test]
fn controls_fields_have_the_edges_of_the_drawing() {
  type Drawn = fn(Signal<String>, bool, bool) -> Element;
  let of: [Drawn; 3] = [
    |text, is_wrong, is_fixed| {
      let input = input("Name", &text).invalid(is_wrong).read_only(is_fixed);
      input.id("field").into()
    },
    |text, is_wrong, is_fixed| {
      let secret = secret("Name", &text).invalid(is_wrong).read_only(is_fixed);
      secret.id("field").into()
    },
    |text, is_wrong, is_fixed| {
      let growing = growing("Name", &text, 4).invalid(is_wrong).read_only(is_fixed);
      growing.id("field").into()
    },
  ];
  for theme in both() {
    for (index, draws) in of.into_iter().enumerate() {
      let what = format!("{index}, {theme:?}");
      let of = |is_wrong, is_fixed| {
        let text = Signal::new("Sentry".to_owned());
        Paper::of(theme, move || {
          Row::new().width(152.0).child(draws(text.clone(), is_wrong, is_fixed))
        })
      };
      let mut paper = of(false, false);
      let bounds = paper.bounds("field");
      assert_eq!((bounds.width, bounds.height), (152.0, 36.0), "{what}");
      assert_eq!(paper.fill("field"), Some(Shade::Frame.value(theme)), "{what}");
      assert_eq!(paper.corner("field"), Radius::Lg.px(), "{what}");
      assert_eq!(paper.edge("field"), Some(Shade::Edge.value(theme)), "{what}");
      assert_eq!(paper.ink("field"), rgb(Shade::Text, theme), "{what}");
      paper.hover("field");
      paper.rest();
      assert_eq!(paper.edge("field"), Some(Shade::Edge.value(theme)), "{what}");
      paper.key("Tab");
      paper.rest();
      assert_eq!(paper.edge("field"), Some(Shade::Focus.value(theme)), "{what}");

      let mut paper = of(true, false);
      let changes: [fn(&mut Paper); 3] = [|_| {}, |paper| paper.hover("field"), |paper| paper.key("Tab")];
      for change in changes {
        change(&mut paper);
        paper.rest();
        assert_eq!(paper.edge("field"), Some(Shade::Attention.value(theme)), "{what}");
      }

      let mut paper = of(false, true);
      assert_eq!(paper.fill("field"), None, "{what}");
      assert_eq!(paper.edge("field"), Some(Shade::Edge.value(theme)), "{what}");
      assert_eq!(paper.ink("field"), rgb(Shade::Soft, theme), "{what}");
    }
  }
}

#[test]
fn controls_chooser_stands_among_fields_like_one_of_them() {
  for theme in both() {
    let mut paper = Paper::of(theme, || {
      Row::new()
        .width(152.0)
        .child(chooser("globe", "Another API").id("chooser"))
    });
    let bounds = paper.bounds("chooser");
    assert_eq!((bounds.width, bounds.height), (152.0, 36.0));
    assert_eq!(paper.fill("chooser"), Some(Shade::Frame.value(theme)));
    assert_eq!(paper.corner("chooser"), Radius::Lg.px());
    assert_eq!(paper.edge("chooser"), Some(Shade::Edge.value(theme)));
    let (label, chevron) = (paper.bounds("chooser-label"), paper.bounds("chooser-icon"));
    about(label.x - bounds.x, 34.0, "the value, after the symbol");
    about(
      bounds.x + bounds.width - chevron.x - chevron.width,
      12.0,
      "what is after the chevron",
    );
    assert_eq!((chevron.width, chevron.height), (14.0, 14.0));
    paper.key("Tab");
    paper.rest();
    assert_eq!(paper.edge("chooser"), Some(Shade::Focus.value(theme)));
    assert_eq!(paper.ring("chooser"), None);
  }
}

#[test]
fn controls_fields_begin_where_the_drawing_has_it() {
  for theme in both() {
    let of = |is_code: bool, is_search: bool| {
      let text = Signal::new(String::new());
      Paper::of(theme, move || {
        let input = input("Name", &text)
          .placeholder("Name")
          .state(CODE, is_code)
          .id("field");
        match is_search {
          true => input.icon("search"),
          false => input,
        }
      })
    };
    for (is_code, is_search) in [(false, false), (true, false), (false, true)] {
      let mut paper = of(is_code, is_search);
      let bounds = paper.bounds("field");
      let first = paper.read().inks.iter().map(|ink| ink.0).fold(f32::MAX, f32::min);
      about(first - bounds.x, 12.0, "the first letter");
      assert_eq!(paper.ink("field"), rgb(Shade::Soft, theme), "what to write is quiet");
      if is_search {
        let icon = paper.bounds("field-icon");
        assert_eq!((icon.x - bounds.x, icon.width), (12.0, 14.0));
      }
    }
  }
}

#[test]
fn controls_symbol_of_a_field_shows_the_arrow_and_leads_to_the_text() {
  type Draws = fn(&Signal<String>) -> Element;
  let search: Draws = |text| input("Search", text).icon("search").id("field").into();
  let key: Draws = |text| secret("Key", text).id("field").into();
  for (draws, from_the_end) in [(search, false), (key, true)] {
    let text = Signal::new("abc".to_owned());
    let own = text.clone();
    let mut screen = alone(move || {
      let other = quiet("Other").id("other");
      Column::new().width(300.0).child(draws(&own)).child(other)
    });
    let bounds = screen.bounds("field");
    let symbol = match from_the_end {
      true => bounds.x + bounds.width - 19.0,
      false => bounds.x + 19.0,
    };
    let y = bounds.center().1;
    screen.hover_at(symbol, y);
    assert_eq!(screen.cursor(), CursorIcon::Default);
    screen.hover_at(bounds.center().0, y);
    assert_eq!(screen.cursor(), CursorIcon::Text);

    screen.click("other");
    screen.click_at(symbol, y, MouseButton::Left, 1);
    assert_eq!(screen.focus().as_deref(), Some("field"));
    screen.drag((symbol, y), (symbol, y + 200.0));
    assert_eq!(screen.focus().as_deref(), Some("field"), "no click has given it back");
    screen.write("d");
    assert_eq!(text.get_untracked().len(), 4);
  }
}

#[test]
fn controls_fields_only_for_reading_can_be_copied_and_not_changed() {
  let text = Signal::new("Sentry".to_owned());
  let own = text.clone();
  let mut screen = alone(move || input("Name", &own).read_only(true).id("field"));
  screen.click("field");
  screen.write("x");
  screen.key("Backspace");
  assert_eq!(text.get_untracked(), "Sentry");
  assert_eq!(screen.said("field", "a11y_readonly").as_deref(), Some("true"));
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied().as_deref(), Some("Sentry"));
}

#[test]
fn controls_secret_is_never_shown() {
  let text = Signal::new(String::new());
  let own = text.clone();
  let mut screen = alone(move || {
    let key = field("Key", secret("Key", &own).id("key"));
    Row::new().width(300.0).child(key)
  });
  screen.click("key");
  screen.write("example of a key");
  assert_eq!(text.get_untracked(), "example of a key");
  screen.key("Ctrl+A");
  screen.key("Ctrl+C");
  assert_eq!(screen.copied(), None);
  screen.key("Tab");
  assert_eq!(
    screen.focus().as_deref(),
    Some("key"),
    "there is no button that shows it"
  );

  let mut paper = Paper::of(Theme::Dark, || {
    let text = Signal::new("example of a key that is as long as those of an agent can be".to_owned());
    Row::new().width(300.0).child(secret("Key", &text).id("key"))
  });
  let bounds = paper.bounds("key");
  let lock = paper.read().inks.iter().map(|ink| ink.0).fold(0.0, f32::max);
  about(bounds.x + bounds.width - lock, 12.0 + 14.0, "the lock is at the end");
  let mut before: Vec<_> = paper.read().inks.iter().map(|ink| ink.0).collect();
  before.sort_by(f32::total_cmp);
  assert!(
    lock - before[before.len() - 2] >= 8.0,
    "the letters keep off the lock: {before:?}"
  );
}

#[test]
fn controls_dots_of_a_secret_are_as_far_apart_as_letters() {
  let steps = |writes: fn() -> Element| {
    let paper = Paper::of(Theme::Dark, move || Row::new().width(300.0).child(writes()));
    let mut begins: Vec<f32> = paper.read().inks.iter().map(|ink| ink.0).collect();
    begins.sort_by(f32::total_cmp);
    begins[8] - begins[0]
  };
  let secret = steps(|| secret("Key", &Signal::new("a key of ours".to_owned())).into());
  let letters = steps(|| Text::new(&"•".repeat(13)).variant(Type::Code).into());
  about(secret, letters, "eight dots");
}

#[test]
fn controls_growing_is_as_high_as_what_is_written() {
  let text = Signal::new(String::new());
  let own = text.clone();
  let mut screen = alone(move || {
    Row::new()
      .width(300.0)
      .child(growing("Instructions", &own, 4).id("field"))
  });
  screen.click("field");
  for (line, height) in [(1, 36.0), (2, 56.0), (3, 76.0), (4, 96.0), (5, 96.0), (6, 96.0)] {
    if line > 1 {
      screen.key("Shift+Enter");
    }
    screen.write("Run the tests.");
    about(screen.bounds("field").height, height, &format!("{line} lines"));
  }
  text.set("Run the tests again. ".repeat(10));
  screen.settle();
  about(screen.bounds("field").height, 96.0, "a line that wraps");
}

#[test]
fn controls_field_has_the_measures_of_the_drawing() {
  let text = Signal::new(String::new());
  let mut screen = alone(move || {
    let address = |id: &str| field("Address", input("Address", &text).id(id.to_owned()));
    Column::new()
      .width(520.0)
      .child(address("plain").id("whole"))
      .child(
        address("noted")
          .optional_text("optional")
          .description("As the server says it.")
          .id("noted-whole"),
      )
      .child(
        address("wrong")
          .error("It begins with https:// or http://.")
          .id("wrong-whole"),
      )
  });
  let (whole, inside) = (screen.bounds("whole"), screen.bounds("plain"));
  about(whole.height, 60.0, "the whole");
  about(inside.y - whole.y, 24.0, "the input");
  assert_eq!((inside.width, inside.height), (520.0, 36.0));
  for id in ["noted", "wrong"] {
    let (inside, note) = (screen.bounds(id), screen.bounds(&format!("{id}-whole-description")));
    assert_eq!(note.y - inside.y - inside.height, 8.0, "{id}");
    about(note.height, 18.0, "the note");
  }
  let (label, hint) = (screen.bounds("whole-label"), screen.bounds("noted-whole-optional"));
  let address = label.width.min(60.0);
  assert!(hint.x - label.x > address / 2.0);
  assert_eq!(screen.said("wrong", "a11y_invalid").as_deref(), Some("true"));

  for theme in both() {
    let mut paper = Paper::of(theme, || {
      let text = Signal::new(String::new());
      field("Address", input("Address", &text).id("input"))
        .error("It begins with https://.")
        .id("whole")
    });
    assert_eq!(paper.edge("input"), Some(Shade::Attention.value(theme)));
    assert_eq!(paper.ink("whole-description"), rgb(Shade::Attention, theme));
  }
}

fn rename(name: &str, refused: Option<&str>, beside: bool) -> Rename {
  Rename {
    id: "name".into(),
    label: "Name of the chat".into(),
    name: name.into(),
    width: 320.0,
    refused: refused.map(Arc::from),
    beside,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  }
}

#[test]
fn controls_a_name_is_selected_as_its_field_appears() {
  let saved = Signal::new(None);
  let own = saved.clone();
  let save: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |name| own.set(Some(name)));
  let is_open = Signal::new(false);
  let mut screen = alone(move || {
    let opens = is_open.clone();
    let field = Rename {
      save: save.clone(),
      ..rename("Last CSV row missing", None, false)
    };
    Column::new()
      .child(quiet("Rename").id("rename").on_click(move |_| opens.set(true)))
      .with_children(is_open.get().then(|| Element::from(field)))
  });
  assert!(!screen.is_there("name"));
  screen.click("rename");
  assert_eq!(screen.focus().as_deref(), Some("name"));
  screen.write("Read the CSV file to its end");
  assert_eq!(screen.value("name"), "Read the CSV file to its end");
  screen.key("Enter");
  assert_eq!(saved.get_untracked().as_deref(), Some("Read the CSV file to its end"));
}

#[test]
fn controls_a_refused_name_says_why_below_it() {
  let why = "The chat cannot be saved: database or disk is full.";
  let draws = |refused: Option<&'static str>, beside: bool| {
    move || {
      Column::new()
        .child(
          Row::new()
            .id("row")
            .child(rename("Last CSV row missing", refused, beside)),
        )
        .child(Text::new("What follows").id("follows"))
    }
  };
  for (refused, beside, is_below) in [
    (None, false, false),
    (Some(why), false, true),
    (Some(why), true, false),
    (None, true, false),
  ] {
    let mut screen = alone(draws(refused, beside));
    let (field, row) = (screen.bounds("name"), screen.bounds("row"));
    assert_eq!((field.width, field.height), (320.0, 24.0));
    assert_eq!(row.height, 24.0, "what hangs below it moves nothing");
    assert_eq!(screen.shows(why), is_below, "{refused:?}, beside {beside}");
    assert_eq!(screen.said("name", "a11y_description").as_deref(), refused);
    let wrong = screen.said("name", "a11y_invalid");
    assert_eq!(wrong.as_deref(), Some(if refused.is_some() { "true" } else { "false" }));

    for theme in both() {
      let mut paper = Paper::of(theme, draws(refused, beside));
      let edge = if refused.is_some() {
        Shade::Attention
      } else {
        Shade::Focus
      };
      assert_eq!(paper.edge("name"), Some(edge.value(theme)));
      assert_eq!(paper.fill("name"), Some(Shade::Frame.value(theme)));
      assert_eq!(paper.corner("name"), Radius::Md.px());
      let field = paper.bounds("name");
      let card =
        paper.read().rects.into_iter().find(|rect| {
          rect.at.y == field.y + field.height + 4.0 && rect.at.x == field.x && rect.at.width == field.width
        });
      assert_eq!(card.is_some(), is_below);
      if let Some(card) = card {
        about(card.at.height, 56.0, "two lines of it");
        assert_eq!((card.fill, card.corner), (Shade::Raised.value(theme), Radius::Lg.px()));
      }
    }
  }
}

#[test]
fn controls_a_press_on_why_a_name_is_refused_is_heard_by_nothing_else() {
  let heard = Arc::<Mutex<Vec<&str>>>::default();
  let hears = {
    let heard = heard.clone();
    move |who| {
      let heard = heard.clone();
      move |_: MouseEvent| heard.lock().unwrap().push(who)
    }
  };
  let mut screen = alone(move || {
    let field = Column::new()
      .on_click(hears("the row that is named"))
      .on_mouse_down(hears("a press on the row that is named"))
      .child(rename("Last CSV row missing", Some("The disk is full."), false));
    let under = components::Button::empty()
      .id("under")
      .size(320.0, 100.0)
      .on_click(hears("what is under it"))
      .on_mouse_down(hears("a press on what is under it"));
    Column::new().child(field).child(under)
  });
  let under = screen.bounds("under");
  let beside_its_text = (under.x + 6.0, under.y + 8.0);
  for note in [beside_its_text, (under.x + 40.0, under.y + 22.0)] {
    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
      screen.click_at(note.0, note.1, button, 1);
      screen.settle();
      assert_eq!(*heard.lock().unwrap(), [""; 0], "{button:?} at {note:?}");
    }
  }
  screen.click_at(under.x + 6.0, under.y + 80.0, MouseButton::Left, 1);
  assert_eq!(
    *heard.lock().unwrap(),
    ["a press on what is under it", "what is under it"]
  );
}

#[test]
fn controls_a_letter_in_a_name_renders_nothing() {
  let mut screen = alone(|| rename("Last CSV row missing", None, false));
  let told = screen.renders(|screen| screen.write("R"));
  assert_eq!(screen.value("name"), "R");
  assert!(told.is_empty(), "{told:?}");
}

#[test]
fn controls_a_name_that_is_written_follows_the_theme() {
  let mut paper = Paper::of(Theme::Dark, || rename("Last CSV row missing", None, false));
  paper.write("Read the winter timetable");
  paper.follows_the_theme();
  assert_eq!(paper.value("name"), "Read the winter timetable");
}

#[test]
fn controls_a_long_name_scrolls_in_its_field() {
  let long = "Read the winter timetable ".repeat(8);
  let mut screen = alone(move || {
    Row::new()
      .width(200.0)
      .child(rename(&long, Some("There is one."), false))
  });
  let field = screen.bounds("name");
  assert_eq!((field.width, field.height), (200.0, 24.0), "no wider than its place");
}

#[test]
fn controls_say_in_a_tip_what_they_are() {
  let mut screen = Screen::of(SIZE, |ctx| {
    let path = Text::new("csv.rs").id("path");
    let row = Row::new()
      .padding(100.0)
      .child(
        tip(&r"E:\code\ferry-times\src\import\".repeat(6))
          .id("tip")
          .mount(ctx, path),
      )
      .child(icon_button("panel-right", "Details").id("details").mount(ctx));
    row.into()
  });
  assert!(!screen.shows("Details"));
  screen.hover("details");
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("Details"));
  screen.picture("controls-tip");
  screen.leave();
  screen.wait(Duration::from_secs(1));
  assert!(!screen.shows("Details"));
  screen.hover("path");
  screen.wait(Duration::from_secs(1));
  let tip = screen.bounds("tip");
  assert!(tip.width <= 320.0 && tip.height > 40.0, "{tip:?}");
  screen.picture("controls-tip-long");
}

#[test]
fn controls_scroll_with_the_bar_of_the_drawing() {
  for theme in both() {
    let mut paper = Paper::of(theme, || {
      let lines = (1..=40).map(|number| Text::new(&format!("Line {number}")));
      let scrolls = scroll(Column::new().with_children(lines)).height(200.0).id("lines");
      Row::new().width(300.0).child(scrolls)
    });
    let bounds = paper.bounds("lines");
    let bar = |paper: &Paper| {
      let rects = paper.read().rects;
      let bars: Vec<_> = rects.into_iter().filter(|rect| rect.at.width == 4.0).collect();
      assert_eq!(bars.len(), 1, "{bars:?}");
      bars[0]
    };
    let thumb = bar(&paper);
    assert_eq!(bounds.x + bounds.width - thumb.at.x - thumb.at.width, 4.0);
    assert_eq!((thumb.fill, thumb.corner), (Shade::Edge.value(theme), 2.0));
    let (x, y) = thumb.at.center();
    paper.hover_at(x, y);
    paper.rest();
    assert_eq!(bar(&paper).fill, Shade::Soft.value(theme));
  }
}

fn lines(begin: &str, many: usize) -> Column {
  let lines = (1..=many).map(|number| {
    Text::new(&format!("{begin} {number}"))
      .nowrap()
      .id(format!("{begin}-{number}"))
  });
  Column::new().with_children(lines)
}

#[test]
fn controls_scroll_with_the_wheel_held_down() {
  let mut screen = alone(|| scroll(lines("line", 1000)).height(200.0).width(300.0).id("lines"));
  let stood = screen.bounds("line-1").y;
  let is_at = |screen: &mut Screen| stood - screen.bounds("line-1").y;
  let goes = |screen: &mut Screen, down: f32| {
    screen.pull(0.0, down);
    let before = is_at(screen);
    for _ in 0..4 {
      screen.turn();
    }
    is_at(screen) - before
  };
  screen.press_wheel("lines");
  assert_eq!(goes(&mut screen, 8.0), 0.0, "so near it stays");
  let (slow, fast, farther) = (
    goes(&mut screen, 40.0),
    goes(&mut screen, 120.0),
    goes(&mut screen, 390.0),
  );
  assert!(
    0.0 < slow && 2.0 * slow < fast && 2.0 * fast < farther,
    "{slow}, {fast}, {farther}"
  );
  let back = goes(&mut screen, -40.0);
  assert!((back + slow).abs() <= 2.0, "up as fast as down: {back} and {slow}");
  screen.release_wheel();
  assert!(!screen.is_pulled());
  let read = is_at(&mut screen);
  screen.hover_at(100.0, 500.0);
  screen.settle();
  assert_eq!(is_at(&mut screen), read, "the release has ended it");
}

#[test]
fn controls_a_box_within_another_takes_the_wheel_if_it_can_go_up_or_down() {
  let mut screen = alone(|| {
    let outer = Column::new()
      .width(ALL)
      .child(scroll(lines("long", 40)).height(100.0).id("scrolls"))
      .child(scroll(lines("short", 2)).height(60.0).id("fits"))
      .child(
        ScrollHorizontal::new(Row::new().width(900.0).height(40.0))
          .width(ALL)
          .height(40.0)
          .id("sideways"),
      )
      .child(lines("line", 100));
    scroll(outer).width(300.0).height(260.0).id("all")
  });
  let mut goes = |over: &str| {
    let of = ["long-1", "line-1"];
    let before = of.map(|id| screen.bounds(id).y);
    screen.drag_wheel(over, (0.0, 60.0));
    let after = of.map(|id| screen.bounds(id).y);
    let outer = before[1] - after[1];
    screen.scroll("all", -100_000.0);
    screen.settle();
    (before[0] - after[0] - outer > 1.0, outer > 1.0)
  };
  assert_eq!(goes("scrolls"), (true, false));
  assert_eq!(goes("fits"), (false, true), "it has nothing to scroll");
  assert_eq!(goes("sideways"), (false, true), "it goes only sideways");
}

#[test]
fn controls_scroll_only_with_the_wheel_held_down() {
  let (heard, text) = (
    Arc::<Mutex<Vec<&str>>>::default(),
    Signal::new("Read the timetable".to_owned()),
  );
  let mut screen = alone({
    let (heard, text) = (heard.clone(), text.clone());
    move || {
      let says = |what| {
        let heard = heard.clone();
        move || heard.lock().unwrap().push(what)
      };
      let (pressed, key) = (says("pressed"), says("key"));
      Column::new()
        .on_key_down(move |_: KeyboardEvent| key())
        .child(input("Name", &text).id("name"))
        .child(
          scroll(
            Column::new()
              .child(quiet("Press").id("press").on_click(move |_| pressed()))
              .child(lines("line", 100)),
          )
          .width(300.0)
          .height(200.0)
          .label("Lines")
          .id("lines"),
        )
    }
  });
  screen.click("name");
  screen.key("Ctrl+A");
  heard.lock().unwrap().clear();
  screen.press_wheel("press");
  screen.release_wheel();
  screen.drag_wheel("press", (0.0, 60.0));
  let stands = screen.bounds("line-1").y;
  screen.press_wheel("lines");
  screen.pull(0.0, 60.0);
  assert!(screen.is_pulled());
  screen.key("Esc");
  let read = screen.bounds("line-1").y;
  assert!(!screen.is_pulled() && read < stands);
  screen.pull(0.0, 90.0);
  screen.settle();
  assert_eq!(screen.bounds("line-1").y, read, "Esc has ended it");
  screen.release_wheel();
  assert_eq!(heard.lock().unwrap().as_slice(), [""; 0]);
  assert_eq!(screen.focus().as_deref(), Some("name"));
  screen.write("Winter");
  assert_eq!(text.get_untracked(), "Winter", "all of it was still selected");
  screen.key("Esc");
  assert_eq!(heard.lock().unwrap().last(), Some(&"key"));
}

#[test]
fn controls_scroll_only_a_box_with_a_label_with_the_keys() {
  for theme in both() {
    let mut paper = Paper::of(theme, || {
      Column::new()
        .width(300.0)
        .child(scroll(lines("silent", 40)).height(100.0).id("silent"))
        .child(scroll(lines("line", 40)).label("Lines").height(100.0).id("lines"))
    });
    assert_eq!(paper.said("silent", "a11y_name"), None);
    assert_eq!(paper.said("lines", "a11y_role").as_deref(), Some("region"));
    assert_eq!(paper.said("lines", "a11y_name").as_deref(), Some("Lines"));
    paper.key("Tab");
    assert_eq!(paper.focus().as_deref(), Some("lines"));
    assert_eq!(paper.ring_beyond("lines", 0.0), Some(Shade::Focus.value(theme)));
    let (silent, stood) = (paper.bounds("silent-1").y, paper.bounds("line-1").y);
    paper.key("PageDown");
    paper.rest();
    assert!(paper.bounds("line-1").y < stood);
    assert_eq!(paper.bounds("silent-1").y, silent);
  }
}

#[test]
fn controls_can_be_seen_in_every_state() {
  let text = Signal::new("Sentry".to_owned());
  let is_on = Signal::new(true);
  let mut screen = alone(move || {
    let buttons = [
      main("Main").id("main"),
      quiet("Quiet").id("quiet"),
      plain("Plain").id("plain"),
      menu_button("Menu").id("menu"),
      icon_button("panel-right", "Details").id("icon"),
      icon_button("panel-right", "Details").state(ON, true).id("on"),
    ];
    Column::new()
      .spacing(16.0)
      .child(Row::new().spacing(16.0).with_children(buttons))
      .child(switch("Web search").bind(is_on.clone()).id("switch"))
      .child(input("Name", &text).id("input"))
      .child(growing("Name", &text, 3).id("growing"))
  });
  for id in ["main", "quiet", "plain", "menu", "icon", "on", "switch"] {
    screen.hover(id);
    screen.picture(&format!("controls-{id}-hover"));
  }
  screen.leave();
  for id in [
    "main", "quiet", "plain", "menu", "icon", "on", "switch", "input", "growing",
  ] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
    screen.picture(&format!("controls-{id}-focus"));
  }
}
