use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::later::OneOf;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::own_message::OwnMessage;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::Space;
use simpleharness_ui::woken::{Became, Happened, Press, Subject, Tells, Untold, Why, Woken};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("woken", "What wakes an agent", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 720.0;
const NARROWEST: f32 = 320.0;

const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";
const TESTS: &str = "cargo test --workspace";
const LONG: &str = "cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --workspace \
                    --no-fail-fast && cargo run --release -- week 44";

const WINTER: &str = "Read the winter timetable";
const WROTE: &str = "The feed is done. It has the times past midnight as well, such as 24:10.";

const FILES: &str = "Look whether the new files are there.";
const LONG_FILES: &str = "Look whether the new files are there, and if one is missing, find out from the log of the nightly \
                          import why. Change nothing, and write what you found into notes/import.md.";

fn draw(ctx: &mut Ctx) -> Element {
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
    of: Subject::Command(command.into()),
    happened,
    why,
  };
  let shown = states.into_iter().fold(
    component("woken::Woken"),
    |shown, (word, id, command, happened, why)| shown.within(COLUMN, word, tried(begins(id, command, happened, why))),
  );
  let helper = |id, name: &str, agent: &str, how, (commits, not_committed), why| {
    tried(Begins {
      id,
      of: Subject::Helper {
        name: name.into(),
        agent: agent.into(),
      },
      happened: Happened::HelperEnded {
        how,
        commits,
        not_committed,
      },
      why,
    })
  };
  let done = |seconds: u64| Became::Done { after: seconds * 1000 };
  let at_limit = || Became::Stopped {
    why: "Codex is at its limit until 16:00".into(),
  };
  let shown = shown
    .within(
      COLUMN,
      "A helper is done",
      helper("last-row", "last-row", CODEX, done(252), (2, 0), None),
    )
    .within(
      COLUMN,
      "A helper without a worktree is done",
      helper("review", "review of last-row", "DeepSeek", done(100), (0, 0), None),
    )
    .within(
      COLUMN,
      "A helper has met a limit",
      helper("importer", "importer", CODEX, at_limit(), (1, 0), None),
    )
    .within(
      COLUMN,
      "You have stopped it",
      helper("docs", "docs", CLAUDE, Became::StoppedByYou, (0, 3), Some(stopped())),
    )
    .within(
      COLUMN,
      "It ended with the turn",
      helper("turn", "docs", CLAUDE, Became::StoppedWithTheTurn, (1, 2), None),
    )
    .within(
      COLUMN,
      "It was cut off, and has a long name",
      helper("cut-off", LONG_FILES, CLAUDE, Became::CutOff, (1, 2), None),
    )
    .within(
      NARROWEST,
      "A helper with the least room",
      helper("narrow-helper", "importer", CODEX, at_limit(), (1, 0), None),
    );
  let of_chat = |id, name: &str, says: &str, why| {
    let wrote = Happened::Wrote(says.into());
    tried(Begins {
      of: Subject::Chat(name.into()),
      ..begins(id, "", wrote, why)
    })
  };
  let of_file = |id, happened| {
    tried(Begins {
      of: Subject::File("src/import/feed.rs".into()),
      ..begins(id, "", happened, None)
    })
  };
  let lines: String = (1..=30)
    .map(|line| format!("{line}. A line of the message.\n"))
    .collect();
  let shown = shown
    .within(COLUMN, "Another chat has written", of_chat("chat", WINTER, WROTE, None))
    .within(
      COLUMN,
      "It has written more than there is room for",
      of_chat("chat-long", WINTER, &lines, None),
    )
    .within(
      COLUMN,
      "It has written after Stop",
      of_chat("chat-untold", WINTER, WROTE, Some(stopped())),
    )
    .within(
      NARROWEST,
      "Another chat, with the least room",
      of_chat("chat-narrow", LONG_FILES, WROTE, Some(stopped())),
    )
    .within(
      COLUMN,
      "A file that another chat has held is free",
      of_file("free", Happened::IsFree),
    )
    .within(
      COLUMN,
      "You have released a file that this chat held",
      of_file("released", Happened::Released),
    );
  let narrow = tried(begins("narrow", TESTS, failed(), Some(limit(None))));
  all([
    shown.within(NARROWEST, "With the least room", narrow),
    own_messages(ctx),
  ])
}

fn own_messages(ctx: &mut Ctx) -> Shown {
  let went_at_in_ms = Clock::of(ctx).now();
  let of_six = |number| Some(OneOf { number, all: 6 });
  let studio = "Ollama on the workstation in the studio";
  let mut long = LONG_FILES.to_owned();
  for file in 1..=30 {
    long += &format!("\nThen the file {file}.");
  }
  let own = |id, agent, words: &str, one_of, is_open| {
    let own = Own {
      id,
      agent,
      words: words.into(),
      one_of,
      went_at_in_ms,
      is_open,
    };
    Element::component_keyed::<Opened>(id, own)
  };
  let closed = component("own_message::OwnMessage")
    .within(COLUMN, "It goes once", own("own-once", CLAUDE, FILES, None, false))
    .within(
      COLUMN,
      "One of several",
      own("own-third", CODEX, LONG_FILES, of_six(3), false),
    )
    .within(COLUMN, "Opened", own("own-open", CODEX, LONG_FILES, of_six(4), true))
    .within(
      COLUMN,
      "Opened, and longer than there is room",
      own("own-long", CODEX, &long, of_six(5), true),
    );
  closed.within(
    NARROWEST,
    "With the least room",
    own("own-narrow", studio, LONG_FILES, of_six(6), true),
  )
}

#[derive(Clone, PartialEq)]
struct Own {
  id: &'static str,
  agent: &'static str,
  words: Arc<str>,
  one_of: Option<OneOf>,
  went_at_in_ms: u64,
  is_open: bool,
}

struct Opened {
  is_open: Signal<bool>,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Opened {
  type Props = Own;

  fn create(ctx: &mut Ctx) -> Self {
    let begins_open = ctx.props::<Own>().is_open;
    let is_open = ctx.signal(begins_open);
    let turns = is_open.clone();
    Self {
      is_open,
      on_press: Arc::new(move || turns.update(|is_open| *is_open = !*is_open)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let own = ctx.props::<Own>().clone();
    let own = OwnMessage {
      id: own.id.into(),
      agent: own.agent.into(),
      words: own.words,
      one_of: own.one_of,
      went_at_in_ms: own.went_at_in_ms,
      is_open: self.is_open.get(),
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(ALL)
      .padding_vertical(Space::Xs)
      .child(Element::from(own))
  }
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
  of: Subject,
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
      of: begins.of,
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
