use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{Rename, switch};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::rows::{
  ChatRow, Elsewhere, Mark, ProjectRow, Reached, badge, button, card, card_heading, changed, cut, folding, help, row,
  show_more, sidebar_link,
};
use simpleharness_ui::theme::{Radius, Shade, Type};

use crate::pages::Page;
use crate::show::{Shown, all, component, from_the_start, keeps};

pub const PAGE: Page = Page::of("rows", "Rows", draw);

/// With what the ground of a state takes at both sides.
const SIDEBAR: f32 = 276.0;
const CARD: f32 = 304.0;
const FROM_14_20_TO_18_30: u64 = 250 * 60_000;
const LONG: &str = "Skip duplicate imports from two cameras and say so in the log";
const CSV: Lines = Lines { added: 23, removed: 1 };

fn draw(ctx: &mut Ctx) -> Element {
  let words = Words::of(ctx);
  all([
    component("rows::badge")
      .on(Shade::Raised)
      .state("A server", badge("GitHub"))
      .state("Another one", badge("Postgres")),
    component("rows::Mark")
      .state("Needs you", Mark::Needs)
      .state("Works", Mark::Works)
      .state("New", Mark::New),
    lines(),
    component("rows::cut").within(SIDEBAR, "Longer than its room", cut(LONG, Type::Label)),
    component("rows::changed").state("Both", changed(CSV)).state(
      "Only added",
      changed(Lines {
        added: 1204,
        removed: 0,
      }),
    ),
    component("rows::help").state("At rest", help("Sign in")),
    folded(),
    component("rows::show_more")
      .on(Shade::Frame)
      .within(
        SIDEBAR,
        "Four are hidden",
        show_more(&words, "show-more", Some(4), || {}),
      )
      .within(SIDEBAR, "All are there", show_more(&words, "show-less", None, || {})),
    card_headings(),
    cards(),
    component("rows::sidebar_link")
      .on(Shade::Frame)
      .within(
        SIDEBAR,
        "With its keys",
        sidebar_link("square-pen", "New chat").note("Ctrl N").on_click(|_| {}),
      )
      .within(
        SIDEBAR,
        "Without",
        sidebar_link("settings", "Settings").on_click(|_| {}),
      )
      .within(
        SIDEBAR,
        "Open",
        sidebar_link("plug", "MCP servers").selected(true).on_click(|_| {}),
      ),
    component("rows::button")
      .on(Shade::Frame)
      .state("At rest", button(ctx, "ellipsis", "More").mount(ctx)),
    projects(),
    chats(ctx),
  ])
}

fn lines() -> Shown {
  let server = |name: &str| row(name).leading(badge(name));
  component("rows::row")
    .wide(
      "Chosen, with the lines of a file",
      row("csv.rs")
        .symbol("file-code")
        .detail("src/import")
        .lines(Some(CSV))
        .selected(true)
        .in_pane()
        .on_click(|_| {}),
    )
    .wide(
      "In a pane",
      row("csv.rs").symbol("file-code").in_pane().on_click(|_| {}),
    )
    .on(Shade::Raised)
    .within(
      CARD,
      "With a symbol",
      row("ferry-times").symbol("folder").on_click(|_| {}),
    )
    .within(
      CARD,
      "With a detail",
      row("ferry-times").symbol("folder").detail(r"E:\code").on_click(|_| {}),
    )
    .within(
      CARD,
      "With a value",
      row("From")
        .symbol("folder")
        .value(r"D:\apps\simpleharness\data")
        .note("640 MB"),
    )
    .within(
      CARD,
      "A command that runs",
      row("cargo run -- serve")
        .symbol("square-terminal")
        .code()
        .running(true)
        .note("3 min")
        .on_click(|_| {}),
    )
    .within(
      CARD,
      "With something that needs you",
      server("Figma").trouble("Sign in").on_click(|_| {}),
    )
    .within(
      CARD,
      "With a control",
      server("Postgres")
        .detail("6")
        .control(keeps(true, |_, on| switch("Postgres").bind(on.clone()).into())),
    )
    .within(
      CARD,
      "With a mark",
      row("Winter timetable parser")
        .leading(Mark::Needs)
        .trouble("waits for you")
        .on_click(|_| {}),
    )
    .within(
      CARD,
      "A long name gives way to what is beside it",
      row(LONG)
        .symbol("square-terminal")
        .detail("photo-sorter")
        .note("1 command")
        .on_click(|_| {}),
    )
    .within(
      CARD,
      "A long folder gives way to the name",
      row("csv.rs")
        .symbol("file-code")
        .detail("src/import/timetables/winter/checked-by-hand")
        .lines(Some(CSV))
        .on_click(|_| {}),
    )
    .within(CARD, "Opens something", row("Manage accounts").opens().on_click(|_| {}))
    .within(
      CARD,
      "Not possible now",
      row("ferry-times").symbol("folder").disabled(true).on_click(|_| {}),
    )
}

fn folded() -> Shown {
  let files = |ctx: &mut Ctx, open: &Signal<bool>| {
    let files = ["csv.rs", "csv_rows.rs", "routes.rs", "timetable.rs", "lib.rs"];
    let rows = files.map(|name| Element::from(row(name).symbol("file-code").on_click(|_| {})));
    folding(ctx, "fold-files", open, 3, rows.into()).into()
  };
  component("rows::folding")
    .on(Shade::Raised)
    .within(CARD, "Folded", keeps(false, files))
    .within(CARD, "Opened", keeps(true, files))
}

fn card_headings() -> Shown {
  let bar = |width, shade| Row::new().size(width, 6.0).rounded(Radius::Full).background(shade);
  let context = bar(24.0, Shade::Edge).child(bar(8.0, Shade::Link));
  component("rows::card_heading")
    .on(Shade::Raised)
    .within(CARD, "Opens a pane", card_heading("Changes").opens().on_click(|_| {}))
    .within(
      CARD,
      "With the lines of all files",
      card_heading("Changes").lines(Some(CSV)).opens().on_click(|_| {}),
    )
    .within(
      CARD,
      "With a value and a control",
      card_heading("Context")
        .note("34%")
        .control(context)
        .opens()
        .on_click(|_| {}),
    )
    .within(CARD, "Opens nothing", card_heading("Environment"))
}

fn cards() -> Shown {
  let files = [
    row("csv.rs").symbol("file-code").detail("src/import"),
    row("csv_rows.rs").symbol("file-code").detail("tests"),
  ];
  component("rows::card").within(
    CARD,
    "With a heading and its rows",
    card()
      .child(card_heading("Changes").lines(Some(CSV)).opens().on_click(|_| {}))
      .with_children(files.map(|file| file.on_click(|_| {}))),
  )
}

#[derive(Clone, PartialEq)]
struct Project {
  folder: &'static str,
  differs_in: Option<&'static str>,
  mark: Option<Mark>,
  is_folded: bool,
  is_selected: bool,
  elsewhere: Option<Elsewhere>,
}

fn on_mini_pc(reached: Reached) -> Option<Elsewhere> {
  Some(Elsewhere {
    computer: "Mini PC".into(),
    reached,
  })
}

fn projects() -> Shown {
  let project = |folder, mark, is_folded| Project {
    folder,
    differs_in: None,
    mark,
    is_folded,
    is_selected: false,
    elsewhere: None,
  };
  let drawn = |project| {
    keeps(project, |ctx, kept| {
      let folds = kept.clone();
      let Project {
        folder,
        differs_in,
        mark,
        is_folded,
        is_selected,
        elsewhere,
      } = kept.get();
      ProjectRow {
        id: folder.into(),
        folder: folder.to_owned(),
        differs_in: differs_in.map(str::to_owned),
        name: None,
        elsewhere,
        folded: is_folded.then_some((2, mark)),
        is_selected: is_selected && is_folded,
        buttons: vec![
          button(ctx, "ellipsis", "More").mount(ctx),
          button(ctx, "square-pen", "New chat").mount(ctx),
        ],
        on_click: Arc::new(move || folds.update(|project| project.is_folded = !project.is_folded)),
      }
      .into()
    })
  };
  component("rows::ProjectRow")
    .on(Shade::Frame)
    .within(SIDEBAR, "Open", drawn(project(r"E:\code\ferry-times", None, false)))
    .within(SIDEBAR, "Folded", drawn(project(r"E:\code\photo-sorter", None, true)))
    .within(
      SIDEBAR,
      "A long name",
      drawn(project(r"E:\code\timetables-of-the-harbour-office", None, false)),
    )
    .within(
      SIDEBAR,
      "With the name of another one",
      drawn(Project {
        differs_in: Some("client-a"),
        ..project(r"E:\client-a\website", None, true)
      }),
    )
    .within(
      SIDEBAR,
      "With the long name of another one",
      drawn(Project {
        differs_in: Some("northwind-ferries"),
        ..project(r"E:\northwind-ferries\timetables-of-the-harbour-office", None, true)
      }),
    )
    .within(
      SIDEBAR,
      "Only on another computer",
      drawn(Project {
        elsewhere: on_mini_pc(Reached::Well),
        ..project("/home/kim/timetable-bot", Some(Mark::Works), true)
      }),
    )
    .within(
      SIDEBAR,
      "Only on one that is offline",
      drawn(Project {
        elsewhere: on_mini_pc(Reached::Offline),
        ..project("/home/kim/timetable-bot", None, false)
      }),
    )
    .within(
      SIDEBAR,
      "Folded, with a chat that is done",
      drawn(project(r"E:\code\notes-site", Some(Mark::New), true)),
    )
    .within(
      SIDEBAR,
      "Folded, with the chat that is shown",
      drawn(Project {
        is_selected: true,
        ..project(r"E:\code\harbour-signs", None, true)
      }),
    )
}

fn chat(id: &str, name: &str, age: &str, mark: Option<Mark>, more: Element) -> ChatRow {
  ChatRow {
    id: id.into(),
    name: name.to_owned(),
    mark,
    agent: None,
    next_message: None,
    elsewhere: None,
    age: age.to_owned(),
    is_selected: false,
    menu: Some(more),
    renaming: None,
    on_click: Arc::new(|| {}),
    on_menu: Arc::new(|_| {}),
  }
}

struct WithMenu {
  handle: Handle,
}

impl Component for WithMenu {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let handle = self.handle.clone();
    let more = handle.on(button(ctx, "ellipsis", "More")).id("chat-more").mount(ctx);
    let row = ChatRow {
      on_menu: Arc::new(move |point| handle.open_at(point)),
      ..chat("chat-with-menu", "Broken links on mobile", "5d", None, more)
    };
    let menu = menu(&self.handle)
      .item(item("Rename").id("chat-rename").icon("pencil"))
      .item(item("Archive").icon("archive"))
      .separator()
      .item(item("Delete").icon("trash-2"))
      .width(200.0);
    Column::new()
      .child(row.with_open_menu(self.handle.is_open()))
      .child(menu)
  }
}

fn chats(ctx: &mut Ctx) -> Shown {
  let evening = Clock::of(ctx).now() + FROM_14_20_TO_18_30;
  let mut chat = |id: &str, name: &str, age: &str, mark| {
    let more = button(ctx, "ellipsis", "More").mount(ctx);
    chat(id, name, age, mark, more)
  };
  let csv = "Last CSV row missing";
  let works = [
    ("Claude Code", "Claude Code works"),
    ("Codex", "Codex works"),
    ("DeepSeek", "DeepSeek works"),
    ("OpenRouter", "An agent without a colour works"),
  ];
  let works = works.map(|(agent, says)| {
    let row = ChatRow {
      agent: Some(agent.into()),
      ..chat(&format!("chat-works-{agent}"), csv, "now", Some(Mark::Works))
    };
    (says, row)
  });
  let command = chat("chat-works", csv, "now", Some(Mark::Works));
  let needs = chat("chat-needs", "Winter timetable parser", "4m", Some(Mark::Needs));
  let new = chat("chat-new", "Speed up route search", "2h", Some(Mark::New));
  let read = chat("chat-read", "Read HEIC photo dates", "1d", None);
  let long = chat("chat-long", LONG, "3d", None);
  let planned = ["now", "16h"].map(|age| ChatRow {
    next_message: Some(evening),
    ..chat(&format!("chat-planned-{age}"), csv, age, None)
  });
  let [planned, missed] = planned;
  let planned_at_work = ChatRow {
    next_message: Some(evening),
    agent: Some("Codex".into()),
    ..chat("chat-planned-works", csv, "now", Some(Mark::Works))
  };
  let missed = ChatRow {
    mark: Some(Mark::Needs),
    ..missed
  };
  let open = ChatRow {
    is_selected: true,
    ..chat("chat-open", csv, "now", None)
  };
  let name = Rename {
    id: "chat-name".into(),
    label: "Name of the chat".into(),
    name: csv.into(),
    width: 220.0,
    refused: None,
    beside: false,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  };
  let renaming = ChatRow {
    renaming: Some(from_the_start(name)),
    ..chat("chat-renaming", csv, "now", None)
  };
  let elsewhere = [Reached::Well, Reached::OtherVersion, Reached::Offline].map(|reached| ChatRow {
    elsewhere: on_mini_pc(reached),
    ..chat(&format!("chat-elsewhere-{reached:?}"), csv, "3h", None)
  });
  let [there, other_version, offline] = elsewhere;
  let shown = component("rows::ChatRow").on(Shade::Frame);
  let shown = works
    .into_iter()
    .fold(shown, |shown, (says, row)| shown.within(SIDEBAR, says, row));
  shown
    .within(SIDEBAR, "Only a command works", command)
    .within(SIDEBAR, "It waits for you", needs)
    .within(SIDEBAR, "Finished, not read yet", new)
    .within(SIDEBAR, "Nothing new", read)
    .within(SIDEBAR, "On another computer", there)
    .within(SIDEBAR, "On one of another version", other_version)
    .within(SIDEBAR, "On one that is offline", offline)
    .within(SIDEBAR, "Open", open)
    .within(SIDEBAR, "A long name", long)
    .within(SIDEBAR, "Messages are planned in it", planned)
    .within(SIDEBAR, "And its agent works", planned_at_work)
    .within(SIDEBAR, "One of them was missed, not seen yet", missed)
    .within(SIDEBAR, "Its name is being changed", renaming)
    .within(
      SIDEBAR,
      "A right press opens its menu at the pointer",
      ctx.mount::<WithMenu>(()),
    )
}
