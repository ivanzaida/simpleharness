use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::task::{self, TaskState};
use simpleharness_ui::code::Stands;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::output::Output;
use simpleharness_ui::pane::{List, Picked, Task, halves, nothing};
use simpleharness_ui::step::State;

use super::stops::{Rows, Stops, Work, chosen, place, stop};
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;
use crate::printed::Following;

#[derive(Clone, PartialEq)]
pub struct TasksProps {
  pub chat: OpenChat,
  pub task: Option<u32>,
}

#[derive(Clone, PartialEq)]
struct Row {
  task: Arc<task::Task>,
  is_stopping: bool,
}

pub struct Tasks {
  desk: Desk,
  rows: Memo<Rows<Row>>,
  first: Ref<Option<u32>>,
  /// A runner that has begun anew counts from 1 again, so the number alone does not tell whose output it is. It stays when
  /// the task is gone, and with it what is printed.
  follows: Ref<Option<(u32, u64)>>,
  on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync>,
}

impl Component for Tasks {
  type Props = TasksProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<TasksProps>().chat.clone());
    let rows = {
      let (tasks, stops) = (chat.tasks.clone(), Stops::of(&chat));
      ctx.memo(move || stops.with(|stops| tasks.with(|tasks| rows(tasks, stops))))
    };
    let on_press = {
      let desk = desk.clone();
      move |picked| match picked {
        Picked::Chosen(task) => desk.side.open(Pane::Tasks { task: Some(task) }),
        Picked::Stop(id) => {
          let tasks = chat.tasks.get_untracked();
          if let Some(task) = tasks.iter().find(|task| task.id == id) {
            stop(&desk, &chat, Work::Task(id), state(task));
          }
        }
      }
    };
    Self {
      desk,
      rows,
      first: ctx.create_ref(None),
      follows: ctx.create_ref(None),
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let TasksProps { chat, task } = ctx.props::<TasksProps>().clone();
    let words = Words::of(ctx);
    let (rows, is_read) = (self.rows.get(), chat.opening.get() == Opening::There);
    let chosen = chosen(&self.first, task, rows.shown.first().map(|row| row.task.id));
    let Some((task, chat)) = chosen.zip(chat.number.get()) else {
      return match is_read {
        true => nothing(&words.t("helpers.no_tasks")),
        false => Column::new().into(),
      };
    };
    let now = rows.shown.iter().find(|row| row.task.id == task);
    let now = now.map(|row| (task, row.task.begun));
    let before = || self.follows.get().filter(|(id, _)| *id == task);
    let Some(follows) = now.or_else(before).or(is_read.then_some((task, 0))) else {
      return Column::new().into();
    };
    self.follows.set(Some(follows));
    let label = words.t("helpers.output");
    let props = OutputProps { chat, task, label };
    let below = ctx.mount_keyed::<OutputOfTask>(&format!("{}-{}", follows.0, follows.1), props);
    if rows.shown.is_empty() {
      return below;
    }
    let list = List {
      id: "task".into(),
      label: words.t("helpers.commands"),
      items: rows.shown.iter().map(|row| row.says(&words)).collect(),
      chosen: Some(task),
      is_whole: false,
      on_press: self.on_press.clone(),
    };
    halves(
      list.stops(!self.desk.known.is_away(), rows.says_why(&words)),
      Some(below),
    )
  }
}

fn rows(tasks: &[Arc<task::Task>], stops: &Stops) -> Rows<Row> {
  let mut tasks: Vec<_> = tasks.iter().filter(|task| task.background).collect();
  tasks.sort_by_key(|task| place(state(task)));
  let refused = tasks.iter().filter_map(|task| {
    let why = stops.refused(Work::Task(task.id), state(task))?;
    Some((task.id, why))
  });
  let shown = tasks.iter().map(|task| Row {
    task: Arc::clone(task),
    is_stopping: stops.is_on_its_way(Work::Task(task.id), state(task)),
  });
  Rows {
    refused: refused.collect(),
    shown: shown.collect(),
  }
}

impl Row {
  fn says(&self, words: &Words) -> Task {
    let Self { task, is_stopping } = self;
    Task {
      id: task.id,
      command: task.command.as_str().into(),
      agent: words
        .asked_by(&task.who)
        .unwrap_or_else(|| task.who.agent.as_str().into()),
      state: state(task),
      has_left_programs: matches!(task.state, TaskState::LeftRunning { .. }),
      is_stopping: *is_stopping,
    }
  }
}

fn state(task: &task::Task) -> State {
  let after = |at: u64| Some(at.saturating_sub(task.begun));
  match task.state {
    TaskState::Running | TaskState::LeftRunning { .. } => State::Running { since: task.begun },
    TaskState::Ended { code: 0, at } => State::Done { after: after(at) },
    TaskState::Ended { at, .. } => State::Failed { after: after(at) },
    TaskState::Stopped { at } => State::Stopped { after: after(at) },
  }
}

#[derive(Clone, PartialEq)]
struct OutputProps {
  chat: ChatId,
  task: u32,
  label: Arc<str>,
}

struct OutputOfTask {
  following: Following,
}

impl Component for OutputOfTask {
  type Props = OutputProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, OutputProps { chat, task, .. }) = (Desk::of(ctx), ctx.props::<OutputProps>().clone());
    Self {
      following: Following::begin(&desk, chat, task),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OutputProps { task, label, .. } = ctx.props::<OutputProps>().clone();
    Output {
      id: format!("output-of-task-{task}").into(),
      label,
      has_heading: false,
      printed: self.following.printed.clone(),
      stands: Stands::InPane,
    }
  }
}
