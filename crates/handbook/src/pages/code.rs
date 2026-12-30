mod texts;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::approval::{FileChange, Part};
use simpleharness_ui::code::{File, Stands};
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::output::{Output, Printed, in_place_of_output};

use self::texts::{CSV_BEFORE, CSV_ROWS, FAILED, RIGHT, RUNNING, SENT, WRONG};
use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("code", "Code", draw);

const PANE: f32 = 520.0;
const CHAT: f32 = 720.0;

const HIGH: f32 = 256.0;
const LOW: f32 = 110.0;

const EACH: Duration = Duration::from_millis(400);

fn draw(_: &mut Ctx) -> Element {
  let file = |id: &str, text: &str, stands| File {
    id: id.into(),
    label: "tests/csv_rows.rs".into(),
    text: text.into(),
    missing: 0,
    stands,
  };
  let long = File {
    label: "timetables/all.csv".into(),
    missing: 3_400_000,
    ..file("file-long", "B1,10:30\n", Stands::InPane)
  };
  let changed = || CSV_BEFORE.replace(WRONG, RIGHT);
  let windows = CSV_BEFORE.replace('\n', "\r\n");
  let trims = "rows.push(parse_row(line.trim_end())?);";
  let hidden = changed()
    .replace(trims, "rows.push(parse_row(line.trim\u{200b}_end())?);")
    .replace("Ok(rows)", "Ok(rows) // \u{202e}syawla ,degnahcnu");
  let endless = format!("route,leaves{}\n", ",stop".repeat(3000));
  let left_out = |bytes| Some(Part::LeftOut { bytes });
  let text = |text: &str| Some(Part::Whole(text.to_owned()));
  let csv = "src/import/csv.rs";
  let moved = Change {
    moved_from: Some("src/reading/csv.rs"),
    ..change("moved", csv, text(CSV_BEFORE), text(CSV_BEFORE))
  };
  let proposed = Change {
    is_proposed: true,
    ..change("long", "timetables/all.csv", text("route\n"), text(&endless))
  };
  let sent = Prints {
    label: "Sent",
    has_heading: true,
    ..prints("sent", SENT, Stands::InChat)
  };
  let cut = Prints {
    bytes_before: 12_400_000,
    ..prints("output-pane", FAILED, Stands::InPane)
  };
  let without_its_middle = Prints {
    bytes_before: 81_000_000,
    bytes_not_kept: 12_400_000,
    ..prints("output-middle", FAILED, Stands::InPane)
  };
  all([
    component("code::File")
      .within(PANE, "In a pane", high(HIGH, file("file", CSV_BEFORE, Stands::InPane)))
      .within(PANE, "The end of a long one is missing", high(LOW, long))
      .within(CHAT, "In a chat", file("file-chat", CSV_ROWS, Stands::InChat)),
    component("diff::Diff")
      .within(
        PANE,
        "Changed",
        high(HIGH, change("changed", csv, text(CSV_BEFORE), text(&changed()))),
      )
      .within(
        PANE,
        "New",
        high(HIGH, change("new", "tests/csv_rows.rs", None, text(CSV_ROWS))),
      )
      .within(
        PANE,
        "Deleted",
        high(HIGH, change("deleted", "tests/csv_rows.rs", text(CSV_ROWS), None)),
      )
      .within(PANE, "Moved", high(LOW, moved))
      .within(
        PANE,
        "What nobody would see",
        high(HIGH, change("hidden", csv, text(CSV_BEFORE), text(&hidden))),
      )
      .within(
        PANE,
        "Without a newline at its end",
        high(
          LOW,
          change("open-end", "timetables/b.csv", text("B1,10:30"), text("B1,10:30\n")),
        ),
      )
      .within(
        PANE,
        "Other line ends",
        high(HIGH, change("line-ends", csv, text(CSV_BEFORE), text(&windows))),
      )
      .within(PANE, "A line that is too long, in a proposal", high(HIGH, proposed))
      .within(
        PANE,
        "Left out",
        high(
          LOW,
          change("left-out", "all.csv", left_out(1_200_000), left_out(1_310_000)),
        ),
      ),
    component("output::Output")
      .within(CHAT, "It grows", Element::component::<Grows>(()))
      .within(CHAT, "Over", prints("output", FAILED, Stands::InChat))
      .within(
        CHAT,
        "Over, and nothing was printed",
        prints("output-none", "", Stands::InChat),
      )
      .within(CHAT, "What went to a tool", sent)
      .within(PANE, "In a pane, without its beginning", high(HIGH, cut))
      .within(
        PANE,
        "The runner has not kept all of it",
        high(HIGH, without_its_middle),
      ),
    component("output::in_place_of_output").within(
      CHAT,
      "Of a command that nobody knows any more",
      in_place_of_output("output-not-kept", "It no longer runs, and what it printed is not kept."),
    ),
  ])
}

fn high(height: f32, shows: impl Into<Element>) -> Column {
  Column::new().height(height).child(shows)
}

fn change(id: &'static str, path: &str, before: Option<Part<String>>, after: Option<Part<String>>) -> Change {
  Change {
    id,
    change: Arc::new(FileChange {
      path: path.to_owned(),
      before,
      after,
    }),
    moved_from: None,
    is_proposed: false,
  }
}

#[derive(Clone, PartialEq)]
struct Change {
  id: &'static str,
  change: Arc<FileChange>,
  moved_from: Option<&'static str>,
  is_proposed: bool,
}

impl From<Change> for Element {
  fn from(change: Change) -> Self {
    Element::component_keyed::<ShowsChange>(change.id, change)
  }
}

struct ShowsChange {
  shown: Shown,
}

impl Component for ShowsChange {
  type Props = Change;

  fn create(_: &mut Ctx) -> Self {
    Self {
      shown: Shown::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let change = ctx.props::<Change>().clone();
    Diff {
      id: change.id.into(),
      label: (&*change.change.path).into(),
      change: change.change,
      moved_from: change.moved_from.map(Arc::from),
      is_proposed: change.is_proposed,
      shown: self.shown.clone(),
    }
  }
}

fn prints(id: &'static str, text: &'static str, stands: Stands) -> Prints {
  Prints {
    id,
    label: "Output",
    has_heading: false,
    text,
    bytes_before: 0,
    bytes_not_kept: 0,
    stands,
  }
}

#[derive(Clone, PartialEq)]
struct Prints {
  id: &'static str,
  label: &'static str,
  has_heading: bool,
  text: &'static str,
  bytes_before: u64,
  bytes_not_kept: u64,
  stands: Stands,
}

impl From<Prints> for Element {
  fn from(prints: Prints) -> Self {
    Element::component_keyed::<ShowsOutput>(prints.id, prints)
  }
}

struct ShowsOutput {
  printed: Signal<Printed>,
}

impl Component for ShowsOutput {
  type Props = Prints;

  fn create(ctx: &mut Ctx) -> Self {
    let Prints {
      text,
      bytes_before,
      bytes_not_kept,
      ..
    } = ctx.props::<Prints>().clone();
    Self {
      printed: Signal::new(Printed {
        pieces: vec![text.into()],
        bytes_before,
        bytes_not_kept,
        is_there: true,
        is_over: true,
        is_gone: false,
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let prints = ctx.props::<Prints>().clone();
    Output {
      id: prints.id.into(),
      label: prints.label.into(),
      heading: prints.has_heading.then(|| prints.label.into()),
      printed: self.printed.clone(),
      stands: prints.stands,
    }
  }
}

struct Grows {
  printed: Signal<Printed>,
  _prints: Interval,
}

impl Component for Grows {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let printed = Signal::new(Printed {
      is_there: true,
      ..Printed::default()
    });
    let prints = ctx.create_interval(EACH, {
      let (printed, next) = (printed.clone(), AtomicUsize::new(0));
      move || {
        let next = next.fetch_add(1, Ordering::Relaxed);
        if let Some(piece) = RUNNING.get(next) {
          printed.update(|printed| {
            printed.pieces.push((*piece).into());
            printed.is_over = next + 1 == RUNNING.len();
          });
        }
      }
    });
    prints.start();
    Self {
      printed,
      _prints: prints,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Output {
      id: "output-grows".into(),
      label: "Output".into(),
      heading: None,
      printed: self.printed.clone(),
      stands: Stands::InChat,
    }
  }
}
