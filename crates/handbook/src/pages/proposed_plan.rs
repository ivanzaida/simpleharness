use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::question::PlanReply;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::proposed_plan::{self, Press, ProposedPlan};
use simpleharness_ui::reply::Pressed;
use simpleharness_ui::theme::Space;

use crate::pages::Page;
use crate::show::{all, component, note};

pub const PAGE: Page = Page::of("proposed_plan", "Plans", draw);

const COLUMN: f32 = 760.0;
const BELOW_A_STEP: f32 = 720.0;
const ANSWERS: Duration = Duration::from_millis(700);

const TITLE: &str = "Skip blank lines in the nightly import";
const PLAN: &str = "The nightly import has a reader of its own, so the fix never reached it. I’d let both use the same \
                    one.\n\n1. Move the reader out of src/import/csv.rs into src/csv.rs, and let both imports use \
                    it.\n2. Skip blank lines there, and write each one to import.log with its file and line.\n3. Change \
                    the two tests in tests/nightly.rs that expect the import to stop.\n4. Run the nightly import on \
                    last week’s files and compare the result with what we have.\n\nFiles that can be read today give \
                    the same result as before. Six files change.";
const LONG: &str = "## What changes\n\n| File | Today | Afterwards |\n|---|---|---|\n| `src/csv.rs` | stops at a blank \
                    line | skips it |\n| `src/import/csv.rs` | reads by itself | uses `src/csv.rs` |\n\n## \
                    How\n\n```rust\nfn rows(file: &Path) -> impl Iterator<Item = Result<Row, Fault>> { \
                    lines(file).filter(|line| !line.trim().is_empty()).enumerate().map(|(at, line)| parse_row(at, \
                    &line)) }\n```\n\n- Each blank line goes into `import.log`:\n  - its file,\n  - its number.\n- \
                    Nothing else is written there.\n\n## How it is checked\n\n1. The six tests for CSV files.\n2. Two \
                    new ones: a blank line in the middle, and several at the end.\n3. The nightly import on last \
                    week’s files. The result has to be the same but for the rows that were lost.\n\nSee \
                    [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180.html) for what a CSV file may hold.";
const DIFFERENT: &str = "Leave the two tests, and tell me first which rows were skipped";
const STOPPED: &str = "The runner, which does the work, has stopped.";

fn draw(ctx: &mut Ctx) -> Element {
  // The last one that is made is told of Ctrl+Enter, and that has to be the one to try.
  let kinds: Vec<_> = kinds()
    .into_iter()
    .map(|(state, shown)| (state, ctx.mount_keyed::<Kind>(shown.id, shown)))
    .collect();
  let tries = ctx.mount::<Tries>(());
  let shown = component("proposed_plan::ProposedPlan").within(COLUMN, "To try, one after the other", tries);
  let words = Words::of(ctx);
  let opened = |id: &str, different| {
    let on_link: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(|_| {});
    proposed_plan::opened(&words, id, PLAN.into(), different, on_link)
  };
  all([
    kinds
      .into_iter()
      .fold(shown, |shown, (state, kind)| shown.within(COLUMN, state, kind)),
    component("proposed_plan::opened")
      .within(BELOW_A_STEP, "Below a step, approved", opened("approved", None))
      .within(
        BELOW_A_STEP,
        "Sent back, with what you wrote",
        opened("sent-back", Some(DIFFERENT)),
      ),
  ])
}

#[derive(Clone, PartialEq)]
struct Shown {
  id: &'static str,
  plan: &'static str,
  can_allow_edits: bool,
  different: &'static str,
  can_be_answered: bool,
  answering: Option<Press>,
  refused: Option<&'static str>,
}

const AT_REST: Shown = Shown {
  id: "read",
  plan: PLAN,
  can_allow_edits: true,
  different: "",
  can_be_answered: true,
  answering: None,
  refused: None,
};

impl Shown {
  fn plan(&self, different: &Signal<String>, does: &Does) -> ProposedPlan {
    ProposedPlan {
      id: self.id.into(),
      agent: "Codex".to_owned(),
      title: TITLE.to_owned(),
      plan: self.plan.into(),
      waiting_behind: 0,
      can_allow_edits: self.can_allow_edits,
      different: different.clone(),
      can_be_answered: self.can_be_answered,
      answering: self.answering.clone(),
      refused: self.refused.map(str::to_owned),
      on_press: does.on_press.clone(),
      on_link: does.on_link.clone(),
      on_lost_focus: does.on_lost_focus.clone(),
    }
  }
}

struct Does {
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  on_link: Arc<dyn Fn(Pressed) + Send + Sync>,
  on_lost_focus: Arc<dyn Fn() + Send + Sync>,
}

impl Does {
  fn on_press(on_press: impl Fn(Press) + Send + Sync + 'static) -> Self {
    Self {
      on_press: Arc::new(on_press),
      on_link: Arc::new(|_| {}),
      on_lost_focus: Arc::new(|| {}),
    }
  }
}

fn kinds() -> Vec<(&'static str, Shown)> {
  let of = |id| Shown { id, ..AT_REST };
  vec![
    ("In a chat that may not edit yet", of("read")),
    (
      "With words the button sends it back",
      Shown {
        different: DIFFERENT,
        ..of("different")
      },
    ),
    (
      "In a chat that may edit already",
      Shown {
        can_allow_edits: false,
        ..of("write")
      },
    ),
    (
      "Approved, and the answer is on its way",
      Shown {
        answering: Some(Press::Answer(PlanReply::Start { allow_edits: true })),
        ..of("starting")
      },
    ),
    (
      "Closed, and the answer is on its way",
      Shown {
        answering: Some(Press::Close),
        ..of("closing")
      },
    ),
    (
      "The answer did not reach the runner",
      Shown {
        different: DIFFERENT,
        refused: Some(STOPPED),
        ..of("refused")
      },
    ),
    (
      "Without a runner, which takes no answer",
      Shown {
        can_be_answered: false,
        ..of("away")
      },
    ),
    (
      "Higher than half the window",
      Shown {
        plan: LONG,
        ..of("long")
      },
    ),
  ]
}

struct Kind {
  different: Signal<String>,
  answering: Signal<Option<Press>>,
  does: Does,
}

impl Component for Kind {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown>().clone();
    let answering = ctx.signal(shown.answering);
    let arrives = ctx.create_timeout(ANSWERS, {
      let answering = answering.clone();
      move || answering.set(None)
    });
    let does = Does::on_press({
      let answering = answering.clone();
      move |press| {
        answering.set(Some(press));
        arrives.restart();
      }
    });
    Self {
      different: Signal::new(shown.different.to_owned()),
      answering,
      does,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = Shown {
      answering: self.answering.get(),
      ..ctx.props::<Shown>().clone()
    };
    shown.plan(&self.different, &self.does)
  }
}

const TO_TRY: [Shown; 3] = [
  Shown { id: "try", ..AT_REST },
  Shown {
    id: "try",
    can_allow_edits: false,
    ..AT_REST
  },
  Shown {
    id: "try",
    plan: LONG,
    ..AT_REST
  },
];

#[derive(Clone)]
struct Now {
  number: usize,
  answering: Option<Press>,
  says: String,
}

struct Tries {
  now: Signal<Now>,
  different: Signal<String>,
  does: Does,
}

impl Component for Tries {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let different = Signal::new(String::new());
    let now = ctx.signal(Now {
      number: 0,
      answering: None,
      says: "Try the button, its arrow, the field, Ctrl+Enter and Esc. What has just come takes no press for half a \
             second."
        .to_owned(),
    });
    let arrives = ctx.create_timeout(ANSWERS, {
      let (now, different) = (now.clone(), different.clone());
      move || {
        different.set(String::new());
        now.update(|now| {
          now.says = says(now.answering.take());
          now.number += 1;
        });
      }
    });
    let does = Does::on_press({
      let now = now.clone();
      move |press| {
        now.update(|now| now.answering = Some(press));
        arrives.restart();
      }
    });
    Self { now, different, does }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let now = self.now.get();
    let shown = Shown {
      answering: now.answering,
      ..TO_TRY[now.number % TO_TRY.len()].clone()
    };
    Column::new()
      .spacing(Space::Sm)
      .child(Element::from(shown.plan(&self.different, &self.does)).key(now.number.to_string()))
      .child(note(&now.says))
  }
}

fn says(press: Option<Press>) -> String {
  match press {
    Some(Press::Answer(PlanReply::Start { allow_edits: true })) => {
      "The agent may begin, and edit without asking.".to_owned()
    }
    Some(Press::Answer(PlanReply::Start { allow_edits: false })) => {
      "The agent may begin, and the mode of the chat stays.".to_owned()
    }
    Some(Press::Answer(PlanReply::SendBack { different })) => format!("Sent back with “{different}”."),
    Some(Press::Close) | None => "Closed without an answer.".to_owned(),
  }
}
