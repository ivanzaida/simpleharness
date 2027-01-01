use std::mem;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::chat::byline;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::code::{self, Stands};
use simpleharness_ui::controls::scroll;
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::helper_task::HelperTask;
use simpleharness_ui::output::{Output, Printed};
use simpleharness_ui::pane::{GoesOn, Helper, Item, List, Picked, Stands as HelperStands, Task, halves};
use simpleharness_ui::reply::{Pressed, Reply};
use simpleharness_ui::step::{State, Word, step};
use simpleharness_ui::theme::Space;

use super::frame::{Frame, Title};
use super::texts::{BUILDS, Edited, SERVES, STEPS, all_lines, fourteen};
use super::{MINUTE, SECOND};
use crate::pages::helper_task::TESTS;

const STOPS: Duration = Duration::from_millis(1500);

type Picks<K> = Arc<dyn Fn(Picked<K>) + Send + Sync>;

struct Files {
  frame: Frame,
  files: Vec<(Edited, Shown)>,
  chosen: Signal<Arc<str>>,
  on_press: Picks<Arc<str>>,
}

impl Files {
  fn new(ctx: &mut Ctx, files: Vec<Edited>) -> Self {
    let chosen = ctx.signal(Arc::from(files[0].path.as_str()));
    let on_press: Picks<Arc<str>> = {
      let chosen = chosen.clone();
      Arc::new(move |picked| {
        if let Picked::Chosen(path) = picked {
          chosen.set(path);
        }
      })
    };
    Self {
      frame: Frame::new(ctx),
      files: files.into_iter().map(|file| (file, Shown::default())).collect(),
      chosen,
      on_press,
    }
  }

  fn draws(&self, id: &'static str, is_applied: bool) -> Element {
    let rows: Vec<_> = self.files.iter().map(|(file, _)| file.row(is_applied)).collect();
    let chosen = self.chosen.get();
    let below = self.files.iter().find(|(file, _)| *file.path == *chosen);
    let below = below.map(|(file, shown)| Diff {
      id: format!("{id}-{chosen}").into(),
      label: chosen.clone(),
      change: Arc::new(file.change()),
      moved_from: file.from.map(Arc::from),
      is_proposed: !is_applied,
      shown: shown.clone(),
    });
    let title = Title {
      id,
      symbol: if is_applied { "file-diff" } else { "pencil" },
      title: "Changes".to_owned(),
      note: format!("{} files", rows.len()),
      lines: Some(all_lines(&rows)),
    };
    let list = List {
      id: format!("{id}-file").into(),
      label: "Changed files".into(),
      items: rows.into(),
      chosen: Some(chosen),
      is_whole: !is_applied,
      on_press: self.on_press.clone(),
    };
    self.frame.draws(title, |pane| match below {
      Some(below) => pane.list(list).below(below),
      None => pane.list(list),
    })
  }
}

pub struct ChangesPane(Files);

impl ChangesPane {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for ChangesPane {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Files::new(ctx, fourteen()))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self.0.draws("changes", true)
  }
}

pub struct ProposedPane(Files);

impl ProposedPane {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for ProposedPane {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let files = fourteen();
    Self(Files::new(ctx, files.into_iter().take(8).collect()))
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self.0.draws("proposed", false)
  }
}

struct Works<T> {
  frame: Frame,
  items: Signal<Vec<T>>,
  chosen: Signal<u32>,
  on_press: Picks<u32>,
  _stops: Timeout,
}

trait CanStop: Item<Key = u32> {
  fn runs(&self) -> bool;
  fn awaits_answer(&mut self) -> &mut bool;
  fn stops_or_goes_on(&mut self, now: u64);
}

impl CanStop for Helper {
  fn runs(&self) -> bool {
    !self.stands.is_over()
  }

  fn awaits_answer(&mut self) -> &mut bool {
    &mut self.awaits_answer
  }

  fn stops_or_goes_on(&mut self, now: u64) {
    (self.stands, self.goes_on) = match self.runs() {
      true => (HelperStands::StoppedByYou, GoesOn::AsBefore),
      false => (HelperStands::Works { since: now }, GoesOn::No),
    };
  }
}

impl CanStop for Task {
  fn runs(&self) -> bool {
    matches!(self.state, State::Running { .. })
  }

  fn awaits_answer(&mut self) -> &mut bool {
    &mut self.is_stopping
  }

  fn stops_or_goes_on(&mut self, _: u64) {
    self.state = State::Stopped { after: None };
  }
}

impl<T: CanStop> Works<T> {
  fn new(ctx: &mut Ctx, items: Vec<T>) -> Self {
    let (items, chosen, clock) = (ctx.signal(items), ctx.signal(1), Clock::of(ctx));
    let stops = ctx.create_timeout(STOPS, {
      let items = items.clone();
      move || {
        items.update(|items| {
          for item in items {
            if mem::take(item.awaits_answer()) {
              item.stops_or_goes_on(clock.now());
            }
          }
        });
      }
    });
    let on_press: Picks<u32> = {
      let (items, chosen, stops) = (items.clone(), chosen.clone(), stops.clone());
      Arc::new(move |picked| match picked {
        Picked::Chosen(number) => chosen.set(number),
        Picked::Stop(number) | Picked::GoOn(number) => {
          items.update(|items| {
            for item in items.iter_mut().filter(|item| item.key() == number) {
              *item.awaits_answer() = true;
            }
          });
          stops.restart();
        }
      })
    };
    Self {
      frame: Frame::new(ctx),
      items,
      chosen,
      on_press,
      _stops: stops,
    }
  }

  fn draws(
    &self,
    (id, symbol): (&'static str, &'static str),
    title: &str,
    below: impl FnOnce(&T) -> Element,
  ) -> Element {
    let items = self.items.get();
    let running = items.iter().filter(|item| item.runs()).count();
    let note = match running {
      0 => format!("{} finished", items.len()),
      running => format!("{running} running"),
    };
    let title = Title {
      id,
      symbol,
      title: title.to_owned(),
      note,
      lines: None,
    };
    let chosen = self.chosen.get();
    let below = items.iter().find(|item| item.key() == chosen).map(below);
    let list = List {
      id: format!("{id}-row").into(),
      label: title.title.as_str().into(),
      items: items.into(),
      chosen: Some(chosen),
      is_whole: false,
      on_press: self.on_press.clone(),
    };
    self.frame.draws(title, |pane| pane.holds(halves(list, below)))
  }
}

pub struct HelpersPane {
  works: Works<Helper>,
  on_link: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl HelpersPane {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for HelpersPane {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let now = Clock::of(ctx).now();
    let helper = |number, name: &str, agent: &str, stands| Helper {
      number,
      name: name.into(),
      agent: agent.into(),
      worktree: None,
      lines: None,
      stands,
      goes_on: if number == 3 { GoesOn::AsBefore } else { GoesOn::No },
      awaits_answer: false,
    };
    let works = |seconds| HelperStands::Works {
      since: now - seconds * SECOND,
    };
    let helpers = vec![
      helper(1, "tests", "DeepSeek", works(48)),
      helper(2, "review", "Codex", works(4)),
      helper(3, "docs", "OpenRouter", HelperStands::Failed),
    ];
    Self {
      works: Works::new(ctx, helpers),
      on_link: Arc::new(|_| {}),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self.works.draws(("helpers", "bot"), "Helpers", |helper| {
      let done = |seconds| State::Done {
        after: Some(seconds * SECOND),
      };
      let id = |what: &str| format!("helper-{}-{what}", helper.number);
      let reads = step(id("read"), done(3), "Explored").about([Word::Plain("2 files".to_owned())]);
      let writes = step(id("write"), done(12), "Wrote").about([Word::Plain("csv_rows.rs".to_owned())]);
      let answer = Reply {
        id: id("answer").into(),
        text: STEPS.into(),
        grows: false,
        on_press: self.on_link.clone(),
      };
      let said = Column::new()
        .padding(Space::Md)
        .spacing(Space::Md)
        .child(HelperTask {
          from: "Claude Code".into(),
          text: TESTS.into(),
          is_later: false,
        })
        .child(byline(&helper.agent, ""))
        .child(reads)
        .child(writes)
        .child(answer);
      scroll(said).height(Dimension::Pct(100.0)).label(&helper.name).into()
    })
  }
}

pub struct TasksPane {
  works: Works<Task>,
  printed: [Signal<Printed>; 2],
}

impl TasksPane {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for TasksPane {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let now = Clock::of(ctx).now();
    let task = |id, command: &str, state| Task {
      id,
      command: command.into(),
      agent: "Codex".into(),
      says: None,
      state,
      has_left_programs: false,
      is_stopping: false,
    };
    let since = now - 3 * MINUTE;
    let after = Some(68 * SECOND);
    let tasks = vec![
      task(1, "cargo run -- serve", State::Running { since }),
      task(2, "cargo build --release", State::Done { after }),
    ];
    let printed = |text: &str, is_over| {
      Signal::new(Printed {
        pieces: vec![text.into()],
        is_there: true,
        is_over,
        ..Printed::default()
      })
    };
    Self {
      works: Works::new(ctx, tasks),
      printed: [printed(SERVES, false), printed(BUILDS, true)],
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self
      .works
      .draws(("tasks", "square-terminal"), "Background tasks", |task| {
        let [serves, builds] = &self.printed;
        Output {
          id: format!("output-of-{}", task.id).into(),
          label: task.command.clone(),
          heading: None,
          printed: if task.id == 1 { serves } else { builds }.clone(),
          stands: Stands::InPane,
        }
        .into()
      })
  }
}

pub struct FilePane {
  frame: Frame,
  text: Arc<str>,
}

impl FilePane {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for FilePane {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let files = fourteen();
    Self {
      frame: Frame::new(ctx),
      text: files[0].text().into(),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let title = Title {
      id: "file",
      symbol: "file-code",
      title: "csv.rs".to_owned(),
      note: "src/import".to_owned(),
      lines: None,
    };
    let file = code::File {
      id: "file-text".into(),
      label: "src/import/csv.rs".into(),
      text: self.text.clone(),
      missing: 0,
      stands: Stands::InPane,
    };
    self.frame.draws(title, |pane| pane.below(file))
  }
}
