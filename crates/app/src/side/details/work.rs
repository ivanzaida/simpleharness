use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::task::{self, TaskState};
use simpleharness_ui::details::{Changes, Helpers, Tasks};
use simpleharness_ui::pane::{Helper, Task};
use simpleharness_ui::step::State;

use super::{CardProps, Kept, card_if_any};
use crate::story;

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
  helpers: Memo<Arc<[Helper]>>,
  is_open: Signal<bool>,
}

impl Component for HelpersOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<CardProps>().chat.clone();
    let kept = Kept::with(&chat);
    let helpers = chat.helpers.clone();
    let shown = move || {
      let mut helpers: Vec<Helper> = helpers.with(|helpers| helpers.iter().map(|helper| of_helper(helper)).collect());
      helpers.sort_by_key(|helper| place(helper.state));
      helpers.into()
    };
    Self {
      helpers: ctx.memo(shown),
      is_open: kept.shows_all_helpers,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let helpers = self.helpers.get();
    let card = (!helpers.is_empty()).then(|| Helpers {
      helpers,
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
    let tasks = chat.tasks.clone();
    let shown = move || {
      let mut tasks: Vec<Task> = tasks.with(|tasks| {
        let in_background = tasks.iter().filter(|task| task.background);
        in_background.map(|task| of_task(task)).collect()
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
    let tasks = self.tasks.get();
    let card = (!tasks.is_empty()).then(|| Tasks {
      tasks,
      is_open: self.is_open.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}

pub(in crate::side) fn place(state: State) -> u8 {
  match state {
    State::Running { .. } => 0,
    State::Failed { .. } => 1,
    State::Done { .. } | State::Stopped { .. } => 2,
  }
}

pub(in crate::side) fn of_helper(helper: &story::Helper) -> Helper {
  Helper {
    number: helper.number,
    name: helper.name.as_str().into(),
    agent: helper.by.agent.as_str().into(),
    works_for: helper.works_for.as_str().into(),
    state: helper.state,
    is_stopping: false,
  }
}

pub(in crate::side) fn of_task(task: &task::Task) -> Task {
  let after = |at: u64| Some(at.saturating_sub(task.begun));
  let state = match task.state {
    TaskState::Running | TaskState::LeftRunning { .. } => State::Running { since: task.begun },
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
