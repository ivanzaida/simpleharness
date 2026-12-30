use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::App;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Stack, TextInput};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::HitTestBehavior;
use lurq::node::dimension::Dimension;
use serde_json::Value;
use simpleharness_link::settings::Theme;
use simpleharness_link::told;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::marks::{ChatName, Colours, Corners, Cursor, Does, Frame, Line, Press, Says, Sign};
use simpleharness_ui::theme::{self, Shade};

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
  cursor: Signal<Option<Cursor>>,
}

impl Shown {
  fn at(at: (f32, f32)) -> Self {
    let cursor = Signal::new(Some(cursor(Does::Moves, at)));
    let shows = cursor.clone();
    let mut screen = Screen::of(SIZE, move |_| {
      Stack::new().size(ALL, ALL).with_children(shows.get()).into()
    });
    screen.hold_still();
    Self { screen, cursor }
  }

  fn tell(&mut self, cursor: Cursor) {
    self.cursor.set(Some(cursor));
    self.screen.after(Duration::ZERO);
  }

  fn tell_anew(&mut self, cursor: Cursor) {
    self.cursor.set(None);
    self.screen.after(Duration::ZERO);
    self.tell(cursor);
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
    assert_eq!(other.agent, Shade::Soft.value(shown));
    assert_eq!(other.contrast, Shade::OnStrong.value(shown));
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
fn marks_play_no_press_a_second_time_after_something_else() {
  let of = |agent: &str, does| Cursor {
    agent: agent.into(),
    ..cursor(does, HERE)
  };
  let mut shown = Shown::at(HERE);
  for (agent, press) in [(CLAUDE, 1), (CODEX, 1), (CODEX, 2), (CLAUDE, 2)] {
    shown.tell(of(agent, Does::Presses(press)));
    assert!(shown.inner_ring().is_some(), "press {press} of {agent}");
    shown.screen.rest();
    for does in [Does::Waits, Does::Types, Does::Moves] {
      shown.tell(of(agent, does));
      shown.tell(of(agent, Does::Presses(press)));
      assert_eq!(shown.inner_ring(), None, "{does:?}, and nobody has pressed again");
    }
  }
  shown.tell(of(CODEX, Does::Presses(2)));
  assert_eq!(shown.inner_ring(), None, "it was told of it before Claude Code pressed");
}

#[test]
fn marks_play_no_press_that_they_come_with() {
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Presses(5), HERE));
  assert!(shown.inner_ring().is_some());
  for time in [MOMENT, RINGS_LAST] {
    shown.screen.after(time);
    shown.tell_anew(cursor(Does::Presses(5), HERE));
    assert_eq!(shown.inner_ring(), None, "nobody has pressed since the pane was left");
    assert_eq!(shown.screen.draws_in(RINGS_LAST), 0);
  }
  shown.tell(cursor(Does::Presses(6), HERE));
  assert!(shown.inner_ring().is_some());
}

#[test]
fn marks_are_at_each_step_of_a_drag() {
  const FRAME: Duration = Duration::from_millis(16);
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Holds, THERE));
  shown.is_at(HERE);
  shown.screen.after(Cursor::glide(HERE, THERE));
  shown.is_at(THERE);
  let mut at = THERE;
  for step in 0..30 {
    at = (at.0 - 9.0, at.1 - if step < 15 { 13.0 } else { -13.0 });
    shown.tell(cursor(Does::Holds, at));
    shown.is_at(at);
    shown.screen.after(FRAME);
    shown.is_at(at);
  }
  assert_eq!(shown.screen.draws_in(RINGS_LAST), 0);

  shown.tell(cursor(Does::Moves, HERE));
  shown.is_at(at);
  shown.screen.after(Cursor::glide(at, HERE));
  shown.is_at(HERE);
}

#[test]
fn marks_catch_up_with_a_drag_that_begins_before_they_are_there() {
  let mut shown = Shown::at(HERE);
  shown.tell(cursor(Does::Holds, THERE));
  shown.screen.after(MOMENT);
  let at = (THERE.0 + 16.0, THERE.1);
  shown.tell(cursor(Does::Holds, at));
  shown.is_at(at);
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
  let reach = Cursor::REACH_AROUND_TIP;
  for factor in [1.0, 1.25, 1.5, 2.0] {
    for side in [reach.left, reach.top, reach.width(), reach.height()] {
      assert_eq!((side * factor).fract(), 0.0, "{side} at {factor}");
    }
  }
  let mut empty = Screen::of(SIZE, |_| Stack::new().size(ALL, ALL).into());
  empty.hold_still();
  let grounds = empty.drawn().rects.len();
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
    let (own, panels): (Vec<_>, Vec<_>) = list.rects.iter().partition(|rect| rect.width < 100.0);
    assert_eq!(
      (panels.len(), list.backdrops.len()),
      (grounds, 0),
      "a mark has no ground"
    );
    let rects = own.iter().map(|rect| (rect.x, rect.y, rect.width, rect.height));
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
    assert_eq!(line.width_with_contrast(), width);
    for (corners, round) in [
      (Corners::Square, [0.0; 4]),
      (Corners::Window, [if IS_A_MAC { 20.0 } else { 12.0 }; 4]),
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
    told.set(Some(cursor(Does::Presses(1), THERE)));
    screen.rest();
  });
  let renders: Vec<_> = renders.into_iter().collect();
  assert_eq!(
    renders,
    [("DrawnCursor", 1), ("Part", 1)],
    "`Part` is what this test draws"
  );
}

fn every_state() -> Vec<Says> {
  vec![
    Says::Starts("Paint".into()),
    Says::Uses("Parcel List".into()),
    Says::UsesMonitors(1),
    Says::UsesMonitors(2),
    Says::HasYourMouse,
    Says::WaitsForYou,
    Says::WaitsForTheMouseOf("Codex".into()),
    Says::NeedsYourYes,
    Says::Asks,
    Says::Plans,
    Says::WasStopped,
  ]
}

fn sign(says: Says, is_small: bool) -> Sign {
  Sign {
    id: "sign".into(),
    agent: CLAUDE.into(),
    says,
    is_small,
    on_press: Arc::new(|_| {}),
  }
}

fn shows(sign: &Sign) -> Screen {
  let sign = sign.clone();
  let mut screen = Screen::of((800, 200), move |_| {
    Column::new()
      .padding(40.0)
      .overflow_visible()
      .child(sign.clone())
      .into()
  });
  screen.settle();
  screen
}

fn text_without_symbols(screen: &Screen) -> String {
  // They are letters of a font of their own.
  let is_symbol = |letter: char| ('\u{E000}'..='\u{F8FF}').contains(&letter);
  let text = screen.text("sign").replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn marks_sign_says_what_is_going_on() {
  let waits = match IS_A_MAC {
    true => "Claude Code waits while you use the Mac Stop Esc",
    false => "Claude Code waits while you use the PC Stop Esc",
  };
  let says = [
    ("Claude Code is starting Paint Stop", "Stop"),
    ("Claude Code is using Parcel List Stop", "Stop"),
    ("Claude Code is using 1 monitor Stop", "Stop"),
    ("Claude Code is using 2 monitors Stop", "Stop"),
    ("Claude Code has your mouse and keyboard Stop Esc", "Stop Esc"),
    (waits, "Stop Esc"),
    ("Claude Code waits for the mouse, Codex has it Stop", "Stop"),
    ("Claude Code needs your yes Open chat", "Open chat"),
    ("Claude Code has a question Open chat", "Open chat"),
    ("Claude Code has a plan Open chat", "Open chat"),
    ("Claude Code was stopped", "Claude Code was stopped"),
  ];
  assert_eq!(says.len(), every_state().len());
  for (state, (whole, small)) in every_state().into_iter().zip(says) {
    for (is_small, expected) in [(false, whole), (true, small)] {
      let mut screen = shows(&sign(state.clone(), is_small));
      assert_eq!(text_without_symbols(&screen), expected);
      let named = screen.said("sign-words", "a11y_name").unwrap();
      assert!(whole.starts_with(&named), "{named}");
    }
  }
}

#[test]
fn marks_sign_asks_in_the_words_of_the_notice() {
  let notices: Value = serde_json::from_str(told::ENGLISH).unwrap();
  let marks = i18n::TEXTS.json_by_file.iter().find(|(file, _)| *file == "marks");
  let marks: Value = serde_json::from_str(marks.unwrap().1).unwrap();
  for (notice, mark) in [("needs_yes", "needs_your_yes"), ("asks", "asks"), ("plans", "plans")] {
    let notice = &notices["notice"][notice];
    assert!(notice.is_string());
    assert_eq!(&marks[mark], notice);
  }
}

#[test]
fn marks_sign_has_the_size_that_it_says_before_it_is_drawn() {
  let mut app = App::new();
  theme::install(&mut app);
  i18n::install(&app, &[]);
  let names = [
    "x",
    "Microsoft Visual Studio 2027 Preview, with everything that can be installed beside it",
    "مدير قوائم الطرود والشحنات البحرية والجوية في الموانئ الشمالية",
    "👩‍👩‍👧‍👦⛴️👩‍👩‍👧‍👦⛴️👩‍👩‍👧‍👦⛴️👩‍👩‍👧‍👦⛴️👩‍👩‍👧‍👦",
    "One\nTwo\u{202E}eerhT",
  ];
  let named = names.map(|name| Says::Uses(name.into()));
  for says in every_state().into_iter().chain(named) {
    for is_small in [false, true] {
      let sign = sign(says.clone(), is_small);
      let (width, height) = sign.size_without_shadow(&app);
      let mut screen = shows(&sign);
      let bounds = screen.bounds("sign");
      assert_eq!((bounds.width, bounds.height), (width, height), "{says:?}");
      assert_eq!((width.fract(), height), (0.0, 36.0));
      let out = screen.sticks_out_of("sign");
      assert!(out.is_empty(), "{says:?}, small {is_small}: {out:#?}");
      let words = screen.bounds("sign-words");
      for button in ["sign-stop", "sign-open"] {
        if screen.is_there(button) {
          let button = screen.bounds(button);
          assert!((button.x - words.x - words.width).abs() < 0.01);
          assert!((bounds.x + bounds.width - button.x - button.width - 4.0).abs() < 0.01);
          assert_eq!((button.y - bounds.y, button.height), (4.0, 28.0));
        }
      }
      let from_stop = screen
        .is_there("sign-stop")
        .then(|| bounds.x + bounds.width - screen.bounds("sign-stop").x);
      let said = sign.width_from_stop(&app);
      assert_eq!(said.is_some(), from_stop.is_some(), "{says:?}");
      assert!(
        said
          .zip(from_stop)
          .is_none_or(|(said, drawn)| (said - drawn).abs() < 0.01)
      );
    }
  }
}

#[test]
fn marks_sign_cuts_the_name_of_a_program_and_nothing_else() {
  let agent = "Ollama on the workstation in the studio behind the harbour";
  for (name, shown) in [
    ("Microsoft Visual Studio", "Microsoft Visual Stu…"),
    ("Microsoft Visual        Studio", "Microsoft Visual…"),
    ("Parcel List", "Parcel List"),
    ("👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦", ""),
    ("مدير قوائم الطرود والشحنات البحرية والجوية", ""),
  ] {
    let sign = Sign {
      agent: agent.into(),
      ..sign(Says::Uses(name.into()), false)
    };
    let mut screen = shows(&sign);
    let text = text_without_symbols(&screen);
    let words = text.strip_prefix(&format!("{agent} is using ")).unwrap();
    let words = words.strip_suffix(" Stop").unwrap();
    assert!(shown.is_empty() || words == shown, "{words}");
    let kept = words.trim_end_matches('…');
    assert!(name.starts_with(kept) && !kept.is_empty(), "{words}");
    assert!(!kept.ends_with(['\u{200D}', ' ']), "{words:?}");
    let named = screen.said("sign-words", "a11y_name").unwrap();
    assert_eq!(named, format!("{agent} is using {name}"));
  }
}

#[test]
fn marks_sign_tells_what_was_pressed_and_takes_no_focus() {
  let field = Signal::new(String::new());
  for (says, button, press) in [
    (Says::Uses("Parcel List".into()), "sign-stop", Press::Stop),
    (Says::HasYourMouse, "sign-stop", Press::Stop),
    (Says::Asks, "sign-open", Press::OpenChat),
  ] {
    let pressed = Arc::new(Mutex::new(Vec::new()));
    let (hears, below) = (pressed.clone(), Arc::new(AtomicUsize::new(0)));
    let sign = Sign {
      on_press: Arc::new(move |press| hears.lock().unwrap().push(press)),
      ..sign(says, false)
    };
    let (field, counts) = (field.clone(), below.clone());
    let mut screen = Screen::of(SIZE, move |_| {
      let counts = counts.clone();
      let page = lurq::components::Button::empty()
        .focusable(false)
        .size(ALL, ALL)
        .on_click(move |_| {
          counts.fetch_add(1, Ordering::Relaxed);
        });
      let sign = Row::new()
        .absolute_position(20.0, 100.0)
        .hit_test(HitTestBehavior::ContentOnly)
        .child(sign.clone());
      let field = TextInput::new(field.clone())
        .id("field")
        .absolute(20.0, 20.0, 200.0, 30.0);
      Stack::new().size(ALL, ALL).child(page).child(sign).child(field).into()
    });
    screen.click("field");
    screen.click("sign-words");
    screen.click(button);
    assert_eq!(*pressed.lock().unwrap(), [Press::Words, press]);
    assert_eq!(screen.focus().as_deref(), Some("field"));
    screen.key("Tab");
    screen.key("Enter");
    assert_eq!(pressed.lock().unwrap().len(), 2, "no key comes to it");

    assert_eq!(below.load(Ordering::Relaxed), 0);
    let (bounds, button) = (screen.bounds("sign"), screen.bounds(button));
    let above_the_button = (button.x + button.width / 2.0, bounds.y + 1.0);
    let in_its_shadow = (bounds.x + 30.0, bounds.y + bounds.height + 6.0);
    let beside_its_round_end = (bounds.x + 1.0, bounds.y + 1.0);
    for (number, (x, y)) in (1..).zip([above_the_button, in_its_shadow, beside_its_round_end]) {
      screen.click_at(x, y, MouseButton::Left, 1);
      assert_eq!(below.load(Ordering::Relaxed), number, "at {x}, {y}");
    }
    assert_eq!(pressed.lock().unwrap().len(), 2);
  }
}

#[test]
fn marks_sign_is_small_and_whole_by_turns() {
  let is_small = Signal::new(false);
  let shows = is_small.clone();
  let on_press: Arc<dyn Fn(Press) + Send + Sync> = Arc::new(|_| {});
  let mut screen = Screen::of(SIZE, move |_| {
    let sign = Sign {
      is_small: shows.get(),
      on_press: on_press.clone(),
      ..sign(Says::Uses("Parcel List".into()), false)
    };
    Column::new().child(sign).into()
  });
  let whole = screen.bounds("sign").width;
  is_small.set(true);
  screen.settle();
  assert_eq!(screen.bounds("sign").width, 87.0);
  is_small.set(false);
  screen.settle();
  assert_eq!(screen.bounds("sign").width, whole);
}

#[test]
fn marks_shadow_reaches_as_far_as_the_sign_says() {
  let screen = shows(&sign(Says::WasStopped, false));
  let shadow = screen.painted().into_iter().find_map(|quad| match quad.content {
    QuadContent::BoxShadow(shadow) => Some(shadow),
    _ => None,
  });
  let shadow = shadow.unwrap();
  let reach = Sign::SHADOW;
  assert_eq!((reach.left, reach.right), (shadow.blur, shadow.blur));
  assert_eq!(
    (reach.top, reach.bottom),
    (shadow.blur - shadow.offset_y, shadow.blur + shadow.offset_y)
  );
  assert_eq!(shadow.offset_x, 0.0);
}

#[test]
fn marks_shadow_alone_lies_where_the_sign_casts_it() {
  let sign = sign(Says::Uses("Parcel List".into()), false);
  let casts = |screen: &Screen| {
    let shadows = screen.painted().into_iter().filter_map(|quad| match quad.content {
      QuadContent::BoxShadow(shadow) => Some((quad.x, quad.y, quad.width, quad.height, shadow.blur, shadow.offset_y)),
      _ => None,
    });
    shadows.collect::<Vec<_>>()
  };
  let around = Sign::SHADOW;
  let whole = sign.clone();
  let with_the_sign = Screen::of(SIZE, move |_| {
    let place = Row::new().overflow_visible().absolute_position(around.left, around.top);
    Stack::new().size(ALL, ALL).child(place.child(whole.clone())).into()
  });
  let alone = Screen::of(SIZE, move |ctx| sign.shadow(ctx.app_ref()).into());
  assert_eq!(casts(&alone).len(), 1);
  assert_eq!(casts(&alone), casts(&with_the_sign));
  let empty = Screen::of(SIZE, |_| Row::new().into());
  assert_eq!(alone.painted().len(), empty.painted().len() + 1);
}

#[test]
fn marks_name_of_a_chat_has_the_size_that_it_says_and_a_long_one_is_cut() {
  let mut app = App::new();
  theme::install(&mut app);
  i18n::install(&app, &[]);
  let long = "The first boat of the winter and the train in Dagebüll, once more from the beginning";
  for (name, is_cut) in [
    ("Last CSV row missing", false),
    (long, true),
    ("One\nTwo", false),
    ("", false),
  ] {
    let name = ChatName(name.into());
    let (width, height) = name.size(&app);
    let shown = name.clone();
    let mut screen = Screen::of((800, 200), move |_| Row::new().id("name").child(shown.clone()).into());
    let bounds = screen.bounds("name");
    assert_eq!((bounds.width, bounds.height), (width, height), "{name:?}");
    assert_eq!((width.fract(), height), (0.0, 23.0));
    assert!(width <= 320.0 && screen.sticks_out_of("name").is_empty());
    assert_eq!(screen.text("name").ends_with('…'), is_cut);
  }
}
