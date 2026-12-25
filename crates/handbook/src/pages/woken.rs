use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::Space;
use simpleharness_ui::woken::{Happened, Press, Tells, Untold, Why, Woken};

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("woken", "Tasks that end", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 720.0;
const NARROWEST: f32 = 320.0;

const CLAUDE: &str = "Claude Code";
const TESTS: &str = "cargo test --workspace";
const LONG: &str = "cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --workspace \
                    --no-fail-fast && cargo run --release -- week 44";

fn draw(_: &mut Ctx) -> Element {
  let (failed, passed) = (
    || ended(Some("1 failed"), true, 252),
    || ended(Some("62 passed"), false, 362),
  );
  let limit = |other| Why::NotTold {
    why: Some("The account Work is at its limit until 16:00.".into()),
    other_account: other,
  };
  let stopped = || Why::NotTold {
    why: None,
    other_account: None,
  };
  let serve = "cargo run -- serve";
  let listens = |more| printed("Listening on http://localhost:8080", more);
  let states = [
    ("Its tests have failed", "failed", TESTS, failed(), None),
    (
      "Its tests have passed, and the command is long",
      "long",
      LONG,
      passed(),
      None,
    ),
    (
      "It has failed",
      "code",
      "cargo run -- week 44",
      ended(Some("exit code 1"), true, 127),
      None,
    ),
    (
      "It went well",
      "well",
      "cargo run -- week 43",
      ended(None, false, 363),
      None,
    ),
    (
      "It has printed what its agent waits for",
      "printed",
      serve,
      listens(0),
      None,
    ),
    (
      "Several such lines, and a long one",
      "lines",
      serve,
      printed(
        "error[E0308]: mismatched types: expected `&mut lurq::app::ctx::Ctx`, found `&lurq::app::ctx::Ctx` in crates/ui/src/step.rs",
        12,
      ),
      None,
    ),
    ("After Stop", "stopped", TESTS, failed(), Some(stopped())),
    (
      "After Stop, without room beside it",
      "below",
      LONG,
      failed(),
      Some(stopped()),
    ),
    (
      "At the limit, and another account is free",
      "limit",
      TESTS,
      failed(),
      Some(limit(Some("Personal".into()))),
    ),
    (
      "After 20 turns that began by themselves",
      "alone",
      "cargo run -- week 43",
      ended(None, false, 363),
      Some(Why::WentOnAlone { times: 20 }),
    ),
  ];
  let begins = |id, command: &str, happened, why| Begins {
    id,
    command: command.into(),
    happened,
    why,
  };
  let shown = states.into_iter().fold(
    component("woken::Woken"),
    |shown, (word, id, command, happened, why)| shown.within(COLUMN, word, tried(begins(id, command, happened, why))),
  );
  let narrow = tried(begins("narrow", TESTS, failed(), Some(limit(None))));
  all([shown.within(NARROWEST, "With the least room", narrow)])
}

fn ended(result: Option<&str>, has_failed: bool, seconds: u64) -> Happened {
  Happened::Ended {
    result: result.map(str::to_owned),
    has_failed,
    after: seconds * 1000,
  }
}

fn printed(line: &str, more: usize) -> Happened {
  Happened::Printed {
    line: line.to_owned(),
    more,
  }
}

fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  command: Arc<str>,
  happened: Happened,
  why: Option<Why>,
}

struct Tried {
  is_open: Signal<bool>,
  is_told: Signal<bool>,
  button: ElementRef,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let (is_open, is_told) = (ctx.signal(false), ctx.signal(false));
    let on_press = {
      let (is_open, is_told) = (is_open.clone(), is_told.clone());
      Arc::new(move |press| match press {
        Press::Opens => is_open.update(|is_open| *is_open = !*is_open),
        Press::Tells => is_told.set(true),
      })
    };
    Self {
      is_open,
      is_told,
      button: ElementRef::new(),
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<Begins>().clone();
    let why = begins.why.filter(|_| !self.is_told.get());
    let woken = Woken {
      id: format!("woken-{}", begins.id).into(),
      command: begins.command,
      happened: begins.happened,
      opens: Opens::Pane {
        is_open: self.is_open.get(),
      },
      untold: why.map(|why| Untold {
        agent: CLAUDE.to_owned(),
        why,
        tells: Tells::AtAPress,
        button: self.button.clone(),
      }),
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(ALL)
      .padding_vertical(Space::Xs)
      .child(Element::from(woken))
  }
}
