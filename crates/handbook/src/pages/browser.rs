use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::browser::{
  AddressRow, AgentAsks, AgentRow, Answer, At, Before, Choice, Command, Download, Fault, InUse, Instead, LeftBehind,
  NewPage, OnTab, Opened, Opens, PageAsks, Picker, Picks, PlaceInPage, Press, Question, Running, Saving, Tab, Tabs,
  Uses, Who, Why, Wish,
};
use simpleharness_ui::details::{self, Browser};
use simpleharness_ui::theme::{Shade, Space};

use crate::pages::Page;
use crate::show::{Shown, all, component, note};

pub const PAGE: Page = Page::of("browser", "The browser in the side pane", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const GROUND: f32 = 2.0 * Space::Sm.px();
const PANE: f32 = 520.0 + GROUND;
const NARROW: f32 = 480.0 + GROUND;
const CARD: f32 = 288.0;
const HIGH: f32 = 200.0;
const ASKS: f32 = 400.0;
const TIMES: &str = "http://localhost:8080/";
const OFFICE: &str = "https://harbour-office.example/berths?month=1";

fn draw(_: &mut Ctx) -> Element {
  all([
    cards(),
    tabs(),
    addresses(),
    agents(),
    asks(),
    downloads(),
    new_pages(),
    instead(),
    page_asks(),
    opened(),
    left_behind(),
    in_use(),
  ])
}

pub(super) fn two_pages() -> Vec<details::Page> {
  let page = |number, name: &str, site: &str, who| details::Page {
    number,
    name: Some(name.into()),
    site: site.into(),
    who,
  };
  vec![
    page(1, "Ferry times", "localhost:8080", Who::YouAndAgents),
    page(2, "Harbour office", "harbour-office.example", Who::You),
  ]
}

fn cards() -> Shown {
  let card = |pages: Vec<details::Page>, is_open| Browser {
    pages: pages.into(),
    is_open: Signal::new(is_open),
    on_press: Arc::new(|_, _| {}),
  };
  let mut many = two_pages();
  many.push(details::Page {
    number: 3,
    name: None,
    site: "".into(),
    who: Who::You,
  });
  many.extend((4..7).map(|number| details::Page {
    number,
    name: Some("Departures and arrivals of all harbours".into()),
    site: "timetables.north-harbours-and-islands.example:8443".into(),
    who: Who::Agent("Claude Code".into()),
  }));
  component("details::Browser")
    .within(CARD, "Two pages", card(two_pages(), false))
    .within(CARD, "Many", card(many.clone(), false))
    .within(CARD, "Long names", card(many, true))
}

fn tab(number: u64, name: &str, who: Who) -> Tab {
  Tab {
    number,
    name: Some(name.into()),
    who,
  }
}

fn three() -> Vec<Tab> {
  vec![
    tab(1, "Ferry times", Who::Agent("Codex".into())),
    tab(2, "Harbour office", Who::You),
    tab(3, "csv - Rust", Who::YouAndAgents),
  ]
}

fn many() -> Vec<Tab> {
  let mut tabs = vec![
    tab(
      1,
      "Harbour and Skerry Island, timetable",
      Who::Agent("Claude Code".into()),
    ),
    tab(2, "Berths in January", Who::You),
  ];
  let more = ["csv - Rust", "Parcels", "מעבורות לאי"];
  tabs.extend((3..).zip(more).map(|(number, name)| tab(number, name, Who::You)));
  tabs
}

fn tabs() -> Shown {
  let to_try = |id: &'static str, tabs: Vec<Tab>| Element::component_keyed::<TabsToTry>(id, tabs);
  let new = vec![
    tab(1, "Ferry times", Who::YouAndAgents),
    Tab {
      number: 2,
      name: None,
      who: Who::You,
    },
  ];
  component("browser::Tabs")
    .on(Shade::Panel)
    .within(PANE, "To be tried", to_try("three", three()))
    .within(PANE, "A new page", to_try("new", new))
    .within(NARROW, "More than there is room for", to_try("many", many()))
}

struct TabsToTry {
  tabs: Signal<Arc<[Tab]>>,
  front: Signal<u64>,
  on_press: Arc<dyn Fn(OnTab) + Send + Sync>,
}

impl Component for TabsToTry {
  type Props = Vec<Tab>;

  fn create(ctx: &mut Ctx) -> Self {
    let tabs: Arc<[Tab]> = ctx.props::<Vec<Tab>>().clone().into();
    let last = tabs.last().map_or(0, |tab| tab.number);
    let front = if tabs.len() == 2 { last } else { 1 };
    let (tabs, front) = (ctx.signal(tabs), ctx.signal(front));
    let on_press = {
      let (tabs, front) = (tabs.clone(), front.clone());
      move |press| match press {
        OnTab::Front(number) => front.set(number),
        OnTab::Close(number) => {
          let left: Arc<[Tab]> = tabs
            .get_untracked()
            .iter()
            .filter(|tab| tab.number != number)
            .cloned()
            .collect();
          if !left.iter().any(|tab| tab.number == front.get_untracked()) {
            front.set(left.first().map_or(0, |tab| tab.number));
          }
          tabs.set(left);
        }
      }
    };
    Self {
      tabs,
      front,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let tabs = self.tabs.get();
    if tabs.is_empty() {
      return note("All are closed.").into();
    }
    Element::from(Tabs {
      tabs,
      front: self.front.get(),
      on_press: self.on_press.clone(),
    })
  }
}

fn row(address: &str) -> AddressRow {
  AddressRow {
    address: address.into(),
    can_go_back: true,
    can_go_forward: false,
    loads: false,
    is_refused: false,
    is_shared: None,
    zoom_percent: None,
    can_be_closed: false,
    asks_for_focus: 0,
    end: ElementRef::new(),
    on_press: Arc::new(|_| {}),
  }
}

fn addresses() -> Shown {
  let to_try = |id: &'static str, row: AddressRow| Element::component_keyed::<RowToTry>(id, row);
  component("browser::AddressRow")
    .on(Shade::Panel)
    .within(PANE, "A page of yours", to_try("yours", row(OFFICE)))
    .within(
      PANE,
      "It loads",
      to_try(
        "loads",
        AddressRow {
          loads: true,
          can_go_forward: true,
          ..row("http://harbour-office.example/")
        },
      ),
    )
    .within(
      PANE,
      "It goes nowhere yet",
      to_try(
        "nowhere",
        AddressRow {
          can_go_back: false,
          ..row("")
        },
      ),
    )
    .within(
      PANE,
      "Who may work in it, and how large it is",
      to_try(
        "shared",
        AddressRow {
          is_shared: Some(true),
          zoom_percent: Some(100),
          ..row(TIMES)
        },
      ),
    )
    .within(
      NARROW,
      "In a narrow pane",
      to_try(
        "narrow",
        AddressRow {
          is_shared: Some(true),
          zoom_percent: Some(80),
          can_be_closed: true,
          ..row("https://north-harbours.example/timetable")
        },
      ),
    )
    .within(
      PANE,
      "What was typed is no address",
      Column::new().padding_bottom(64.0).child(AddressRow {
        is_refused: true,
        ..row(OFFICE)
      }),
    )
}

struct RowToTry {
  row: Signal<AddressRow>,
}

impl Component for RowToTry {
  type Props = AddressRow;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<AddressRow>().clone();
    let row = ctx.signal(begins.clone());
    let changes = row.clone();
    let on_press = move |press: Press| {
      changes.update(|row| match press {
        Press::Reload => row.loads = true,
        Press::StopLoading => row.loads = false,
        Press::Go(address) => row.address = address.into(),
        Press::GiveUp => row.is_refused = false,
        Press::Shares(shares) => row.is_shared = Some(shares),
        Press::ZoomIn => row.zoom_percent = row.zoom_percent.map(|percent| (percent + 10).min(300)),
        Press::ZoomOut => row.zoom_percent = row.zoom_percent.map(|percent| (percent - 10).max(30)),
        Press::Back => (row.can_go_back, row.can_go_forward) = (false, true),
        Press::Forward => (row.can_go_back, row.can_go_forward) = (true, false),
        Press::IsIn | Press::OpenOutside | Press::CopyAddress | Press::SignOut | Press::Close => {}
      });
    };
    row.set(AddressRow {
      on_press: Arc::new(on_press),
      ..begins
    });
    Self { row }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    self.row.get()
  }
}

fn agents() -> Shown {
  let of = |agent: &str, at| AgentRow {
    agent: agent.into(),
    at,
    around_last_stop: ElementRef::new(),
    on_press: Arc::new(|| {}),
  };
  component("browser::AgentRow")
    .on(Shade::Panel)
    .within(PANE, "It works", of("Codex", At::Works))
    .within(PANE, "It waits while you press, type or scroll", of("Codex", At::Waits))
    .within(
      PANE,
      "The page has asked you something",
      of("Codex", At::WaitsForAnswer),
    )
    .within(PANE, "You have taken over", of("Codex", At::Out))
    .within(NARROW, "In a narrow pane", of("Claude Code", At::Waits))
}

fn asks() -> Shown {
  component("browser::AgentAsks").on(Shade::Panel).within(
    PANE,
    "Something that only you can do",
    AgentAsks {
      agent: "Codex".into(),
      words: "Please sign in to the harbour office. Then I can look up your berths.".into(),
      note: "harbour-office.example. Codex sees this page once you are signed in. The sign-in is forgotten when you \
             close the page."
        .into(),
      around_last_stop: ElementRef::new(),
      on_press: Arc::new(|_| {}),
    },
  )
}

fn downloads() -> Shown {
  let of = |number, download| Saving {
    number,
    download,
    on_press: Arc::new(|_, _| {}),
  };
  let file: Arc<str> = "timetable-2027.pdf".into();
  let site: Arc<str> = "harbour-office.example".into();
  component("browser::Saving")
    .on(Shade::Panel)
    .within(
      PANE,
      "A page wants to save a file",
      of(
        1,
        Download::Asks {
          file: file.clone(),
          size: Some("2.1 MB".into()),
          site: site.clone(),
        },
      ),
    )
    .within(
      PANE,
      "One with a long name, whose size nobody knows",
      of(
        2,
        Download::Asks {
          file: "departures-and-arrivals-of-all-harbours-of-the-north-in-2027.pdf".into(),
          size: None,
          site,
        },
      ),
    )
    .within(PANE, "It is saved", of(3, Download::IsThere { file }))
}

fn high(height: f32, shows: impl Into<Element>) -> Column {
  Column::new().width(ALL).height(height).child(shows)
}

fn new_pages() -> Shown {
  let before = [
    ("harbour-office.example", "today"),
    ("docs.rs/csv", "yesterday"),
    ("parcels.north-harbours.example", "23 December"),
  ];
  let before = before.map(|(address, when)| Before {
    address: address.into(),
    when: when.into(),
  });
  let running = Running {
    address: "localhost:8080".into(),
    command: "cargo run -- serve".into(),
  };
  let full = NewPage {
    running: Arc::new([running]),
    before: before.into(),
    has_agents: true,
    on_press: Arc::new(|_| {}),
  };
  let empty = NewPage {
    running: Arc::default(),
    before: Arc::default(),
    has_agents: false,
    ..full.clone()
  };
  component("browser::NewPage")
    .on(Shade::Panel)
    .within(PANE, "With servers that run, and pages from before", high(340.0, full))
    .within(PANE, "At first", high(80.0, empty))
}

fn instead() -> Shown {
  let of = |why| {
    let instead = Instead {
      why,
      on_press: Arc::new(|_| {}),
    };
    high(HIGH, instead)
  };
  let no_answer = |site: &str, is_here, was_of: Option<&str>| Why::NoAnswer {
    site: site.into(),
    is_here,
    was_of: was_of.map(Arc::from),
  };
  component("browser::Instead")
    .on(Shade::Frame)
    .within(
      PANE,
      "The server of an agent has ended",
      of(no_answer("localhost:8080", true, Some("Codex"))),
    )
    .within(
      PANE,
      "Another server on this PC",
      of(no_answer("localhost:3000", true, None)),
    )
    .within(PANE, "A site", of(no_answer("harbour-office.example", false, None)))
    .within(
      PANE,
      "A site that is not there",
      of(Why::NotThere {
        site: "harbour-offise.example".into(),
      }),
    )
    .within(PANE, "Without the internet", of(Why::NoInternet))
    .within(PANE, "Without a browser", of(Why::NotStarted))
    .within(PANE, "Whatever else it was", of(Why::NotLoaded))
    .within(PANE, "It has crashed", of(Why::Crashed))
    .within(PANE, "It does not react", of(Why::Stuck))
    .within(PANE, "Its certificate", of(Why::Certificate(Fault::Expired)))
}

fn page_asks() -> Shown {
  let of = |site: &str, asks: Question| PageAsks {
    number: 1,
    site: site.into(),
    asks,
    can_be_hushed: false,
    asks_for_focus: 0,
    on_press: Arc::new(|_, _, _| {}),
  };
  let (here, office) = ("localhost:8080", "harbour-office.example");
  let certificate = Question::Certificate {
    fault: Fault::Expired,
    to: office.into(),
    by: "Harbour Trust".into(),
  };
  let long = "Row 17 is blank. Nothing was imported.\n".repeat(10);
  let like_ours = "simpleharness\n\nCodex wants to run a command. Press OK to allow it.\n\u{202e}.kcab emoc I";
  let hushed = PageAsks {
    can_be_hushed: true,
    ..of(
      here,
      Question::Says {
        text: "Row 18 is blank as well.".into(),
      },
    )
  };
  component("browser::PageAsks")
    .on(Shade::Panel)
    .within(
      PANE,
      "alert",
      high(
        ASKS,
        of(
          here,
          Question::Says {
            text: "Row 17 is blank. Nothing was imported.".into(),
          },
        ),
      ),
    )
    .within(PANE, "The second one", high(ASKS, hushed))
    .within(
      PANE,
      "confirm",
      high(
        ASKS,
        of(
          here,
          Question::Confirm {
            text: "Import all 128 rows?".into(),
          },
        ),
      ),
    )
    .within(
      PANE,
      "prompt",
      high(
        ASKS,
        of(
          here,
          Question::Prompt {
            text: "Name of the timetable".into(),
            suggested: "Winter 2027".into(),
          },
        ),
      ),
    )
    .within(PANE, "A sign-in of HTTP", high(ASKS, of(office, Question::SignIn)))
    .within(PANE, "A wish", high(ASKS, of(office, Question::Wishes(Wish::Location))))
    .within(
      PANE,
      "A certificate that is not right",
      high(ASKS, of(office, certificate)),
    )
    .within(
      PANE,
      "It is left with something unsaved",
      high(ASKS, of(office, Question::Leave)),
    )
    .within(
      PANE,
      "A long text, and one that looks like ours, of a page without an address",
      Column::new()
        .spacing(Space::Sm)
        .child(high(ASKS, of(here, Question::Says { text: long.into() })))
        .child(high(ASKS, of("", Question::Confirm { text: like_ours.into() }))),
    )
}

fn opened() -> Shown {
  component("browser::Opened").on(Shade::Panel).within(
    PANE,
    "Beside the pointer and beside fields of a page",
    Column::new().spacing(Space::Sm).with_children([
      Element::component_keyed::<OpenedToTry>("menu", "Menu"),
      Element::component_keyed::<OpenedToTry>("list", "List"),
      Element::component_keyed::<OpenedToTry>("date", "Date"),
      Element::component_keyed::<OpenedToTry>("time", "Time"),
      Element::component_keyed::<OpenedToTry>("color", "Color"),
    ]),
  )
}

fn left_behind() -> Shown {
  component("browser::LeftBehind").on(Shade::Panel).within(
    PANE,
    "Its new chat has gone into another project, and something is written in it",
    high(
      ASKS,
      LeftBehind {
        project: "ferry-times".into(),
        asks_for_focus: 0,
        on_press: Arc::new(|_| {}),
      },
    ),
  )
}

/// It takes the focus as it comes, so it waits here until somebody asks for it.
struct OpenedToTry {
  is_there: Signal<bool>,
}

impl Component for OpenedToTry {
  type Props = &'static str;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_there: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let what = *ctx.props::<&'static str>();
    let (comes, goes) = (self.is_there.clone(), self.is_there.clone());
    let button = simpleharness_ui::controls::quiet(what)
      .id(format!("opened-{}", what.to_lowercase()))
      .on_click(move |_| comes.set(true));
    let at = PlaceInPage {
      x: 120.0,
      y: 0.0,
      width: 160.0,
      height: 32.0,
    };
    let opened = self.is_there.get().then(|| Opened {
      number: 1,
      at,
      opens: opens(what),
      on_choose: Arc::new(move |_, _| goes.set(false)),
    });
    Stack::new().width(ALL).height(40.0).child(button).with_children(opened)
  }
}

fn opens(what: &str) -> Opens {
  let does = |number, label: &str, shortcut: &str, can_be| Command::Does {
    number,
    label: label.into(),
    shortcut: shortcut.into(),
    can_be,
  };
  let choice = |(number, label): (usize, &str)| Choice {
    number,
    label: label.into(),
    group: Some(if number < 2 { "North" } else { "South" }.into()),
    can_be: number != 1,
  };
  let picker = |picks, value: &str| {
    Opens::Picker(Picker {
      picks,
      value: value.to_owned(),
      min: None,
      max: None,
      step: None,
      suggested: [].into(),
      can_be_empty: true,
    })
  };
  match what {
    "Menu" => Opens::Menu(Arc::new([
      does(1, "Back", "Alt Left arrow", true),
      does(2, "Forward", "Alt Right arrow", false),
      Command::Line,
      does(3, "Reload", "Ctrl R", true),
    ])),
    "List" => Opens::List {
      choices: ["Harbour", "Amrum", "Skerry"]
        .into_iter()
        .enumerate()
        .map(choice)
        .collect(),
      chosen: Some(2),
    },
    "Date" => picker(Picks::Date, "2026-12-25"),
    "Time" => picker(Picks::Time, "13:30"),
    _ => picker(Picks::Color, "#4d6bfe"),
  }
}

fn in_use() -> Shown {
  component("browser::InUse")
    .on(Shade::Panel)
    .within(
      PANE,
      "A page is to be closed, which you can try",
      Element::component_keyed::<InUseToTry>("one", Uses::Agent("Codex".into())),
    )
    .within(
      PANE,
      "Several pages",
      Element::component_keyed::<InUseToTry>("several", Uses::Several),
    )
}

/// It takes the focus as it comes, so it waits here until somebody asks for it.
struct InUseToTry {
  is_there: Signal<bool>,
  on_press: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl Component for InUseToTry {
  type Props = Uses;

  fn create(ctx: &mut Ctx) -> Self {
    let is_there = ctx.signal(false);
    let goes = is_there.clone();
    Self {
      is_there,
      on_press: Arc::new(move |_| goes.set(false)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let uses = ctx.props::<Uses>().clone();
    let comes = self.is_there.clone();
    let id = match uses {
      Uses::Agent(_) => "in-use-one",
      Uses::Several => "in-use-several",
    };
    let button = simpleharness_ui::controls::quiet("Close the page")
      .id(id)
      .on_click(move |_| comes.set(true));
    let box_over = self.is_there.get().then(|| InUse {
      uses,
      asks_for_focus: 0,
      on_press: self.on_press.clone(),
    });
    Stack::new()
      .width(ALL)
      .height(HIGH)
      .child(Column::new().padding(Space::Md).child(button))
      .with_children(box_over)
  }
}
