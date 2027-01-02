pub mod shown;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::question::Who;
use simpleharness_link::task;
use simpleharness_ui::code::Stands;
use simpleharness_ui::controls::scroll;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::output::Output;
use simpleharness_ui::pane::{List, Picked, Task, halves, nothing};
use simpleharness_ui::sent;
use simpleharness_ui::signals::set;
use simpleharness_ui::step::State;
use simpleharness_ui::terminal::AboveTask;
use simpleharness_ui::theme::Space;

use self::shown::{Listed, Shown, Which, decide};
use super::details::work::{of_task, place, with_you};
use super::stops::{Rows, Stops, Work, asks};
use crate::desk::Desk;
use crate::known::connection::last_seen;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;
use crate::printed::{Following, ReadSoFar};

const READ: &str = "read";
const ALL: Dimension = Dimension::Pct(100.0);
const MOST_OF_COMMAND: Dimension = Dimension::Px(240.0);

#[derive(Clone, PartialEq)]
pub struct TasksProps {
  pub chat: OpenChat,
}

#[derive(Clone, PartialEq)]
struct Row {
  task: Task,
  who: Who,
  begun: u64,
  shows_its_command: bool,
  can_go_to_terminal: bool,
}

pub struct Tasks {
  desk: Desk,
  rows: Memo<Rows<Row>>,
  shown: Signal<Shown>,
  on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync>,
}

impl Component for Tasks {
  type Props = TasksProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<TasksProps>().chat.clone());
    let rows = {
      let (tasks, stops, known) = (chat.tasks.clone(), Stops::of(&chat), desk.known.clone());
      ctx.memo(move || {
        let last_seen = last_seen(&known);
        stops.with(|stops| tasks.with(|tasks| rows(tasks, stops, last_seen)))
      })
    };
    let shown = Signal::new(Shown::NotReadYet);
    {
      let (kept, side, rows, here) = (Kept::of(ctx), desk.side.clone(), rows.clone(), chat.clone());
      ctx.provide(kept.clone());
      let (before, shown) = (kept.get("before", || Ref::new(None)), shown.clone());
      // No memo, for a choice that is not kept any more is taken back, and what is listed can change twice before a render.
      ctx.on_effect(move || {
        let listed: Vec<_> = rows.with(|rows| rows.shown.iter().map(Row::listed).collect());
        let is_read = here.opening.get() == Opening::There;
        let Some(chosen) = side.task_chosen_in(here.here()) else {
          return;
        };
        let now = decide(&listed, is_read, chosen, before.get(), |task| has_output(&kept, task));
        before.set(now.before);
        set(&shown, now.shown);
        if let Some(lost) = chosen.filter(|_| now.forgets_the_choice) {
          side.forgets_the_task(here.here(), lost);
        }
      });
    }
    let on_press = {
      let desk = desk.clone();
      move |picked| match picked {
        Picked::Chosen(task) => desk.side.open(pane_of(&chat, task)),
        Picked::Stop(id) | Picked::GoOn(id) => {
          let tasks = chat.tasks.get_untracked();
          if let Some(task) = tasks.iter().find(|task| task.id == id) {
            let ask = |chat| Ask::StopTask { chat, task: id };
            asks(&desk, &chat, Work::StopTask(id), runs_since(&of_task(task, None)), ask);
          }
        }
      }
    };
    Self {
      desk,
      rows,
      shown,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<TasksProps>().chat.clone();
    let words = Words::of(ctx);
    let (rows, shown) = (self.rows.get(), self.shown.get());
    let (Shown::Row(which) | Shown::Output(which)) = shown else {
      return match shown {
        Shown::Nothing => nothing(&words.t("helpers.no_tasks")),
        _ => Column::new().into(),
      };
    };
    let Some(number) = chat.number.get() else {
      return Column::new().into();
    };
    let label = words.t("helpers.output");
    let row = match shown {
      Shown::Row(which) => rows.shown.iter().find(|row| row.which() == which),
      _ => None,
    };
    let command = row
      .filter(|row| row.shows_its_command)
      .map(|row| row.task.command.clone());
    let props = OutputProps {
      chat,
      number,
      which,
      label,
      command,
      can_go_to_terminal: row.is_some_and(|row| row.can_go_to_terminal) && !self.desk.known.is_away(),
    };
    let below = ctx.mount_keyed::<OutputOfTask>(&format!("{}-{}", which.number, which.begun), props);
    if rows.shown.is_empty() {
      return below;
    }
    let list = List {
      id: "pane-task".into(),
      label: words.t("helpers.commands"),
      items: rows.shown.iter().map(|row| row.says(&words)).collect(),
      chosen: row.map(|row| row.task.id),
      is_whole: false,
      on_press: self.on_press.clone(),
    };
    halves(
      list.stops(!self.desk.known.is_away(), rows.says_why(&words)),
      Some(below),
    )
  }
}

/// Of none if it has gone out of the list just now.
pub(super) fn pane_of(chat: &OpenChat, task: u32) -> Pane {
  let tasks = chat.tasks.get_untracked();
  let listed = tasks.iter().find(|listed| listed.id == task);
  listed.map_or(Pane::TASKS, |task| Pane::of_task(task.id, Some(task.begun)))
}

fn has_output(kept: &Kept, task: Which) -> bool {
  let read = of_output(kept, task).find::<ReadSoFar>(READ);
  read.is_some_and(|read| read.has_something())
}

fn of_output(kept: &Kept, Which { number, begun }: Which) -> Kept {
  kept.within(&format!("{number}-{begun}"))
}

fn rows(tasks: &[Arc<task::Task>], stops: &Stops, last_seen: Option<u64>) -> Rows<Row> {
  let in_background = tasks.iter().filter(|task| task.background);
  let mut rows: Vec<_> = in_background.map(|task| Row::of(task, stops, last_seen)).collect();
  rows.sort_by_key(|row| place(row.task.state));
  let refused = rows.iter().filter_map(|Row { task, .. }| {
    let why = stops.refused(Work::StopTask(task.id), runs_since(task))?;
    Some((task.id, why))
  });
  Rows {
    refused: refused.collect(),
    shown: rows.into(),
  }
}

fn runs_since(task: &Task) -> Option<u64> {
  match task.state {
    State::Running { since } => Some(since),
    State::LastSeen { .. } | State::Done { .. } | State::Failed { .. } | State::Stopped { .. } => None,
  }
}

impl Row {
  fn of(task: &task::Task, stops: &Stops, last_seen: Option<u64>) -> Self {
    let shown = of_task(task, last_seen);
    Self {
      who: task.who.clone(),
      begun: task.begun,
      // What came from the terminal has printed it.
      shows_its_command: !task.shell.is_empty() && !task.from_terminal,
      can_go_to_terminal: task.can_go_to_terminal(),
      task: Task {
        is_stopping: stops.is_on_its_way(Work::StopTask(task.id), runs_since(&shown)),
        ..shown
      },
    }
  }

  fn which(&self) -> Which {
    Which {
      number: self.task.id,
      begun: self.begun,
    }
  }

  fn listed(&self) -> Listed {
    Listed {
      which: self.which(),
      can_go_to_terminal: self.can_go_to_terminal,
    }
  }

  fn says(&self, words: &Words) -> Task {
    let task = with_you(words, self.task.clone());
    Task {
      agent: words.asked_by(&self.who).unwrap_or(task.agent),
      ..task
    }
  }
}

#[derive(Clone, PartialEq)]
struct OutputProps {
  chat: OpenChat,
  number: ChatId,
  which: Which,
  label: Arc<str>,
  command: Option<Arc<str>>,
  can_go_to_terminal: bool,
}

struct OutputOfTask {
  following: Following,
  scroll_of_command: ScrollState,
  brings_back: Arc<dyn Fn() + Send + Sync>,
}

impl Component for OutputOfTask {
  type Props = OutputProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let OutputProps {
      chat, number, which, ..
    } = ctx.props::<OutputProps>().clone();
    let kept = of_output(&Kept::of(ctx), which);
    ctx.provide(kept.clone());
    Self {
      following: Following::goes_on(&desk, &chat, number, which, kept.get(READ, ReadSoFar::default)),
      scroll_of_command: kept.get("command", ScrollState::new),
      brings_back: Arc::new(move || desk.terminals.brings_back(&chat, which.number)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OutputProps {
      which,
      label,
      command,
      can_go_to_terminal,
      ..
    } = ctx.props::<OutputProps>().clone();
    let id = format!("output-of-task-{}", which.number);
    let command = command.map(|command| {
      let command = Column::new()
        .width(ALL)
        .padding_horizontal(Space::Lg)
        .padding_top(Space::Md)
        .child(sent::command(&format!("{id}-command"), &command));
      Column::new().width(ALL).flex_shrink(0.0).child(
        scroll(command)
          .max_height(MOST_OF_COMMAND)
          .scroll_state(self.scroll_of_command.clone()),
      )
    });
    let output = Output {
      id: id.into(),
      label,
      heading: None,
      printed: self.following.printed.clone(),
      stands: Stands::InPane,
    };
    let output = Column::new().width(ALL).flex(1.0).min_height(0.0).child(output);
    let above = can_go_to_terminal.then(|| {
      Element::from(AboveTask {
        on_press: self.brings_back.clone(),
      })
    });
    Column::new()
      .size(ALL, ALL)
      .with_children(above)
      .with_children(command)
      .child(output)
  }
}
