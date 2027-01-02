use std::collections::BTreeSet;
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
use simpleharness_ui::step::State;
use simpleharness_ui::terminal::AboveTask;
use simpleharness_ui::theme::Space;

use super::details::work::{of_task, place, with_you};
use super::stops::{Rows, Stops, Work, asks, chosen};
use crate::desk::Desk;
use crate::known::connection::last_seen;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;
use crate::printed::{Following, ReadSoFar};

const ALL: Dimension = Dimension::Pct(100.0);
const MOST_OF_COMMAND: Dimension = Dimension::Px(240.0);

#[derive(Clone, PartialEq)]
pub struct TasksProps {
  pub chat: OpenChat,
  pub task: Option<u32>,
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
  first: Ref<Option<u32>>,
  /// A runner that has begun anew counts from 1 again, so the number alone does not tell whose output it is. It stays when
  /// the task is gone, and with it what is printed.
  follows: Ref<Option<(u32, u64)>>,
  in_the_terminal: Signal<BTreeSet<u32>>,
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
    let kept = Kept::of(ctx);
    let in_the_terminal = kept.get("in_the_terminal", || Signal::new(BTreeSet::new()));
    let before = kept.get("before", || Ref::new(chat.tasks.get_untracked()));
    // It can also have gone while another page was shown.
    if chat.opening.get_untracked() == Opening::There {
      let now = chat.tasks.get_untracked();
      let gone = went_to_the_terminal(&before.get(), &now);
      in_the_terminal.update(|all| all.extend(gone));
      before.set(now);
    }
    {
      let (side, here, went) = (desk.side.clone(), chat.clone(), in_the_terminal.clone());
      ctx.watch(&chat.tasks, move |now| {
        let gone = went_to_the_terminal(&before.get(), now);
        before.set(now.clone());
        if !gone.is_empty() {
          went.update(|all| all.extend(&gone));
          gone.iter().for_each(|task| side.shows_task_no_more(here.here(), *task));
        }
      });
    }
    let on_press = {
      let desk = desk.clone();
      move |picked| match picked {
        Picked::Chosen(task) => desk.side.open(Pane::Tasks { task: Some(task) }),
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
      first: kept.get("first", || Ref::new(None)),
      follows: kept.get("follows", || Ref::new(None)),
      in_the_terminal,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let TasksProps { chat, task } = ctx.props::<TasksProps>().clone();
    let words = Words::of(ctx);
    let (rows, is_read) = (self.rows.get(), chat.opening.get() == Opening::There);
    let in_the_terminal = self.in_the_terminal.get();
    let is_there = |task: &u32| !in_the_terminal.contains(task) || rows.shown.iter().any(|row| row.task.id == *task);
    self.first.set(self.first.get().filter(is_there));
    let task = task.filter(is_there);
    let chosen = chosen(&self.first, task, rows.shown.first().map(|row| row.task.id));
    let Some((task, chat)) = chosen.zip(chat.number.get()) else {
      return match is_read {
        true => nothing(&words.t("helpers.no_tasks")),
        false => Column::new().into(),
      };
    };
    let now = rows.shown.iter().find(|row| row.task.id == task);
    let now = now.map(|row| (task, row.begun));
    let before = || self.follows.get().filter(|(id, _)| *id == task);
    let Some(follows) = now.or_else(before).or(is_read.then_some((task, 0))) else {
      return Column::new().into();
    };
    self.follows.set(Some(follows));
    let label = words.t("helpers.output");
    let shown = rows.shown.iter().find(|row| row.task.id == task);
    let command = shown
      .filter(|row| row.shows_its_command)
      .map(|row| row.task.command.clone());
    let props = OutputProps {
      chat: ctx.props::<TasksProps>().chat.clone(),
      number: chat,
      task,
      begun: follows.1,
      label,
      command,
      can_go_to_terminal: shown.is_some_and(|row| row.can_go_to_terminal) && !self.desk.known.is_away(),
    };
    let below = ctx.mount_keyed::<OutputOfTask>(&format!("{}-{}", follows.0, follows.1), props);
    if rows.shown.is_empty() {
      return below;
    }
    let list = List {
      id: "pane-task".into(),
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

/// Nothing else takes one that still runs out of the list: where the runner breaks off, it has ended before.
fn went_to_the_terminal(before: &[Arc<task::Task>], now: &[Arc<task::Task>]) -> Vec<u32> {
  let is_gone = |task: &&Arc<task::Task>| !now.iter().any(|now| now.id == task.id);
  let could_go = before.iter().filter(|task| task.can_go_to_terminal());
  could_go.filter(is_gone).map(|task| task.id).collect()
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
  task: u32,
  begun: u64,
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
      chat,
      number,
      task,
      begun,
      ..
    } = ctx.props::<OutputProps>().clone();
    let kept = Kept::of(ctx).within(&format!("{task}-{begun}"));
    ctx.provide(kept.clone());
    Self {
      following: Following::goes_on(&desk, number, task, kept.get("read", ReadSoFar::default)),
      scroll_of_command: kept.get("command", ScrollState::new),
      brings_back: Arc::new(move || desk.terminals.brings_back(&chat, task)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OutputProps {
      task,
      label,
      command,
      can_go_to_terminal,
      ..
    } = ctx.props::<OutputProps>().clone();
    let id = format!("output-of-task-{task}");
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
