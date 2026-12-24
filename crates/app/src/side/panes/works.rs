use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::pane;
use simpleharness_ui::step::State;

use super::{OnePaneProps, Top};
use crate::desk::Desk;
use crate::place::Pane;
use crate::side::helpers::{Helpers, HelpersProps};
use crate::side::tasks::{Tasks, TasksProps};

#[derive(Clone, Copy, PartialEq)]
enum Count {
  None,
  Running(usize),
  Finished(usize),
}

impl Count {
  fn of(run: impl Iterator<Item = bool>) -> Self {
    let (running, over): (Vec<bool>, Vec<bool>) = run.partition(|runs| *runs);
    match (running.len(), over.len()) {
      (0, 0) => Self::None,
      (0, over) => Self::Finished(over),
      (running, _) => Self::Running(running),
    }
  }

  fn says(self, words: &Words) -> Option<Arc<str>> {
    match self {
      Self::None => None,
      Self::Running(many) => Some(words.t_count("panes.running", many)),
      Self::Finished(many) => Some(words.t_count("panes.finished", many)),
    }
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
      Pane::Helpers { .. } => ctx.memo(move || {
        let runs = |state: &State| matches!(state, State::Running { .. });
        chat
          .helpers
          .with(|helpers| Count::of(helpers.iter().map(|helper| runs(&helper.state))))
      }),
      _ => ctx.memo(move || {
        chat.tasks.with(|tasks| {
          let tasks = tasks.iter().filter(|task| task.background);
          Count::of(tasks.map(|task| !task.state.is_over()))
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
