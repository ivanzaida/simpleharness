mod frame;
mod texts;
mod to_try;

use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::pane::{File, GoesOn, Heading, Helper, Item, List, Pin, Stands, Task, halves, nothing, pane};
use simpleharness_ui::step::State;
use simpleharness_ui::theme::{Shade, Space};

use self::texts::{changed_by_somebody_else, denied_files, fourteen, proposed_files, with_strange_names};
use self::to_try::{ChangesPane, FilePane, HelpersPane, ProposedPane, TasksPane};
use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("pane", "Panes", draw);

const GROUND: f32 = Space::Sm.px();
const PANE: f32 = 520.0 + 2.0 * GROUND;
const NARROW: f32 = 300.0 + 2.0 * GROUND;

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

fn draw(ctx: &mut Ctx) -> Element {
  let now = Clock::of(ctx).now();
  all([panes(), headings(), lists(now), halved(), in_place_of_a_file()])
}

fn panes() -> Shown {
  let empty = |id, title: &str, says| high(240.0, pane(heading(id, title)).empty(says));
  component("pane::pane")
    .on(Shade::Frame)
    .wide("Changes, to be tried", ChangesPane::shown())
    .wide("Helpers, to be tried", HelpersPane::shown())
    .wide("Background tasks, to be tried", TasksPane::shown())
    .wide("What an agent asks to change", ProposedPane::shown())
    .wide("A file", FilePane::shown())
    .within(
      PANE,
      "Pinned, in a chat without changes",
      empty("no-changes", "Changes", "No changes yet"),
    )
    .within(
      PANE,
      "Pinned, in a chat without tasks",
      empty("no-tasks", "Background tasks", "Nothing runs in the background"),
    )
}

fn heading(id: &str, title: &str) -> Heading {
  Heading {
    id: id.into(),
    title: title.to_owned(),
    note: None,
    lines: None,
    adds: None,
    pin: Pin::Off,
    is_large: false,
    on_press: Arc::new(|_| {}),
  }
}

fn headings() -> Shown {
  let changes = Heading {
    note: Some("2 files".to_owned()),
    ..heading("two", "Changes")
  };
  let long = Heading {
    note: Some("src/import/operators/scandinavia/north/harbours".to_owned()),
    ..heading("long", "departures_and_arrivals_of_all_harbours.rs")
  };
  component("pane::Heading")
    .on(Shade::Panel)
    .within(PANE, "At rest", changes.clone())
    .within(
      PANE,
      "Pinned and large, with lines",
      Heading {
        id: "large".into(),
        note: Some("14 files".to_owned()),
        lines: Some(Lines {
          added: 412,
          removed: 96,
        }),
        pin: Pin::On,
        is_large: true,
        ..changes.clone()
      },
    )
    .within(
      PANE,
      "It goes with the turn, so it cannot be pinned",
      Heading {
        id: "proposed".into(),
        note: Some("not applied yet".to_owned()),
        pin: Pin::NotNow,
        ..changes
      },
    )
    .within(
      PANE,
      "With something to add",
      Heading {
        adds: Some("New page".into()),
        ..heading("browser", "Browser")
      },
    )
    .within(
      PANE,
      "Long names",
      Heading {
        id: "long-wide".into(),
        ..long.clone()
      },
    )
    .within(NARROW, "With little room", long)
}

fn list<T: Item>(id: &str, label: &str, items: Vec<T>, chosen: usize) -> List<T> {
  List {
    id: id.into(),
    label: label.into(),
    chosen: items.get(chosen).map(Item::key),
    items: items.into(),
    is_whole: false,
    on_press: Arc::new(|_| {}),
  }
}

fn lists(now: u64) -> Shown {
  let files = || -> Vec<File> { fourteen().iter().map(|edited| edited.row(true)).collect() };
  let helper = |number, name: &str, agent: &str, stands: Stands| Helper {
    number,
    name: name.into(),
    agent: agent.into(),
    worktree: None,
    lines: None,
    goes_on: match &stands {
      Stands::AtLimit { .. } | Stands::StoppedByYou | Stands::Failed => GoesOn::AsBefore,
      _ => GoesOn::No,
    },
    stands,
    awaits_answer: number == 20,
  };
  let changed = |added, removed, helper: Helper| Helper {
    lines: Some(Lines { added, removed }),
    ..helper
  };
  let works = |seconds: u64| Stands::Works {
    since: now - seconds * SECOND,
  };
  let runs = |seconds: u64| State::Running {
    since: now - seconds * SECOND,
  };
  let took = |seconds: u64| State::Done {
    after: Some(seconds * SECOND),
  };
  let two = vec![
    helper(1, "tests", "DeepSeek", works(48)),
    helper(7, "arrivals", "Codex", works(12)),
  ];
  let refused = Arc::from([(1, Arc::from("The background program has not answered in time"))]);
  let long = "skip-duplicate-imports-from-two-cameras";
  let limit = || Stands::AtLimit {
    until: Some("until 16:00".into()),
  };
  let helpers = vec![
    changed(38, 12, helper(1, "routes", "DeepSeek", Stands::WaitsForYou)),
    changed(9, 2, helper(2, "importer", "Codex", limit())),
    changed(212, 40, helper(3, "winter", "Claude Code", works(6 * 60))),
    helper(4, "review of last-row", "DeepSeek", works(48)),
    changed(6, 0, helper(5, "changelog", "Codex", works(22))),
    changed(71, 8, helper(6, long, "Claude Code", works(3 * 60))),
    changed(31, 0, helper(7, "tests", "DeepSeek", works(60))),
    helper(8, "error texts", "Codex", Stands::WaitsForPlace),
    changed(
      23,
      1,
      helper(
        9,
        "last-row",
        "Codex",
        Stands::Done {
          after: Some(252 * SECOND),
        },
      ),
    ),
    changed(4, 4, helper(10, "docs", "Claude Code", Stands::StoppedByYou)),
  ];
  let over = vec![
    Helper {
      goes_on: GoesOn::WithAccount("Work".into()),
      ..helper(11, "importer", "Codex", limit())
    },
    Helper {
      goes_on: GoesOn::WithAccount("Northwind client with a very long name".into()),
      ..helper(12, "winter", "Codex", Stands::AtLimit { until: None })
    },
    helper(20, "routes", "DeepSeek", works(8)),
    helper(13, "arrivals", "Codex", Stands::MakesWorktree),
    helper(16, "harbours", "Codex", Stands::WaitsFor("Claude Code".into())),
    helper(14, "docs", "OpenRouter", Stands::Failed),
    helper(15, "routes", "המודל של עדה", Stands::BrokeOff),
  ];
  let task = |id, command: &str, state| Task {
    id,
    command: command.into(),
    agent: "Codex".into(),
    says: None,
    state,
    has_left_programs: id == 2,
    is_stopping: false,
  };
  let long = format!("cargo test --workspace{}", " --test csv_rows".repeat(250));
  let tasks = vec![
    Task {
      says: Some("Starts the server with the timetables".into()),
      ..task(1, "cargo run -- serve", runs(3 * MINUTE / SECOND))
    },
    task(2, "npm run dev &", runs(20)),
    task(3, &long, runs(12 * MINUTE / SECOND)),
    task(4, "cargo build --release", took(68)),
  ];
  component("pane::List")
    .on(Shade::Panel)
    .within(
      PANE,
      "Six files, then the others",
      list("some", "Changed files", files(), 0),
    )
    .within(
      PANE,
      "The chosen one is among the others",
      high(300.0, list("later", "Changed files", files(), 11)),
    )
    .within(PANE, "Helpers side by side", list("a-helper", "Helpers", helpers, 2))
    .within(PANE, "In other states", list("other", "Helpers", over, 0))
    .within(
      PANE,
      "One was not stopped",
      list("refused", "Helpers", two.clone(), 0).stops(true, refused),
    )
    .within(
      PANE,
      "Nothing can be stopped while the background program is away",
      list("away", "Helpers", two, 0).stops(false, Arc::default()),
    )
    .within(PANE, "Commands", list("a-task", "Commands", tasks, 0))
    .within(
      PANE,
      "Deleted, and changed, by somebody outside of the chat",
      list("on-disk", "Changed files", changed_by_somebody_else(), 0),
    )
    .within(
      PANE,
      "Proposed, and waits for a yes",
      list("proposed", "Files that would change", proposed_files(None), 0),
    )
    .within(
      PANE,
      "The same once it is applied",
      list("applied", "Files that would change", proposed_files(Some("Codex")), 0),
    )
    .within(
      PANE,
      "The same when it was denied",
      list("not-applied", "Files that would change", denied_files(), 0),
    )
    .within(
      PANE,
      "Names of every kind",
      list("strange", "Changed files", with_strange_names(), 1),
    )
    .within(
      NARROW,
      "With little room",
      list("narrow", "Changed files", with_strange_names(), 0),
    )
}

fn halved() -> Shown {
  let list = list("halved", "Changed files", with_strange_names(), 0);
  let below = nothing("ferries.csv is as it was again");
  component("pane::halves").on(Shade::Panel).within(
    PANE,
    "A list, and below it what is chosen there",
    high(300.0, halves(list, Some(below))),
  )
}

fn in_place_of_a_file() -> Shown {
  let long = "departures_and_arrivals_of_all_harbours_between_the_northern_islands_and_the_mainland.sqlite";
  let long = format!("{long} can’t be shown as text or as a picture. It is 4.2 MB large.");
  component("pane::nothing")
    .on(Shade::Panel)
    .within(
      PANE,
      "In place of a file",
      high(160.0, nothing("csv.rs is as it was again")),
    )
    .within(NARROW, "A long name with little room", high(160.0, nothing(&long)))
}

fn high(height: f32, shows: impl Into<Element>) -> Column {
  Column::new().height(height).child(shows)
}
