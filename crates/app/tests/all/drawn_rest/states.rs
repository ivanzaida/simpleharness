use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness::desk::Desk;
use simpleharness::known::Opening;
use simpleharness::place::Place;
use simpleharness::side::details::{Details, DetailsProps};
use simpleharness_link::chat::Begun;
use simpleharness_link::server::{ServerState, ServerStatus};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, HelperNews, Step, Usage};
use simpleharness_ui::theme::{Shade, Type};

use super::takes;
use crate::panes::{edited, edits};
use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, OPENROUTER, claude, codex, csv, deepseek_flash};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::world::World;

const SHEET: (u32, u32) = (1920, 1040);
const WIDE: f32 = 300.0;
const APART: f32 = 89.0;
const MARGIN: f32 = 32.0;
const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

/// Each chat has a world of its own, for in one of them a server has only one state.
#[test]
fn drawn_rest_the_states_of_the_details() {
  let columns = [
    ("Just started", "Only what applies is shown.", begun()),
    ("Agents at work", "A helper and a server are running.", at_work()),
    (
      "Something needs you",
      "Orange marks what to look at.",
      needs_the_person(),
    ),
    ("Long lists", "Three entries, then Show more.", long()),
    ("Long lists, opened", "The column scrolls if it gets too long.", long()),
  ];
  let stages = columns.map(|(title, says, world)| (title, says, Stage::with(world)));
  let shown: Signal<Vec<Shown>> = Signal::new(Vec::new());
  let draws = {
    let shown = shown.clone();
    move |ctx: &mut Ctx| {
      let columns = shown.get().into_iter();
      let columns = columns.map(|shown| ctx.mount_keyed::<Own>(shown.title, shown));
      Row::new()
        .id("states")
        .size(Dimension::Pct(100.0), Dimension::Pct(100.0))
        .padding(MARGIN)
        .spacing(APART)
        .background(Shade::Panel)
        .with_children(columns.collect::<Vec<_>>())
        .into()
    }
  };
  let mut screen = Screen::of(&stages[0].2, SHEET, draws);
  let window = screen.window();
  let desks = stages.each_ref().map(|(title, says, stage)| Shown {
    title,
    says,
    desk: stage.desk_of(window.clone()),
  });
  for Shown { desk, .. } in &desks {
    desk.places.go(Place::Chat(CSV));
  }
  shown.set(desks.to_vec());
  screen.until("all chats are there", |_| {
    desks.iter().all(|shown| {
      let chat = shown.desk.known.shown().get_untracked();
      chat.number.get_untracked() == Some(CSV) && chat.opening.get_untracked() == Opening::There
    })
  });
  screen.settle();
  // The last two begin alike, and what is found by its id is that of the first of them.
  for more in ["more-servers", "more-helpers"] {
    let (x, y) = screen.bounds(more).center();
    screen.click_at(x + WIDE + APART, y, MouseButton::Left, 1);
    screen.settle();
  }
  screen.leave();
  takes(&mut screen, SHEET, "details-states");
}

fn begun() -> World {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.begins(&claude());
  holds(&mut chat, 30_000, 1_000_000);
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let mut world = scene::world_with(chat);
  world.settings.projects[0].trusted.clear();
  if let Some(around) = world.surroundings.get_mut(FERRY_TIMES) {
    around.instructions.clear();
  }
  world
}

fn at_work() -> World {
  let mut chat = csv(Far::Delegated);
  holds(&mut chat, 220_000, 1_000_000);
  chat.runs(command(2, "cargo run -- serve", 3 * MINUTE, TaskState::Running));
  scene::world_with(chat)
}

fn needs_the_person() -> World {
  let mut chat = csv(Far::Delegated);
  let failed = Failure {
    kind: FailureKind::Other,
    told: Told::said("DeepSeek did not answer."),
  };
  chat.helps(1, HelperNews::Ended(Ended::Failed(failed)));
  edits(&mut chat, vec![edited("tests/csv_rows.rs", 22, 0)]);
  holds(&mut chat, 920_000, 1_000_000);
  chat.ends(Ended::Done);
  let at = scene::now() - MINUTE;
  chat.runs(command(
    2,
    "cargo run -- serve",
    2 * MINUTE,
    TaskState::Ended { code: 1, at },
  ));
  let mut world = scene::world_with(chat);
  world.server(
    "Postgres",
    ServerState::Failed {
      why: Told::said("The program has ended with the exit code 1."),
      output: String::new(),
      again: false,
    },
  );
  world
}

fn long() -> World {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.begins(&claude());
  edits(&mut chat, vec![edited("src/import/csv.rs", 412, 96)]);
  holds(&mut chat, 610_000, 1_000_000);
  let openrouter = Begun {
    agent: "OpenRouter".to_owned(),
    account: OPENROUTER.to_owned(),
    ..deepseek_flash()
  };
  let helpers = [
    ("review", codex(), 125),
    ("changelog", deepseek_flash(), 22),
    ("docs", openrouter, 100),
    ("error texts", claude(), 52),
    ("tests", deepseek_flash(), 48),
  ];
  for (number, (name, by, seconds)) in (1..).zip(helpers) {
    let begun = HelperNews::Begun {
      by,
      name: name.to_owned(),
      task: "Look at it.".to_owned(),
      call: format!("help-{number}"),
      terms: Default::default(),
    };
    chat.helps(number, begun);
    chat.wait(seconds);
    if name != "tests" {
      chat.helps(number, HelperNews::Ended(Ended::Done));
    }
  }
  chat.ends_at(scene::now());
  let at = scene::now() - 2 * MINUTE;
  let built = TaskState::Ended { code: 0, at };
  let tests = "cargo test --workspace --all-features";
  chat.runs(command(1, "cargo build --release", 3 * MINUTE + 8 * SECOND, built));
  chat.runs(command(2, tests, 3 * MINUTE, TaskState::Running));
  chat.runs(command(3, "cargo watch -x test", 12 * MINUTE, TaskState::Running));
  let mut world = scene::world_with(chat);
  for name in ["Sentry", "Linear", "Notion", "Slack"] {
    let mut server = world.settings.servers[0].clone();
    server.name = name.to_owned();
    world.settings.servers.push(server);
    world.servers.push(ServerStatus {
      name: name.to_owned(),
      state: scene::ready(&[("search", "Find something")]),
      signed_in: false,
    });
  }
  world
}

fn holds(chat: &mut Conversation, tokens: u64, fits: u64) {
  chat.step(Step::Context(tokens));
  chat.step(Step::Usage(Usage {
    context_window: Some(fits),
    ..Usage::default()
  }));
}

fn command(id: u32, command: &str, ago: u64, state: TaskState) -> Task {
  Task {
    id,
    who: who("Codex"),
    call: format!("run-{id}"),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: true,
    begun: scene::now() - ago,
    state,
    from_terminal: false,
  }
}

#[derive(Clone)]
struct Shown {
  title: &'static str,
  says: &'static str,
  desk: Desk,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    self.title == other.title
  }
}

struct Own;

impl Component for Own {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = ctx.props::<Shown>().desk.clone();
    ctx.provide(desk);
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { title, says, desk } = ctx.props::<Shown>().clone();
    let chat = desk.known.shown().get();
    let details = ctx.mount_keyed::<Details>(&chat.identity.to_string(), DetailsProps { chat, lie_over: false });
    Column::new()
      .width(WIDE)
      .height(Dimension::Pct(100.0))
      .child(
        Column::new()
          .height(45.0)
          .spacing(6.0)
          .child(Text::new(title).variant(Type::Strong))
          .child(Text::new(says).variant(Type::Label).color(Shade::Soft)),
      )
      .child(details)
  }
}
