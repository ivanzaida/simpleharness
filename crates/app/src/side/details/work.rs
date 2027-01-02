use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::task::{self, TaskState};
use simpleharness_ui::details::{Changes, Helpers, Tasks};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{Helper, Task};
use simpleharness_ui::signals::set;
use simpleharness_ui::step::State;

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;
use crate::known::connection::last_seen;
use crate::side::helpers::row::{Row, followed};
use crate::side::stops::Rows;
use crate::side::worktree::branches_of_helpers;

pub struct ChangesOfChat {
  lines: Memo<Option<Lines>>,
}

impl Component for ChangesOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let files = ctx.props::<CardProps>().chat.files.clone();
    Self {
      lines: ctx.memo(move || files.with(|files| lines_of(files))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let on_press = ctx.props::<CardProps>().on_press.clone();
    card_if_any(self.lines.get().map(|lines| Changes { lines, on_press }))
  }
}

fn lines_of(files: &[Arc<Edited>]) -> Option<Lines> {
  let known = files.iter().filter_map(|file| file.lines);
  let all = known.fold(Lines::default(), |all, own| Lines {
    added: all.added.saturating_add(own.added),
    removed: all.removed.saturating_add(own.removed),
  });
  (!files.is_empty()).then_some(all)
}

/// While a helper works its lines change all the time, and hardly ever what is said of it here.
pub struct HelpersOfChat {
  desk: Desk,
  rows: Signal<Rows<Row>>,
  branches: Signal<BTreeMap<u32, Arc<str>>>,
  is_open: Signal<bool>,
}

impl Component for HelpersOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<CardProps>().chat.clone());
    let shown = followed(ctx, &desk, &chat);
    let branches = ctx.signal(BTreeMap::new());
    ctx.on_effect({
      let (desk, chat, branches) = (desk.clone(), chat.clone(), branches.clone());
      move || set(&branches, branches_of_helpers(&desk, &chat))
    });
    Self {
      desk,
      branches,
      rows: shown,
      is_open: Kept::with(&chat).shows_all_helpers,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (rows, branches, words) = (self.rows.get(), self.branches.get(), Words::of(ctx));
    let card = (!rows.shown.is_empty()).then(|| Helpers {
      helpers: rows
        .shown
        .iter()
        .map(|row| Helper {
          worktree: branches.get(&row.number).cloned(),
          ..row.says(&words, &self.desk.clock)
        })
        .collect(),
      is_open: self.is_open.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}

pub struct TasksOfChat {
  tasks: Memo<Arc<[Task]>>,
  is_open: Signal<bool>,
}

impl Component for TasksOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<CardProps>().chat.clone();
    let kept = Kept::with(&chat);
    let (tasks, known) = (chat.tasks.clone(), Desk::of(ctx).known.clone());
    let shown = move || {
      let last_seen = last_seen(&known);
      let mut tasks: Vec<Task> = tasks.with(|tasks| {
        let in_background = tasks.iter().filter(|task| task.background);
        in_background.map(|task| of_task(task, last_seen)).collect()
      });
      tasks.sort_by_key(|task| place(task.state));
      tasks.into()
    };
    Self {
      tasks: ctx.memo(shown),
      is_open: kept.shows_all_tasks,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (tasks, words) = (self.tasks.get(), Words::of(ctx));
    let card = (!tasks.is_empty()).then(|| Tasks {
      tasks: tasks.iter().map(|task| with_you(&words, task.clone())).collect(),
      is_open: self.is_open.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}

pub(in crate::side) fn place(state: State) -> u8 {
  match state {
    State::Running { .. } | State::LastSeen { .. } => 0,
    State::Failed { .. } => 1,
    State::Done { .. } | State::Stopped { .. } => 2,
  }
}

/// Only a task from the terminal comes without an agent.
pub(in crate::side) fn with_you(words: &Words, task: Task) -> Task {
  match task.agent.is_empty() {
    true => Task {
      agent: words.t("terminal.strips.you"),
      ..task
    },
    false => task,
  }
}

pub(in crate::side) fn of_task(task: &task::Task, last_seen: Option<u64>) -> Task {
  let after = |at: u64| Some(at.saturating_sub(task.begun));
  let state = match task.state {
    TaskState::Running | TaskState::LeftRunning { .. } => match last_seen {
      Some(at) => State::LastSeen { since: task.begun, at },
      None => State::Running { since: task.begun },
    },
    TaskState::Ended { code: 0, at } => State::Done { after: after(at) },
    TaskState::Ended { at, .. } => State::Failed { after: after(at) },
    TaskState::Stopped { at } => State::Stopped { after: after(at) },
  };
  let says = task.description.as_deref().filter(|says| !says.trim().is_empty());
  Task {
    id: task.id,
    command: task.command.as_str().into(),
    agent: task.who.agent.as_str().into(),
    says: says.map(Arc::from),
    state,
    has_left_programs: matches!(task.state, TaskState::LeftRunning { .. }),
    is_stopping: false,
  }
}
