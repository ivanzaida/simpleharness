use std::sync::Arc;
use std::time::Duration;

use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::quad::QuadContent;
use lurq::layout::render_list::RectCmd;
use lurq::node::color::Color;
use simpleharness_link::settings::Theme;
use simpleharness_ui::marks::Colours;
use simpleharness_ui::presses::TO_SEE_IT;
use simpleharness_ui::screen;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::to_the_end::ToTheEnd;

use crate::support::Screen;

const SIZE: (u32, u32) = (300, 200);
const END: &str = "end";
const DOT: f32 = 8.0 / 3.0;
const AFTER_THE_ONE_BEFORE: Duration = Duration::from_millis(160);
const PASSES_OVER: Duration = Duration::from_millis(160);

#[derive(Clone, Default, PartialEq)]
struct Says {
  works: Option<&'static str>,
  has_new_answer: bool,
}

fn works(agent: &'static str) -> Says {
  Says {
    works: Some(agent),
    ..Says::default()
  }
}

struct Shown {
  screen: Screen,
  says: Signal<Says>,
}

#[derive(Clone, Copy, Debug)]
struct Dot {
  opacity: f32,
  scale: f32,
  up: f32,
}

impl Shown {
  fn of(says: Says) -> Self {
    Self::in_theme(Theme::default(), says)
  }

  fn in_theme(theme: Theme, says: Says) -> Self {
    let says = Signal::new(says);
    let shows = says.clone();
    let on_press: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let mut screen = Screen::in_theme(theme, SIZE, move |_| {
      let Says { works, has_new_answer } = shows.get();
      let button = ToTheEnd {
        id: END.into(),
        works: works.map(Arc::from),
        has_new_answer,
        on_press: on_press.clone(),
      };
      Column::new().padding(20.0).child(Row::new().child(button)).into()
    });
    screen.settle();
    Self { screen, says }
  }

  fn tell(&mut self, says: Says) {
    self.says.set(says);
    self.screen.after(Duration::ZERO);
  }

  fn opacity(&self, order: usize) -> f32 {
    let list = self.screen.drawn();
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&order));
    around.map(|layer| layer.opacity).product()
  }

  fn dots(&self) -> Vec<Dot> {
    let middle = 20.0 + 16.0;
    let is_dot = |rect: &&RectCmd| (rect.width - DOT).abs() < 0.01 && (rect.height - DOT).abs() < 0.01;
    let mut dots: Vec<_> = self.screen.drawn().rects.iter().filter(is_dot).cloned().collect();
    dots.sort_by(|one, two| one.x.total_cmp(&two.x));
    let dot = |rect: &RectCmd| {
      let (scale, origin) = (rect.transform[0], rect.transform_origin[1]);
      Dot {
        opacity: self.opacity(rect.order) * f32::from(rect.color.a()) / 255.0,
        scale,
        up: middle - (rect.y + origin + scale * (rect.height / 2.0 - origin)),
      }
    };
    dots.iter().map(dot).collect()
  }

  fn arrow(&self) -> f32 {
    let list = self.screen.drawn();
    let arrows = list.glyphs.iter();
    arrows
      .map(|glyph| glyph.color[3] * self.opacity(glyph.order))
      .fold(0.0, f32::max)
  }

  fn arrow_colour(&self) -> [f32; 3] {
    let list = self.screen.drawn();
    let seen = list
      .glyphs
      .iter()
      .find(|glyph| glyph.color[3] * self.opacity(glyph.order) > 0.0);
    let [red, green, blue, _] = seen.expect("an arrow is seen").color;
    [red, green, blue]
  }

  fn has_mark(&mut self) -> bool {
    let end = self.screen.bounds(END);
    let colour = Shade::Link.value(Theme::default());
    self.screen.painted().iter().any(|quad| {
      let is_blue = matches!(&quad.content, QuadContent::Rect { color, .. } if *color == colour);
      let stands = (quad.x + quad.width, quad.y, quad.width) == (end.x + end.width - 1.0, end.y, 8.0);
      is_blue && stands
    })
  }
}

#[test]
fn to_the_end_the_dots_have_the_colour_of_the_agent() {
  for agent in ["Claude Code", "Codex", "DeepSeek", "Ollama in the studio"] {
    let mut shown = Shown::of(works(agent));
    shown.screen.hold_still();
    let is_dot = |rect: &&RectCmd| (rect.width - DOT).abs() < 0.01 && (rect.height - DOT).abs() < 0.01;
    let list = shown.screen.drawn();
    let shade = |color: Color| (color.r(), color.g(), color.b());
    let shades: Vec<_> = list.rects.iter().filter(is_dot).map(|rect| shade(rect.color)).collect();
    assert_eq!(
      shades,
      [shade(Colours::of(agent, Theme::default()).agent); 3],
      "{agent}"
    );
  }
}

#[track_caller]
fn is_like(is: Dot, expected: Dot, when: &str) {
  let near = |one: f32, two: f32| (one - two).abs() < 0.05;
  assert!(
    near(is.opacity, expected.opacity) && near(is.scale, expected.scale) && near(is.up, expected.up),
    "{when}: {is:?} and not {expected:?}"
  );
}

#[test]
fn to_the_end_the_dots_hop_one_after_the_other_whoever_works() {
  let round = 1200;
  let dot = |opacity, up| Dot {
    opacity,
    scale: 1.0,
    up,
  };
  let (rest, most) = (dot(0.45, 0.0), dot(1.0, 3.0));
  for agent in ["Codex", "Claude Code", "DeepSeek"] {
    let mut shown = Shown::of(Says::default());
    shown.screen.hold_still();
    shown.tell(works(agent));
    let at_its_most = Duration::from_millis(round * 3 / 10);
    shown.screen.after(at_its_most);
    for at in 0..3 {
      let when = format!("dot {at} of {agent}");
      is_like(shown.dots()[at], most, &when);
      shown.screen.after(AFTER_THE_ONE_BEFORE);
    }
    let passed = at_its_most + AFTER_THE_ONE_BEFORE * 3;
    // The last dot is at rest 0.32 s after 60 % of the round, and the first begins anew at its end.
    let all_rest = Duration::from_millis(round * 6 / 10 + 330);
    shown.screen.after(all_rest - passed);
    for dot in shown.dots() {
      is_like(dot, rest, &format!("{agent} rests"));
    }
    shown
      .screen
      .after(Duration::from_millis(round) - all_rest + at_its_most);
    is_like(shown.dots()[0], most, &format!("{agent} begins anew"));
  }
}

#[test]
fn to_the_end_dots_and_arrow_pass_over_into_each_other() {
  let mut shown = Shown::of(works("Codex"));
  shown.screen.hold_still();
  let button = shown.screen.bounds(END);
  assert!((button.width, button.height) == (32.0, 32.0) && shown.dots().len() == 3 && shown.arrow() == 0.0);
  shown.tell(Says::default());
  assert!(shown.dots().len() == 3 && shown.arrow() < 0.1, "nothing jumps");
  shown.screen.after(PASSES_OVER / 2);
  assert!((0.1..0.9).contains(&shown.arrow()) && shown.dots().len() == 3);
  shown.screen.after(PASSES_OVER);
  assert!(shown.dots().is_empty() && shown.arrow() == 1.0);

  shown.tell(works("DeepSeek"));
  assert!(shown.arrow() > 0.9, "nothing jumps");
  shown.screen.after(PASSES_OVER);
  assert!(shown.dots().len() == 3 && shown.arrow() == 0.0);
  assert_eq!(shown.screen.bounds(END), button);
}

#[test]
fn to_the_end_has_its_arrow_under_the_pointer_also_while_an_agent_works() {
  let mut shown = Shown::of(works("Codex"));
  shown.screen.hold_still();
  assert!(shown.dots().len() == 3 && shown.arrow() == 0.0);
  shown.screen.hover(END);
  shown.screen.after(PASSES_OVER * 2);
  assert!(shown.dots().is_empty() && shown.arrow() == 1.0);
  assert_eq!(shown.screen.label(END), "To the end, where Codex is working");

  shown.tell(works("Claude Code"));
  shown.screen.after(PASSES_OVER * 2);
  assert!(
    shown.dots().is_empty() && shown.arrow() == 1.0,
    "news brings no dots back"
  );

  shown.screen.leave();
  shown.screen.after(PASSES_OVER * 2);
  assert!(shown.dots().len() == 3 && shown.arrow() == 0.0);
}

fn is_coloured(is: [f32; 3], expected: Color) -> bool {
  let expected = [expected.r(), expected.g(), expected.b()].map(|part| f32::from(part) / 255.0);
  is.iter()
    .zip(expected)
    .all(|(is, expected)| (is - expected).abs() < 0.002)
}

#[test]
fn to_the_end_the_arrow_has_the_colour_of_the_agent_at_work() {
  for theme in [Theme::Dark, Theme::Light] {
    let text = Shade::Text.value(theme);
    for agent in ["Claude Code", "Codex", "DeepSeek", "Ollama in the studio"] {
      let mut shown = Shown::in_theme(theme, works(agent));
      shown.screen.hold_still();
      shown.screen.hover(END);
      shown.screen.after(PASSES_OVER * 2);
      let (is, of_the_agent) = (shown.arrow_colour(), Colours::of(agent, theme).agent);
      assert!(is_coloured(is, of_the_agent), "{agent} in {theme:?}: {is:?}");

      shown.tell(Says::default());
      shown.screen.after(PASSES_OVER * 2);
      let is = shown.arrow_colour();
      assert!(is_coloured(is, text), "{agent} is through in {theme:?}: {is:?}");
    }
  }
}

#[test]
fn to_the_end_the_arrow_under_the_pointer_passes_over_into_its_other_colour() {
  let theme = Theme::default();
  let (text, claude) = (Shade::Text.value(theme), Colours::of("Claude Code", theme).agent);
  let mut shown = Shown::of(works("Claude Code"));
  shown.screen.hold_still();
  shown.screen.hover(END);
  shown.screen.after(PASSES_OVER * 2);
  for (says, from, to) in [(Says::default(), claude, text), (works("Claude Code"), text, claude)] {
    shown.tell(says);
    assert!(is_coloured(shown.arrow_colour(), from), "nothing jumps");
    shown.screen.after(PASSES_OVER / 2);
    let between = shown.arrow_colour();
    assert!(!is_coloured(between, from) && !is_coloured(between, to), "{between:?}");
    assert_eq!(shown.arrow(), 1.0);
    shown.screen.after(PASSES_OVER);
    assert!(is_coloured(shown.arrow_colour(), to));
  }
}

#[test]
fn to_the_end_stands_still_without_the_animations_of_windows() {
  let mut shown = Shown::of(works("Claude Code"));
  shown.screen.hold_still();
  shown.screen.reduce_motion();
  shown.screen.rest();
  let whole = Dot {
    opacity: 1.0,
    scale: 1.0,
    up: 0.0,
  };
  for _ in 0..4 {
    for dot in shown.dots() {
      is_like(dot, whole, "a dot that stands still");
    }
    shown.screen.after(Duration::from_millis(230));
  }
  assert_eq!(shown.dots().len(), 3);
  assert_eq!(shown.screen.draws_in(Duration::from_secs(2)), 0);
  shown.tell(Says::default());
  shown.screen.after(Duration::from_millis(20));
  assert!(shown.dots().is_empty() && shown.arrow() == 1.0);
}

#[test]
fn to_the_end_lays_nothing_out_while_its_dots_move() {
  const TWO_SECONDS: Duration = Duration::from_secs(2);
  let mut shown = Shown::of(Says::default());
  shown.screen.hold_still();
  assert_eq!(shown.screen.draws_in(TWO_SECONDS), 0, "an arrow costs nothing");

  shown.tell(works("Claude Code"));
  shown.screen.rest();
  let mut drawn = 0;
  let cost = screen::cost(&mut shown.screen, |screen| drawn = screen.draws_in(TWO_SECONDS));
  assert!(drawn > 60, "they move in only {drawn} frames");
  // lurq looks at the root of the window alone in each frame in which something moves.
  let of_the_root = cost.passes;
  assert!(
    cost.renders.is_empty() && cost.nodes_laid_out as usize <= of_the_root,
    "{cost:?}"
  );
}

#[test]
fn to_the_end_says_who_works_and_that_an_answer_has_come() {
  let mut shown = Shown::of(Says::default());
  let answered = |works| Says {
    works,
    has_new_answer: true,
  };
  for (says, name) in [
    (Says::default(), "To the end"),
    (works("Codex"), "To the end, where Codex is working"),
    (answered(None), "To the end, where a new answer has come"),
    (
      answered(Some("Claude Code")),
      "To the end, where a new answer has come and Claude Code is working",
    ),
  ] {
    shown.says.set(says.clone());
    shown.screen.settle();
    assert_eq!(shown.screen.label(END), name);
    assert_eq!(shown.has_mark(), says.has_new_answer, "{name}");
    shown.screen.hover(END);
    shown.screen.wait(TO_SEE_IT);
    shown.screen.awaits(name);
    shown.screen.leave();
    shown.screen.wait(TO_SEE_IT);
  }
}
