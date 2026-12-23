use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::controls::{Rename, icon_button, switch};
use simpleharness_ui::menu::{Handle, item, menu};
use simpleharness_ui::rows::{
  ChatRow, Mark, ProjectRow, badge, card, card_heading, changed, cut, folding, help, row, show_more, sidebar_link,
};
use simpleharness_ui::theme::{Shade, Type};

use crate::pages::Page;
use crate::show::{Shown, all, component, from_the_start, keeps};

pub const PAGE: Page = Page::of("rows", "Rows", draw);

const SIDEBAR: f32 = 264.0;
const CSV: Lines = Lines { added: 23, removed: 1 };

fn draw(ctx: &mut Ctx) -> Element {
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
    component("rows::cut").within(
      SIDEBAR,
      "Longer than its room",
      cut(
        "Skip duplicate imports from two cameras and say so in the log",
        Type::Label,
      ),
    ),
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
      .within(SIDEBAR, "Four are hidden", show_more("show-more", Some(4), || {}))
      .within(SIDEBAR, "All are there", show_more("show-less", None, || {})),
    card_headings(),
    cards(),
    component("rows::sidebar_link").on(Shade::Frame).within(
      SIDEBAR,
      "At rest",
      sidebar_link("square-pen", "New chat").on_click(|_| {}),
    ),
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
        .on_click(|_| {}),
    )
    .wide("Tall", row("csv.rs").symbol("file-code").tall().on_click(|_| {}))
    .on(Shade::Raised)
    .wide("With a symbol", row("ferry-times").symbol("folder").on_click(|_| {}))
    .wide(
      "With a detail",
      row("ferry-times").symbol("folder").detail(r"E:\code").on_click(|_| {}),
    )
    .wide(
      "A command that runs",
      row("cargo run -- serve")
        .symbol("square-terminal")
        .code()
        .running(true)
        .note("3 min")
        .on_click(|_| {}),
    )
    .wide(
      "With something that needs you",
      server("Figma").trouble("Sign in").on_click(|_| {}),
    )
    .wide(
      "With a control",
      server("Postgres")
        .detail("6")
        .control(keeps(true, |_, on| switch("Postgres").bind(on.clone()).into())),
    )
    .wide(
      "With a mark",
      row("Winter timetable parser")
        .detail("ferry-times")
        .mark(Some(Mark::Needs))
        .on_click(|_| {}),
    )
    .wide("Opens something", row("Manage accounts").opens().on_click(|_| {}))
    .wide(
      "Not possible now",
      row("ferry-times").symbol("folder").disabled(true).on_click(|_| {}),
    )
}

fn folded() -> Shown {
  let files = |_: &mut Ctx, open: &Signal<bool>| {
    let files = ["csv.rs", "csv_rows.rs", "routes.rs", "timetable.rs", "lib.rs"];
    let rows = files.map(|name| Element::from(row(name).symbol("file-code").on_click(|_| {})));
    folding("fold-files", open, 3, rows.into()).into()
  };
  component("rows::folding")
    .on(Shade::Raised)
    .within(SIDEBAR, "Folded", keeps(false, files))
    .within(SIDEBAR, "Opened", keeps(true, files))
}

fn card_headings() -> Shown {
  component("rows::card_heading")
    .on(Shade::Raised)
    .wide("Opens a pane", card_heading("Changes").opens().on_click(|_| {}))
    .wide(
      "With the lines of all files",
      card_heading("Changes").lines(Some(CSV)).opens().on_click(|_| {}),
    )
}

fn cards() -> Shown {
  let files = [
    row("csv.rs").symbol("file-code").detail("src/import"),
    row("csv_rows.rs").symbol("file-code").detail("tests"),
  ];
  component("rows::card").wide(
    "With a heading and its rows",
    card()
      .child(card_heading("Changes").lines(Some(CSV)).opens().on_click(|_| {}))
      .with_children(files.map(|file| file.on_click(|_| {}))),
  )
}

#[derive(Clone, PartialEq)]
struct Project {
  name: &'static str,
  mark: Option<Mark>,
  is_folded: bool,
}

fn projects() -> Shown {
  let project = |name, mark, is_folded| {
    let project = Project { name, mark, is_folded };
    keeps(project, |ctx, kept| {
      let folds = kept.clone();
      let Project { name, mark, is_folded } = kept.get();
      ProjectRow {
        id: name.into(),
        name: name.to_owned(),
        folded: is_folded.then_some((2, mark)),
        buttons: vec![
          icon_button("ellipsis", "More").mount(ctx),
          icon_button("square-pen", "New chat").mount(ctx),
        ],
        on_click: Arc::new(move || folds.update(|project| project.is_folded = !project.is_folded)),
      }
      .into()
    })
  };
  component("rows::ProjectRow")
    .on(Shade::Frame)
    .within(SIDEBAR, "Open", project("ferry-times", None, false))
    .within(SIDEBAR, "Folded", project("photo-sorter", None, true))
    .within(
      SIDEBAR,
      "Folded, with a chat that is done",
      project("notes-site", Some(Mark::New), true),
    )
}

fn chat(id: &str, name: &str, age: &str, mark: Option<Mark>, more: Element) -> ChatRow {
  ChatRow {
    id: id.into(),
    name: name.to_owned(),
    mark,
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
    let more = handle.on(icon_button("ellipsis", "More")).id("chat-more").mount(ctx);
    let row = ChatRow {
      on_menu: Arc::new(move |point| handle.open_at(point)),
      ..chat("chat-with-menu", "Broken links on mobile", "5d", None, more)
    };
    let menu = menu(&self.handle)
      .item(item("Rename").id("chat-rename"))
      .separator()
      .item(item("Delete"));
    Column::new().child(row).child(menu)
  }
}

fn chats(ctx: &mut Ctx) -> Shown {
  let mut chat = |id: &str, name: &str, age: &str, mark| {
    let more = icon_button("ellipsis", "More").mount(ctx);
    chat(id, name, age, mark, more)
  };
  let csv = "Last CSV row missing";
  let works = chat("chat-works", csv, "now", Some(Mark::Works));
  let needs = chat("chat-needs", "Winter timetable parser", "4m", Some(Mark::Needs));
  let new = chat("chat-new", "Speed up route search", "2h", Some(Mark::New));
  let read = chat("chat-read", "Read HEIC photo dates", "1d", None);
  let long = chat("chat-long", "Skip duplicate imports from two cameras", "3d", None);
  let open = ChatRow {
    is_selected: true,
    ..chat("chat-open", csv, "now", None)
  };
  let name = Rename {
    id: "chat-name".into(),
    label: "Name of the chat".into(),
    name: csv.into(),
    width: SIDEBAR - 56.0,
    refused: None,
    beside: false,
    save: Arc::new(|_| {}),
    cancel: Arc::new(|| {}),
  };
  let renaming = ChatRow {
    renaming: Some(from_the_start(name)),
    ..chat("chat-renaming", csv, "now", None)
  };
  component("rows::ChatRow")
    .on(Shade::Frame)
    .within(SIDEBAR, "An agent works", works)
    .within(SIDEBAR, "It waits for you", needs)
    .within(SIDEBAR, "Finished, not read yet", new)
    .within(SIDEBAR, "Nothing new", read)
    .within(SIDEBAR, "Open", open)
    .within(SIDEBAR, "A long name", long)
    .within(SIDEBAR, "Its name is being changed", renaming)
    .within(
      SIDEBAR,
      "A right press opens its menu at the pointer",
      ctx.mount::<WithMenu>(()),
    )
}
