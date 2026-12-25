use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::{self, Column, Row, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::settings::Theme;
use simpleharness_ui::marks::{ChatName, Corners, Cursor, Does, Frame, Line, Says, Sign};
use simpleharness_ui::theme::{Radius, Shade, Space};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("marks", "The marks of an agent", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const CLAUDE: &str = "Claude Code";
const AGENTS: [&str; 4] = [CLAUDE, "Codex", "DeepSeek", "OpenRouter"];

const OF_A_CURSOR: (f32, f32) = (104.0, 80.0);
const TIP: (f32, f32) = (28.0, 24.0);
const TO_PRESS: (f32, f32) = (216.0, 120.0);
const OF_THE_WIDEST_SIGN: f32 = 420.0;
const OF_A_FRAME: (f32, f32) = (96.0, 64.0);
const SIGN: f32 = 36.0;
const SMALL: f32 = 44.0;
const SMALLEST: f32 = 20.0;

fn draw(_: &mut Ctx) -> Element {
  all([cursors(), signs(), chat_names(), frames()])
}

/// Nobody knows what a mark lies over, so each stands on the ground of both themes, whichever the window has.
fn on_both((width, height): (f32, f32), draws: impl Fn(&str) -> Element) -> Row {
  let grounds = [("dark", Theme::Dark), ("light", Theme::Light)];
  let grounds = grounds.map(|(name, theme)| {
    Row::new()
      .overflow_visible()
      .size(width, height)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceEvenly)
      .rounded(Radius::Lg)
      .background(Shade::Panel.value(theme))
      .border(Border::inside(1.0, Shade::Edge.value(theme)))
      .child(draws(name))
  });
  Row::new()
    .overflow_visible()
    .wrap()
    .max_width(ALL)
    .spacing(Space::Sm)
    .with_children(grounds)
}

fn cursor(agent: &str, does: Does) -> Element {
  let cursor = Cursor {
    agent: agent.into(),
    does,
    at: TIP,
  };
  let (width, height) = OF_A_CURSOR;
  Stack::new().overflow_visible().size(width, height).child(cursor).into()
}

fn cursors() -> Shown {
  let states = [
    ("Moves", Does::Moves),
    ("Types", Does::Types),
    ("Scrolls", Does::Scrolls),
    ("Holds something", Does::Holds),
    ("Waits", Does::Waits),
  ];
  let shown = states
    .into_iter()
    .fold(component("marks::Cursor"), |shown, (word, does)| {
      shown.state(word, on_both(OF_A_CURSOR, |_| cursor(CLAUDE, does)))
    });
  let (width, height) = OF_A_CURSOR;
  let of_each = (width * AGENTS.len() as f32, height);
  let agents = |_: &str| {
    let cursors = AGENTS.map(|agent| cursor(agent, Does::Moves));
    Row::new().overflow_visible().with_children(cursors).into()
  };
  shown.wide("Each agent", on_both(of_each, agents)).state(
    "Presses, wherever you press",
    on_both(TO_PRESS, |ground| {
      Element::component_keyed::<Follows>(ground, Arc::from(format!("follows-{ground}")))
    }),
  )
}

struct Follows {
  ground: ElementRef,
  presses: Signal<((f32, f32), u64)>,
}

impl Component for Follows {
  type Props = Arc<str>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      ground: ElementRef::new(),
      presses: ctx.signal((TIP, 1)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (at, number) = self.presses.get();
    let cursor = Cursor {
      agent: CLAUDE.into(),
      does: Does::Presses(number),
      at,
    };
    let (ground, presses) = (self.ground.clone(), self.presses.clone());
    let to_press = components::Button::empty()
      .id(ctx.props::<Arc<str>>().clone())
      .size(ALL, ALL)
      .cursor(CursorIcon::Pointer)
      .describe("a11y_name", "Press somewhere")
      .on_click(move |event: MouseEvent| {
        let from = ground.bounds();
        presses.set(((event.x - from.x, event.y - from.y), number + 1));
      });
    Stack::new()
      .size(ALL, ALL)
      .ref_element(self.ground.clone())
      .child(to_press)
      .child(cursor)
  }
}

fn signs() -> Shown {
  let uses = |app: &str| Says::Uses(app.into());
  let states = [
    (
      "It uses a program, or several monitors",
      vec![
        ("uses", CLAUDE, uses("Parcel List"), false),
        ("long", CLAUDE, uses("Microsoft Visual Studio 2027 Preview"), false),
        ("codex", "Codex", uses("Paint"), false),
        ("monitors", CLAUDE, Says::UsesMonitors(2), false),
      ],
    ),
    (
      "It starts a program",
      vec![("starts", "Codex", Says::Starts("Paint".into()), false)],
    ),
    (
      "Small, which whoever shows it decides",
      vec![
        ("small", CLAUDE, uses("Parcel List"), true),
        ("small-mouse", "DeepSeek", Says::HasYourMouse, true),
        ("small-waits", CLAUDE, Says::WaitsForYou, true),
        ("small-asks", CLAUDE, Says::Asks, true),
      ],
    ),
    (
      "It has your mouse, and waits for you",
      vec![
        ("mouse", CLAUDE, Says::HasYourMouse, false),
        ("waits", CLAUDE, Says::WaitsForYou, false),
      ],
    ),
    (
      "Another agent has the mouse",
      vec![
        ("other", "Codex", Says::WaitsForTheMouseOf(CLAUDE.into()), false),
        ("small-other", "Codex", Says::WaitsForTheMouseOf(CLAUDE.into()), true),
      ],
    ),
    (
      "It asks you something",
      vec![
        ("yes", CLAUDE, Says::NeedsYourYes, false),
        ("asks", CLAUDE, Says::Asks, false),
        ("plans", CLAUDE, Says::Plans, false),
      ],
    ),
    ("Stopped", vec![("stopped", CLAUDE, Says::WasStopped, false)]),
    (
      "Names from elsewhere",
      vec![
        (
          "arabic",
          "OpenRouter",
          uses("مدير قوائم الطرود والشحنات البحرية"),
          false,
        ),
        ("emoji", "OpenRouter", uses("⛴️ Ferries 👩‍👩‍👧‍👦 for the whole family"), false),
      ],
    ),
  ];
  states
    .into_iter()
    .fold(component("marks::Sign"), |shown, (word, signs)| {
      let high = signs.len() as f32 * (SIGN + Space::Sm.px()) - Space::Sm.px();
      let size = (OF_THE_WIDEST_SIGN, high + 2.0 * Space::Lg.px());
      let on_ground = |ground: &str| {
        let signs = signs.iter().map(|(id, agent, says, is_small)| Sign {
          id: format!("{id}-{ground}").into(),
          agent: (*agent).into(),
          says: says.clone(),
          is_small: *is_small,
          on_press: Arc::new(|_| {}),
        });
        Column::new()
          .overflow_visible()
          .spacing(Space::Sm)
          .align_items(Alignment::Start)
          .with_children(signs)
          .into()
      };
      shown.wide(word, on_both(size, on_ground))
    })
}

fn chat_names() -> Shown {
  let states = [
    ("Beside a sign with the pointer over it", "Last CSV row missing"),
    (
      "A long one",
      "The first boat of the winter and the train in Dagebüll, once more from the beginning",
    ),
  ];
  states
    .into_iter()
    .fold(component("marks::ChatName"), |shown, (word, name)| {
      let size = (OF_THE_WIDEST_SIGN, OF_A_FRAME.1);
      shown.wide(word, on_both(size, |_| ChatName(name.into()).into()))
    })
}

fn frame(agent: &str, corners: Corners, line: Line, is_faint: bool, (width, height): (f32, f32)) -> Element {
  let frame = Frame {
    agent: agent.into(),
    corners,
    line,
    is_faint,
  };
  Row::new().size(width, height).child(frame).into()
}

fn frames() -> Shown {
  let states = [
    ("Around a window", Corners::Window, Line::Thin, false),
    ("Around a page in a pane", Corners::Pane, Line::Thin, false),
    ("In a maximised window", Corners::Square, Line::Thin, false),
    ("Around a monitor", Corners::Square, Line::Thick, false),
    ("While the agent waits", Corners::Window, Line::Thin, true),
  ];
  let ground = |(width, height): (f32, f32)| (width + 2.0 * Space::Lg.px(), height + 2.0 * Space::Lg.px());
  let shown = states
    .into_iter()
    .fold(component("marks::Frame"), |shown, (word, corners, line, is_faint)| {
      let of_claude = |_: &str| frame(CLAUDE, corners, line, is_faint, OF_A_FRAME);
      shown.state(word, on_both(ground(OF_A_FRAME), of_claude))
    });
  let agents = |_: &str| {
    let frames = AGENTS.map(|agent| frame(agent, Corners::Window, Line::Thin, false, (SMALL, SMALL)));
    Row::new().spacing(Space::Md).with_children(frames).into()
  };
  let of_each = AGENTS.len() as f32 * (SMALL + Space::Md.px()) - Space::Md.px();
  let smallest = |_: &str| {
    let frame = |corners, line| frame(CLAUDE, corners, line, false, (SMALLEST, SMALLEST));
    Row::new()
      .spacing(Space::Md)
      .child(frame(Corners::Window, Line::Thin))
      .child(frame(Corners::Pane, Line::Thin))
      .child(frame(Corners::Square, Line::Thick))
      .into()
  };
  shown
    .wide("Each agent", on_both(ground((of_each, SMALL)), agents))
    .state(
      "As small as can be",
      on_both(ground((OF_A_FRAME.0, SMALLEST)), smallest),
    )
}
