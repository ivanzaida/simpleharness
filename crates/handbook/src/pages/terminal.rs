use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::question::Who;
use simpleharness_link::terminal::{Cursor, Modes, Mouse, Running, Runs, Shape, Shell, Size, Types};
use simpleharness_link::told::Told;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::signals::set;
use simpleharness_ui::terminal::{AboveTask, Closing, Does, Recorded, Screen, Terminal};
use simpleharness_ui::theme::{Shade, Space};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("terminal", "The terminal in the side pane", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const PANE: f32 = 400.0 + 2.0 * Space::Sm.px();
const HIGH: f32 = 300.0;
const FOLDER: &str = r"E:\code\ferry-times";

const TESTS: &str = "\x1b[90mPS E:\\code\\ferry-times>\x1b[0m git status --short
 \x1b[31mM\x1b[0m src/import/csv.rs
\x1b[31m??\x1b[0m tests/csv_rows.rs
\x1b[90mPS E:\\code\\ferry-times>\x1b[0m cargo test csv_rows
\x1b[33mwarning: unused variable: `header` at src\\import\\headers\\winter_timetable.rs:118:9\x1b[0m
running 3 tests
test keeps_the_last_row ... \x1b[32mok\x1b[0m
test header_only ... \x1b[32mok\x1b[0m
test blank_line ... \x1b[32mok\x1b[0m
3 passed; 0 failed; finished in 0.02s
\x1b[90mPS E:\\code\\ferry-times>\x1b[0m ";

const IMPORT: &str = "\x1b[90mPS E:\\code\\ferry-times>\x1b[0m cargo run -- harbour.csv
   \x1b[32mCompiling\x1b[0m ferry-times v0.4.0
    \x1b[32mFinished\x1b[0m dev profile in 6.12s
     \x1b[32mRunning\x1b[0m target\\debug\\ferry-times.exe
importing harbour.csv
48 of 128 rows
";

const COLOURS: &str = "\x1b[30mblack \x1b[31mred \x1b[32mgreen \x1b[33myellow \x1b[34mblue \x1b[35mmagenta \x1b[36mcyan \x1b[37mwhite
\x1b[90mblack \x1b[91mred \x1b[92mgreen \x1b[93myellow \x1b[94mblue \x1b[95mmagenta \x1b[96mcyan \x1b[97mwhite\x1b[0m
\x1b[40m black \x1b[41m red \x1b[42m green \x1b[43m yellow \x1b[44m blue \x1b[45m magenta \x1b[46m cyan \x1b[0m
\x1b[100m black \x1b[101m red \x1b[102m green \x1b[103m yellow \x1b[104m blue \x1b[105m magenta \x1b[0m

\x1b[1mbold\x1b[0m \x1b[2mdim\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munderlined\x1b[0m \x1b[9mstruck\x1b[0m \x1b[7m reversed \x1b[0m
\x1b[38;5;208morange\x1b[0m \x1b[38;5;99mviolet\x1b[0m \x1b[38;2;20;20;90mtoo dark for this\x1b[0m
\x1b[48;2;20;60;90m\x1b[38;2;250;220;120m colours of its own \x1b[0m

港の時刻表 harbour timetable
한국어 🚢 ferry
";

const EDITOR: &str = "\x1b[38;5;99muse\x1b[0m std::path::Path;

\x1b[38;5;99mpub fn\x1b[0m parse_row(row: &str) -> Row {
  \x1b[38;5;99mlet\x1b[0m cells = row.split(',');
  Row::of(cells)
}
\x1b[94m~
~
~
~
~
\x1b[0m\x1b[7m src/import/csv.rs          3,5     All \x1b[0m
\x1b[1m-- INSERT --\x1b[0m";

fn draw(_: &mut Ctx) -> Element {
  all([screens(), above_tasks()])
}

#[derive(Clone, PartialEq)]
struct Shows {
  printed: &'static str,
  cursor: (u16, u16, Shape),
  modes: Modes,
  folder: &'static str,
  shell: Shell,
  types: Types,
  is_closed: bool,
}

fn shows(printed: &'static str, cursor: (u16, u16, Shape)) -> Shows {
  Shows {
    printed,
    cursor,
    modes: Modes::default(),
    folder: FOLDER,
    shell: Shell::Works(Runs::Nothing),
    types: Types::All,
    is_closed: false,
  }
}

fn runs(programs: u32) -> Shell {
  Shell::Works(Runs::Programs(Running {
    command: r"target\debug\ferry-times.exe harbour.csv".into(),
    programs,
    since: 0,
  }))
}

fn screens() -> Shown {
  let tests = || shows(TESTS, (11, 24, Shape::Block));
  let import = || shows(IMPORT, (6, 0, Shape::Block));
  let who = Who {
    agent: "Codex".into(),
    helper_of: None,
    helper: None,
    script: None,
  };
  let states = [
    ("ordinary", "At its prompt", tests()),
    (
      "colours",
      "All colours and letters",
      shows(COLOURS, (11, 0, Shape::Bar)),
    ),
    (
      "editor",
      "A program that fills the screen",
      Shows {
        modes: Modes {
          arrows_of_program: true,
          fills_screen: true,
          mouse: Mouse::Drags,
          ..Modes::default()
        },
        shell: runs(1),
        ..shows(EDITOR, (2, 4, Shape::Line))
      },
    ),
    (
      "runs",
      "Something runs for two seconds",
      Shows {
        shell: runs(1),
        ..import()
      },
    ),
    (
      "asks",
      "It is to be closed meanwhile",
      Shows {
        shell: runs(1),
        is_closed: true,
        ..import()
      },
    ),
    (
      "asks-several",
      "Several programs run",
      Shows {
        shell: runs(3),
        is_closed: true,
        ..import()
      },
    ),
    (
      "asks-unknown",
      "Nobody knows whether something runs",
      Shows {
        shell: Shell::Works(Runs::Unknown),
        is_closed: true,
        ..tests()
      },
    ),
    (
      "agent",
      "An agent types",
      Shows {
        types: Types::Agent(who),
        ..tests()
      },
    ),
    (
      "taken-over",
      "After Take over",
      Shows {
        types: Types::OnlyThePerson,
        ..tests()
      },
    ),
    (
      "ended",
      "The shell has ended",
      Shows {
        shell: Shell::Ended(Some(1)),
        ..tests()
      },
    ),
    (
      "ended-unknown",
      "Nobody knows with which code",
      Shows {
        shell: Shell::Ended(None),
        ..tests()
      },
    ),
    (
      "not-started",
      "The shell did not start",
      Shows {
        shell: Shell::NotStarted(Told::said("The system cannot find the file powershell.exe")),
        ..shows("", (0, 0, Shape::Block))
      },
    ),
    (
      "folder-gone",
      "The folder is gone",
      Shows {
        shell: Shell::FolderGone,
        folder: r"E:\code\harbours-and-islands\departures\winter\ferry-times",
        ..shows("", (0, 0, Shape::Block))
      },
    ),
  ];
  let all = component("terminal::Terminal").on(Shade::Panel);
  states.into_iter().fold(all, |all, (id, word, shows)| {
    let terminal = Element::component_keyed::<Played>(id, shows);
    all.within(PANE, word, Column::new().height(HIGH).child(terminal))
  })
}

struct Played {
  screen: Screen,
  /// The question takes the focus as it comes, and nobody has asked for it here.
  is_made: Signal<bool>,
  on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl Component for Played {
  type Props = Shows;

  fn create(ctx: &mut Ctx) -> Self {
    let (screen, size) = (Screen::default(), Signal::new(None::<Size>));
    let Shows {
      printed, cursor, modes, ..
    } = *ctx.props::<Shows>();
    let (row, column, shape) = cursor;
    let cursor = Cursor {
      row,
      column,
      shape,
      blinks: false,
    };
    let recorded = Recorded::new(printed, Some(cursor), modes);
    let on_press = {
      let screen = screen.clone();
      move |does| {
        if let Does::Fits(fits) = does {
          set(&size, Some(fits));
        }
        if let (Does::Fits(_) | Does::Looks, Some(size)) = (does, size.get_untracked()) {
          recorded.play(&screen, 1, size);
        }
      }
    };
    let is_made = ctx.signal(false);
    let makes = is_made.clone();
    ctx.create_timeout(Duration::ZERO, move || set(&makes, true)).start();
    Self {
      screen,
      is_made,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shows {
      folder,
      shell,
      types,
      is_closed,
      ..
    } = ctx.props::<Shows>().clone();
    let runs = match &shell {
      Shell::Works(runs) => runs.clone(),
      _ => Runs::Nothing,
    };
    let terminal = Terminal {
      folder: folder.into(),
      shell,
      types,
      screen: self.screen.clone(),
      asks_for_focus: 0,
      closing: is_closed.then_some(Closing {
        runs,
        asks_for_focus: 0,
      }),
      is_a_mac: IS_A_MAC,
      on_press: self.on_press.clone(),
    };
    Column::new().size(ALL, ALL).inert(!self.is_made.get()).child(terminal)
  }
}

fn above_tasks() -> Shown {
  component("terminal::AboveTask").on(Shade::Panel).within(
    PANE,
    "A task that came from the terminal",
    AboveTask {
      on_press: Arc::new(|| {}),
    },
  )
}
