use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{field, growing, input, main, quiet};
use simpleharness_ui::dialog::{
  NARROW, WIDTH, buttons, choice, choices, dialog, progress, question, refused, says, to_scan, whole_path,
};
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::going_back::GoingBack;
use simpleharness_ui::rows::{Mark, card, folding, row};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use crate::pages::{Page, imports};
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("dialogs", "Dialogs", draw);

const GONE: &str = "All that was said in it is gone for good. The files it changed stay as they are.";
const WAITS: &str = "A question waits until you open simpleharness again. Messages are planned in 1 chat. If you stop \
                     everything, they are not sent until you open simpleharness again.";
const LONG_PATH: &str = r"E:\Backups of the harbour office\Programs\Timetables and sailings\simpleharness\data";
const UNBROKEN_PATH: &str =
  r"E:\SailingsOfTheLastTenYearsFromEveryHarbourAlongTheCoastWithoutASingleSpaceBetweenThem\simpleharness\data";
const MODES: [(&str, &str, &str); 2] = [
  (
    "eye",
    "Workspace read",
    "Reads in the workspace. Asks before anything else.",
  ),
  (
    "pencil",
    "Workspace write",
    "Edits there too. Asks before anything else.",
  ),
];

fn draw(ctx: &mut Ctx) -> Element {
  let modes = |_: &mut Ctx, chosen: &Signal<&'static str>| {
    let modes = MODES.map(|(symbol, name, says)| {
      let chooses = chosen.clone();
      choice(name, symbol, name, says, chosen.get() == name, move || {
        set(&chooses, name);
      })
    });
    choices("Mode for new chats", modes).into()
  };
  let alone = |id: &str, (symbol, name, says), is_chosen| choice(id, symbol, name, says, is_chosen, || {});
  all([
    component("dialog::choice")
      .on(Shade::Raised)
      .within(WIDTH, "Not chosen", alone("not-chosen", MODES[0], false))
      .within(WIDTH, "Chosen", alone("chosen", MODES[1], true)),
    component("dialog::choices").within(WIDTH, "One of several", keeps("Workspace write", modes)),
    component("dialog::dialog")
      .state("With a field", opens(ctx, "add-server", "Add server", ADD_SERVER))
      .state(
        "Higher than the window",
        opens(ctx, "more-options", "More options", MORE_OPTIONS),
      ),
    component("dialog::question")
      .state(
        "Asks before something is gone",
        opens(ctx, "delete-chat", "Delete chat", DELETE_CHAT),
      )
      .state(
        "Asks while something works",
        opens(ctx, "close-window", "Close the window", CLOSING),
      )
      .state(
        "Asks which of a list",
        opens(ctx, "import-some", "Import", imports::SOME),
      )
      .state(
        "Of a long list",
        opens(ctx, "import-many", "Import many", imports::MANY),
      )
      .state(
        "Says why one was not imported",
        opens(ctx, "import-failed", "One fails", imports::FAILED),
      ),
    component("dialog::buttons").within(
      WIDTH,
      "The main one comes last",
      buttons([quiet("Cancel"), main("Add server")]),
    ),
    component("dialog::progress")
      .within(
        NARROW,
        "Begins",
        progress("bar-begins", "Moving app data", 0, "0 of 640 MB"),
      )
      .within(
        NARROW,
        "Under way",
        progress("bar-under-way", "Moving app data", 33, "214 of 640 MB"),
      )
      .within(
        NARROW,
        "Done",
        progress("bar-done", "Moving app data", 100, "640 of 640 MB"),
      ),
    component("dialog::whole_path")
      .on(Shade::Raised)
      .within(
        NARROW,
        "On one line",
        whole_path("path-short", "From", r"D:\apps\simpleharness\data", "640 MB"),
      )
      .within(
        NARROW,
        "Longer than a line",
        whole_path("path-long", "To", LONG_PATH, "347 GB free"),
      )
      .within(
        NARROW,
        "With no place to break",
        whole_path("path-unbroken", "To", UNBROKEN_PATH, "347 GB free"),
      ),
    component("dialog::to_scan").on(Shade::Raised).within(
      WIDTH,
      "At rest",
      to_scan(
        "to-scan",
        "Code for a phone",
        "relay.kim.dev/418206",
        says("Open simpleharness on the phone and scan this."),
      ),
    ),
    component("dialog::says").within(NARROW, "At rest", says(GONE)),
    component("dialog::refused").within(
      WIDTH,
      "At rest",
      refused("Codex has an account Work already. Take another name, to tell them apart."),
    ),
    going_back(ctx),
  ])
}

const SAID: &str = "Also skip the blank lines between the rows.";
const OWN: &str = "Look whether the new files are there.";
const MINUTE: u64 = 60_000;

fn returning(path: &str, what: Returns) -> Returning {
  let path = path.to_owned();
  Returning { path, what }
}

fn lines(added: u64, removed: u64) -> Option<Lines> {
  Some(Lines { added, removed })
}

fn two() -> Vec<Returning> {
  vec![
    returning("src/import/csv.rs", Returns::AsItWas(lines(1, 1))),
    returning("tests/blank_lines.rs", Returns::IsDeleted),
  ]
}

fn staying() -> Vec<Returning> {
  [
    ("src/import/ics.rs", Stays::ChangedSince),
    ("config/harbour-office.pem", Stays::MayHoldKeys),
    ("data/sailings-of-the-last-ten-years.csv", Stays::TooLarge),
    ("../shared/ports.rs", Stays::OutOfReach),
    ("src/import/gtfs.rs", Stays::NotKept),
    ("target/ferry.lock", Stays::CannotBeWritten),
    ("src/import/dates.rs", Stays::GoesWithAnother),
  ]
  .map(|(path, why)| returning(path, Returns::Stays(why)))
  .into()
}

fn many() -> Vec<Returning> {
  let moved = Returns::To {
    path: "src/times/parse.rs".to_owned(),
    lines: lines(4, 0),
  };
  let mut many = staying();
  many.truncate(2);
  many.extend(two());
  many.extend([
    returning("src/import/parse.rs", moved),
    returning("docs/import.md", Returns::ComesBack),
    returning("src/lib.rs", Returns::AsItWas(lines(2, 0))),
    returning("src/main.rs", Returns::AsItWas(lines(12, 3))),
  ]);
  many
}

fn going_back(ctx: &mut Ctx) -> Shown {
  let mut asks = |id: &'static str, text: &'static str, pictures: usize, files: Option<Vec<Returning>>| {
    let asked = Asked {
      id,
      text,
      pictures,
      planned_by: (id == "back-planned").then_some("Claude Code"),
      files: files.map(Arc::from),
    };
    ctx.mount_keyed::<Asks>(id, asked)
  };
  component("going_back::GoingBack")
    .within(NARROW, "With files", asks("back-two", SAID, 0, Some(two())))
    .within(NARROW, "With many files", asks("back-many", SAID, 1, Some(many())))
    .within(
      NARROW,
      "Every file stays",
      asks("back-staying", SAID, 0, Some(staying())),
    )
    .within(NARROW, "Without files", asks("back-none", SAID, 0, Some(Vec::new())))
    .within(
      NARROW,
      "While somebody looks at the files",
      asks("back-looks", "", 2, None),
    )
    .within(
      NARROW,
      "An agent has planned the message",
      asks("back-planned", OWN, 0, Some(Vec::new())),
    )
}

#[derive(Clone, PartialEq)]
struct Asked {
  id: &'static str,
  text: &'static str,
  pictures: usize,
  planned_by: Option<&'static str>,
  files: Option<Arc<[Returning]>>,
}

struct Asks {
  at: u64,
  puts_back: Signal<bool>,
}

impl Component for Asks {
  type Props = Asked;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      at: Clock::of(ctx).now() - 14 * MINUTE,
      puts_back: Signal::new(true),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Asked {
      id,
      text,
      pictures,
      planned_by,
      files,
    } = ctx.props::<Asked>().clone();
    GoingBack {
      id: id.into(),
      text: text.into(),
      pictures,
      at_in_ms: self.at,
      planned_by: planned_by.map(Arc::from),
      files,
      puts_back: self.puts_back.clone(),
      is_under_way: false,
    }
  }
}

fn opens(ctx: &mut Ctx, id: &'static str, label: &'static str, dialog: Own) -> Element {
  ctx.mount_keyed::<Opens>(id, Opening { id, label, dialog })
}

#[derive(Clone, PartialEq)]
struct Opening {
  id: &'static str,
  label: &'static str,
  dialog: Own,
}

struct Opens {
  dialogs: Dialogs<Own>,
}

impl Component for Opens {
  type Props = Opening;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opening { id, label, dialog } = ctx.props::<Opening>().clone();
    let dialogs = self.dialogs.clone();
    quiet(label).id(id).on_click(move |_| dialogs.open(dialog))
  }
}

const ADD_SERVER: Own = Own {
  name: "add server",
  draws: |ctx, opened| ctx.mount_keyed::<AddServer>(&opened.number().to_string(), opened),
};

struct AddServer {
  dialogs: Dialogs<Own>,
  name: Signal<String>,
}

impl Component for AddServer {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      name: Signal::new("Sentry".to_owned()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    opened.on_enter(close.clone());
    let cancel = close.clone();
    dialog(ctx, &opened, "Add server")
      .child(field("Name", input("Name", &self.name).id("server-name")))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click(move |_| cancel()),
        main("Add server").id("confirm").on_click(move |_| close()),
      ]))
  }
}

const DELETE_CHAT: Own = Own {
  name: "delete chat",
  draws: |ctx, opened| ctx.mount_keyed::<DeleteChat>(&opened.number().to_string(), opened),
};

struct DeleteChat {
  dialogs: Dialogs<Own>,
}

impl Component for DeleteChat {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    let delete = close.clone();
    let chat = row("Speed up route search").detail("ferry-times").note("2h");
    question(ctx, &opened, "Delete this chat?")
      .child(card().child(chat))
      .child(says(GONE))
      .footer(buttons([
        quiet("Delete").id("delete").on_click(move |_| delete()),
        main("Cancel").id("cancel").on_click(move |_| close()),
      ]))
  }
}

const MORE_OPTIONS: Own = Own {
  name: "more options",
  draws: |ctx, opened| ctx.mount_keyed::<MoreOptions>(&opened.number().to_string(), opened),
};

const HEADERS: usize = 8;

struct MoreOptions {
  dialogs: Dialogs<Own>,
  headers: [Signal<String>; HEADERS],
  about: Signal<String>,
}

impl Component for MoreOptions {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      headers: std::array::from_fn(|_| Signal::new(String::new())),
      about: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    opened.on_enter(close.clone());
    let cancel = close.clone();
    let headers = self.headers.iter().zip(1..).map(|(header, number)| {
      let label = format!("Header {number}");
      field(&label, input(&label, header).id(format!("header-{number}")))
    });
    dialog(ctx, &opened, "Add server")
      .children(headers)
      .child(field("About it", growing("About it", &self.about, 6).id("about")))
      .footer(buttons([
        quiet("Cancel").id("cancel").on_click(move |_| cancel()),
        main("Add server").id("confirm").on_click(move |_| close()),
      ]))
  }
}

const CLOSING: Own = Own {
  name: "closing",
  draws: |ctx, opened| ctx.mount_keyed::<Closing>(&opened.number().to_string(), opened),
};

struct Closing {
  dialogs: Dialogs<Own>,
  has_all: Signal<bool>,
}

impl Component for Closing {
  type Props = Opened<Own>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      dialogs: Dialogs::of(ctx),
      has_all: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>().clone();
    let close = {
      let (dialogs, opened) = (self.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    let stop = close.clone();
    let chats = [
      row("Winter timetable parser")
        .leading(Mark::Needs)
        .detail("ferry-times")
        .trouble("waits for you"),
      row("Last CSV row missing")
        .leading(Mark::Works)
        .detail("ferry-times")
        .note("working"),
      row("Skip duplicate imports from two cameras")
        .symbol("square-terminal")
        .detail("photo-sorter")
        .note("1 command"),
      row("Read HEIC photo dates")
        .leading(Mark::Works)
        .detail("photo-sorter")
        .note("working"),
      row("Speed up route search")
        .symbol("clock")
        .detail("ferry-times")
        .note("today at 14:50"),
    ];
    let chats = folding(ctx, "closing-more", &self.has_all, 3, chats.map(Element::from).into());
    question(ctx, &opened, "Keep working without the window?")
      .child(card().child(chats))
      .child(says(WAITS))
      .footer(buttons([
        quiet("Stop everything and close").id("stop").on_click(move |_| stop()),
        main("Close and keep working").id("keep").on_click(move |_| close()),
      ]))
  }
}
