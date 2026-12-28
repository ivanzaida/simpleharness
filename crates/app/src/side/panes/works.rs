use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::pane;

use super::{OnePaneProps, Top};
use crate::desk::Desk;
use crate::place::Pane;
use crate::side::helpers::row::Stands;
use crate::side::helpers::{Helpers, HelpersProps};
use crate::side::tasks::{Tasks, TasksProps};
use crate::story::Helper;

const MOST_COUNTS: usize = 3;

#[derive(Clone, Default, PartialEq)]
struct Count {
  wait_for_you: usize,
  wait_for_agent: usize,
  works_for: Arc<str>,
  stopped: usize,
  running: usize,
  not_started: usize,
  done: usize,
  are_helpers: bool,
}

impl Count {
  fn of_tasks(run: impl Iterator<Item = bool>) -> Self {
    let (running, over): (Vec<bool>, Vec<bool>) = run.partition(|runs| *runs);
    Self {
      running: running.len(),
      done: over.len(),
      ..Self::default()
    }
  }

  fn of_helpers(works_for: Option<&str>, stand: impl Iterator<Item = Stands>) -> Self {
    let mut count = Self {
      works_for: works_for.unwrap_or_default().into(),
      are_helpers: true,
      ..Self::default()
    };
    for stands in stand {
      match stands {
        Stands::WaitsForYou => count.wait_for_you += 1,
        Stands::Works { .. } | Stands::MakesWorktree => count.running += 1,
        Stands::WaitsForAgent => count.wait_for_agent += 1,
        Stands::WaitsForPlace => count.not_started += 1,
        Stands::Done { .. } => count.done += 1,
        Stands::AtLimit { .. } | Stands::WasAtLimit | Stands::Failed | Stands::BrokeOff | Stands::Stopped(_) => {
          count.stopped += 1;
        }
      }
    }
    count
  }

  /// The more urgent ones, for there is little room beside the title.
  fn says(self, words: &Words) -> Option<Arc<str>> {
    if !self.are_helpers {
      return match (self.running, self.done) {
        (0, 0) => None,
        (0, over) => Some(words.t_count("panes.finished", over)),
        (running, _) => Some(words.t_count("panes.running", running)),
      };
    }
    let count = |key, many| (many > 0).then(|| words.t_count(key, many));
    let agent = [("agent", self.works_for.as_ref())];
    let waits_for_agent =
      (self.wait_for_agent > 0).then(|| words.t_count_args("panes.wait_for", self.wait_for_agent, agent));
    let counts = [
      count("panes.wait_for_you", self.wait_for_you),
      count("panes.stopped", self.stopped),
      waits_for_agent,
      count("panes.running", self.running),
      count("panes.not_started", self.not_started),
      count("panes.done", self.done),
    ];
    let both = |before: Arc<str>, after: Arc<str>| words.t_args("panes.counts", [("before", before), ("after", after)]);
    counts.into_iter().flatten().take(MOST_COUNTS).reduce(both)
  }
}

pub struct Works {
  top: Top,
  count: Memo<Count>,
}

impl Component for Works {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, OnePaneProps { chat, open, .. }) = (Desk::of(ctx), ctx.props::<OnePaneProps>().clone());
    let count = match open.pane {
      Pane::Helpers { .. } => {
        let clock = desk.clock.clone();
        ctx.memo(move || {
          let (asked, _) = (chat.asked.get(), clock.by_the_minute());
          let stands = |helper: &Arc<Helper>| Stands::of(helper, &asked, &clock);
          chat.helpers.with(|helpers| {
            let works_for = helpers.first().map(|helper| helper.works_for.as_str());
            Count::of_helpers(works_for, helpers.iter().map(stands))
          })
        })
      }
      _ => ctx.memo(move || {
        chat.tasks.with(|tasks| {
          let tasks = tasks.iter().filter(|task| task.background);
          Count::of_tasks(tasks.map(|task| !task.state.is_over()))
        })
      }),
    };
    Self {
      top: Top::new(&desk, &open.pane),
      count,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let chat = props.chat.clone();
    let (title, works) = match props.open.pane {
      Pane::Helpers { helper } => (
        words.t("panes.helpers"),
        ctx.mount_keyed::<Helpers>("helpers", HelpersProps { chat, helper }),
      ),
      Pane::Tasks { task } => (
        words.t("panes.background_tasks"),
        ctx.mount_keyed::<Tasks>("tasks", TasksProps { chat, task }),
      ),
      _ => unreachable!("the other panes have a component of their own"),
    };
    let note = self.count.get().says(&words).map(|says| says.to_string());
    pane(self.top.heading(&props, &title, note, None)).holds(works)
  }
}
