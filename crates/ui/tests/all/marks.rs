use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::app::App;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Stack};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::marks::{Colours, Corners, Cursor, Does, Frame, Line};
use simpleharness_ui::theme;

use crate::drawn::THEMES;
use crate::support::Screen;

const ALL: Dimension = Dimension::Pct(100.0);
const SIZE: (u32, u32) = (600, 400);
const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";

const HERE: (f32, f32) = (100.0, 120.0);
const THERE: (f32, f32) = (340.0, 300.0);
const RINGS_LAST: Duration = Duration::from_millis(500);
const MOMENT: Duration = Duration::from_millis(20);

fn cursor(does: Does, at: (f32, f32)) -> Cursor {
  Cursor {
    agent: CLAUDE.into(),
    does,
    at,
  }
}

struct Shown {
  screen: Screen,
  cursor: Signal<Cursor>,
}

impl Shown {
  fn at(at: (f32, f32)) -> Self {
    let cursor = Signal::new(cursor(Does::Moves, at));
    let shows = cursor.clone();
    let mut screen = Screen::of(SIZE, move |_| Stack::new().size(ALL, ALL).child(shows.get()).into());
    screen.hold_still();
    Self { screen, cursor }
  }

  fn tell(&mut self, cursor: Cursor) {
    self.cursor.set(cursor);
    self.screen.after(Duration::ZERO);
  }

  #[track_caller]
  fn is_at(&self, (x, y): (f32, f32)) {
    let (left, top) = tip(&self.screen);
    assert!(
      (left - x).abs() < 0.01 && (top - y).abs() < 0.01,
      "the tip is at {left}, {top} and not at {x}, {y}"
    );
  }

  fn inner_ring(&self) -> Option<Ring> {
    let list = self.screen.drawn();
    let ring = list
      .rects
      .iter()
      .find(|rect| (rect.width, rect.stroke[0]) == (20.0, 4.0))?;
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&ring.order));
    let is_seen = around.map(|layer| layer.opacity).product::<f32>();
    let grown = ring.transform[0];
    let middle = ring.transform_origin.map(|origin| origin + grown * (10.0 - origin));
    (is_seen > 0.0).then_some(Ring {
      middle: ((ring.x + middle[0]).round(), (ring.y + middle[1]).round()),
      grown,
    })
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ring {
  middle: (f32, f32),
  grown: f32,
}

/// The arrow is drawn over its shadow, and begins four pixels before its tip.
#[track_caller]
fn tip(screen: &Screen) -> (f32, f32) {
  let quads = screen.painted().into_iter().rev();
  let mut arrows = quads.filter(|quad| matches!(quad.content, QuadContent::Svg { .. }) && quad.width == 24.0);
  let arrow = arrows.next().expect("there is an arrow");
  (arrow.x + 4.0, arrow.y + 4.0)
}

#[test]
fn marks_have_the_colours_of_the_logos() {
  let mut app = App::new();
  theme::install(&mut app);
  for shown in THEMES {
    theme::show(app.theme(), shown);
    for (agent, logo) in [(CLAUDE, "claude"), (CODEX, "codex"), ("DeepSeek", "deepseek")] {
      let colour = Colours::of(agent, shown).agent;
      let logo = app.theme().icon_svg(logo).expect("it has a logo");
      let named = match (logo.source(), colour.to_hex_upper().as_str()) {
        (source, "#FFFFFF") => source.contains("\"white\""),
        (source, "#000000") => source.contains("\"black\""),
        (source, hex) => source.to_uppercase().contains(hex),
      };
      assert!(named, "{agent} is {} in {shown:?}", colour.to_hex_upper());
    }
    let other = Colours::of("OpenRouter", shown);
    assert_eq!(other.agent, theme::Shade::Soft.value(shown));
    assert_eq!(other.contrast, theme::Shade::OnStrong.value(shown));
  }
}

#[test]
fn marks_glide_as_long_as_they_say() {
  assert_eq!(Cursor::glide(HERE, HERE), Duration::ZERO);
  let far = Cursor::glide((0.0, 0.0), (4000.0, 3000.0));
  let near = Cursor::glide(HERE, (HERE.0 + 1.0, HERE.1));
  let glide = Cursor::glide(HERE, THERE);
  assert!(Duration::from_millis(100) <= near && near < glide && glide < far && far <= Duration::from_millis(250));

  let mut shown = Shown::at(HERE);
  shown.is_at(HERE);
  shown.tell(cursor(Does::Moves, THERE));
  shown.is_at(HERE);
  shown.screen.after(glide / 2);
  let (x, y) = tip(&shown.screen);
  assert!((150.0..290.0).contains(&x) && (150.0..270.0).contains(&y), "{x}, {y}");
  shown.tell(cursor(Does::Types, THERE));
  shown.screen.after(glide / 2);
  shown.is_at(THERE);

  shown.tell(cursor(Does::Moves, HERE));
  shown.screen.after(glide / 2);
  shown.tell(cursor(Does::Moves, THERE));
  shown.screen.after(glide);
  shown.is_at(THERE);
}

#[test]
fn marks_are_there_at_once_without_the_animations_of_windows() {
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Moves, THERE));
  shown.screen.after(MOMENT);
  shown.screen.reduce_motion();
  shown.is_at(THERE);
  shown.tell(cursor(Does::Moves, HERE));
  shown.is_at(HERE);

  shown.tell(cursor(Does::Presses(1), HERE));
  let ring = shown.inner_ring();
  let whole = Ring {
    middle: HERE,
    grown: 1.0,
  };
  assert_eq!(ring, Some(whole), "the rings appear");
  let frames = shown.screen.draws_in(RINGS_LAST + MOMENT);
  assert_eq!(shown.inner_ring(), None, "and go");
  assert!(frames <= 2, "nothing moves, and yet {frames} frames are drawn");
}

#[test]
fn marks_play_no_rings_because_the_animations_are_switched() {
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Presses(1), HERE));
  shown.screen.after(MOMENT);
  shown.screen.reduce_motion();
  assert_eq!(shown.inner_ring(), None, "what still moves ends at once");
  for is_reduced in [false, true, false] {
    shown.screen.app().theme().set_reduced_motion(Some(is_reduced));
    shown.screen.after(Duration::ZERO);
    assert_eq!(shown.inner_ring(), None, "nobody has pressed");
  }
  shown.tell(cursor(Does::Presses(2), HERE));
  assert!(shown.inner_ring().is_some());
}

#[test]
fn marks_play_the_rings_once_for_each_press() {
  let mut shown = Shown::at(HERE);
  assert_eq!(shown.inner_ring(), None);
  shown.tell(cursor(Does::Presses(1), HERE));
  let begins = shown.inner_ring().expect("the rings begin");
  assert_eq!(begins.middle, HERE);
  assert!(begins.grown < 0.5);
  shown.screen.after(RINGS_LAST / 2);
  assert_eq!(shown.inner_ring().map(|ring| ring.grown), Some(1.0));
  shown.screen.after(RINGS_LAST / 2);
  assert_eq!(shown.inner_ring(), None);

  shown.tell(cursor(Does::Presses(1), HERE));
  assert_eq!(shown.inner_ring(), None, "it was told of this press before");
  shown.tell(cursor(Does::Presses(2), HERE));
  shown.screen.after(RINGS_LAST / 2);
  shown.tell(cursor(Does::Presses(3), HERE));
  assert_eq!(
    shown.inner_ring(),
    Some(begins),
    "the next one does not wait for the last one"
  );
  shown.screen.after(RINGS_LAST);
  assert_eq!(shown.inner_ring(), None);
  assert_eq!(shown.screen.draws_in(RINGS_LAST), 0);

  let of_codex = Cursor {
    agent: CODEX.into(),
    ..cursor(Does::Presses(3), HERE)
  };
  shown.tell(of_codex);
  assert_eq!(shown.inner_ring(), Some(begins), "each agent counts its own presses");
}

#[test]
fn marks_leave_the_rings_where_was_pressed() {
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Presses(1), HERE));
  shown.screen.after(MOMENT);
  shown.tell(cursor(Does::Moves, THERE));
  shown.screen.after(Cursor::glide(HERE, THERE));
  shown.is_at(THERE);
  assert_eq!(shown.inner_ring().map(|ring| ring.middle), Some(HERE));

  shown.screen.rest();
  shown.tell(cursor(Does::Presses(2), HERE));
  shown.screen.after(Cursor::glide(THERE, HERE) - MOMENT);
  assert_eq!(shown.inner_ring(), None, "it has not arrived");
  shown.screen.after(2 * MOMENT);
  assert_eq!(shown.inner_ring().map(|ring| ring.middle), Some(HERE));
}

#[test]
fn marks_reach_as_far_as_they_say() {
  let reach = Cursor::REACH;
  for factor in [1.0, 1.25, 1.5, 2.0] {
    for side in [reach.left, reach.top, reach.width(), reach.height()] {
      assert_eq!((side * factor).fract(), 0.0, "{side} at {factor}");
    }
  }
  let (left, top) = (HERE.0 - reach.left, HERE.1 - reach.top);
  let is_within = |x: f32, y: f32, width: f32, height: f32| {
    x >= left && y >= top && x + width <= left + reach.width() && y + height <= top + reach.height()
  };
  for does in [Does::Presses(1), Does::Types, Does::Scrolls, Does::Holds, Does::Waits] {
    let mut shown = Shown::at(HERE);
    shown.tell(cursor(does, HERE));
    shown.screen.after(RINGS_LAST / 2);
    let list = shown.screen.drawn();
    let glyphs = list
      .glyphs
      .iter()
      .map(|glyph| (glyph.x, glyph.y, glyph.width, glyph.height));
    let images = list
      .images
      .iter()
      .map(|image| (image.x, image.y, image.width, image.height));
    // The panel that the test draws on is a rect as well.
    let rects = list.rects.iter().filter(|rect| rect.width < 100.0);
    let rects = rects.map(|rect| (rect.x, rect.y, rect.width, rect.height));
    let blurs = list.layers.iter().filter(|layer| layer.blur.is_some());
    let blurs = blurs.map(|layer| {
      let bounds = layer.bounds;
      (
        bounds.x as f32,
        bounds.y as f32,
        bounds.width as f32,
        bounds.height as f32,
      )
    });
    let all: Vec<_> = glyphs.chain(images).chain(rects).chain(blurs).collect();
    assert!(all.len() > 4);
    for (x, y, width, height) in all {
      assert!(is_within(x, y, width, height), "{does:?}: {x}, {y}, {width} x {height}");
    }
  }
}

fn borders(screen: &Screen) -> Vec<Quad> {
  let mut quads = screen.painted();
  quads.retain(|quad| quad.border.is_some());
  quads
}

#[test]
fn marks_frame_fills_its_place_and_leaves_the_middle_free() {
  for (line, width) in [(Line::Thin, 4.0), (Line::Thick, 6.0)] {
    assert_eq!(line.width(), width);
    for (corners, round) in [
      (Corners::Square, [0.0; 4]),
      (Corners::Window, [12.0; 4]),
      (Corners::Pane, [0.0, 0.0, 12.0, 12.0]),
    ] {
      for (wide, high) in [(20.0, 20.0), (300.0, 200.0)] {
        let mut screen = Screen::in_theme(Theme::Light, SIZE, move |_| {
          let frame = Frame {
            agent: CODEX.into(),
            corners,
            line,
            is_faint: wide == 20.0,
          };
          Row::new().size(wide, high).child(frame).into()
        });
        screen.hold_still();
        let quads = borders(&screen);
        let [contrast, of_agent] = &quads[..] else {
          panic!("{} lines", quads.len());
        };
        let place = |quad: &Quad| (quad.x, quad.y, quad.width, quad.height);
        assert_eq!(place(contrast), (0.0, 0.0, wide, high));
        assert_eq!(place(of_agent), (1.0, 1.0, wide - 2.0, high - 2.0));
        let colours = Colours::of(CODEX, Theme::Light);
        for (quad, colour, width) in [
          (contrast, colours.contrast, width),
          (of_agent, colours.agent, width - 2.0),
        ] {
          let sides = quad.border.as_ref().unwrap();
          for side in [sides.top, sides.right, sides.bottom, sides.left] {
            let side = side.expect("it goes all around");
            assert_eq!((side.color, side.width), (colour, width));
          }
          assert!(matches!(quad.content, QuadContent::Rect { color, .. } if color.a() == 0));
          let corner = quad.border_radius.map_or([0.0; 4], |radius| radius.to_array());
          assert_eq!(corner, round, "{corners:?}, {wide}");
        }
        let faint: Vec<f32> = screen.drawn().layers.iter().map(|layer| layer.opacity).collect();
        assert_eq!(faint, if wide == 20.0 { vec![0.5] } else { vec![] });
      }
    }
  }
}

#[test]
fn marks_let_a_press_through() {
  let presses = Arc::new(AtomicUsize::new(0));
  let counts = presses.clone();
  let mut screen = Screen::of(SIZE, move |_| {
    let counts = counts.clone();
    let under = quiet("Pay").id("under").on_click(move |_| {
      counts.fetch_add(1, Ordering::Relaxed);
    });
    let frame = Frame {
      agent: CLAUDE.into(),
      corners: Corners::Square,
      line: Line::Thick,
      is_faint: false,
    };
    let page = Column::new().size(ALL, ALL).child(under);
    let page = Stack::new().size(300.0, 32.0).child(page).child(frame);
    page.child(cursor(Does::Types, (20.0, 4.0))).into()
  });
  let under = screen.bounds("under");
  assert!(under.width > 40.0 && under.x == 0.0);
  let on_the_line = (2.0, 16.0);
  let on_the_arrow = (25.0, 9.0);
  let on_the_badge = (40.0, 26.0);
  for (number, (x, y)) in (1..).zip([on_the_line, on_the_arrow, on_the_badge]) {
    screen.click_at(x, y, MouseButton::Left, 1);
    assert_eq!(presses.load(Ordering::Relaxed), number, "at {x}, {y}");
  }
}

#[test]
fn marks_that_change_render_nothing_beside_them() {
  let mut shown = Shown::at(HERE);
  let told = shown.cursor.clone();
  let renders = shown.screen.renders(|screen| {
    told.set(cursor(Does::Presses(1), THERE));
    screen.rest();
  });
  let renders: Vec<_> = renders.into_iter().collect();
  assert_eq!(
    renders,
    [("DrawnCursor", 1), ("Part", 1)],
    "`Part` is what this test draws"
  );
}
