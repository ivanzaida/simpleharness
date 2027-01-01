mod to_try;
mod usage;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::details::{
  Changes, Context, Environment, Held, HeldFile, HeldFiles, Helpers, OnPress, OwnWorktree, Server, ServerState,
  Servers, Tasks, WIDTH_OVER, card_if_any, column_over,
};
use simpleharness_ui::pane::{GoesOn, Helper, Room, Stands, Task};
use simpleharness_ui::step::State;
use simpleharness_ui::theme::Space;
use simpleharness_ui::worktree::{self, Branch};

use self::to_try::{Comes, ToTry};
use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("details", "Details", draw);

const CARD: f32 = 288.0;
const COLUMN: f32 = CARD + Space::Md.px();

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

const DEEP: &str = r"E:\code\harbours\timetables\importers\north\2026\winter\checked-by-hand\second-attempt\ferry-times-of-the-north-harbours";

fn draw(ctx: &mut Ctx) -> Element {
  let now = Clock::of(ctx).now();
  all([
    component("details::column").within(COLUMN, "All cards, to be tried", ToTry::shown()),
    lies_over(),
    component("details::card_if_any").within(COLUMN, "It opens and folds with its distance", Comes::shown()),
    environments(),
    changes(),
    contexts(),
    usage::cards(now),
    helpers(now),
    tasks(now),
    held_files(),
    servers(),
  ])
}

fn nothing() -> OnPress {
  Arc::new(|_, _| {})
}

fn environments() -> Shown {
  let plain = Environment {
    computer: None,
    folder: r"E:\code\ferry-times".into(),
    trusted: 0,
    branch: Some("main".into()),
    worktree: None,
    instructions: Some(Arc::new([])),
    on_press: nothing(),
  };
  let files = |names: &[&str]| Some(names.iter().map(|name| (*name).to_owned()).collect());
  component("details::Environment")
    .within(CARD, "Without instructions", plain.clone())
    .within(
      CARD,
      "With trusted folders",
      Environment {
        trusted: 2,
        instructions: files(&["AGENTS.md"]),
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "Several files with instructions",
      Environment {
        trusted: 1,
        branch: Some("arrival-times".into()),
        instructions: files(&["CLAUDE.md", r"E:\code\AGENTS.md", r"E:\code\docs\how-we-write-tests.md"]),
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "On another computer",
      Environment {
        computer: Some("Mini PC".into()),
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "Names from right to left",
      Environment {
        folder: r"E:\code\לוחות-זמנים".into(),
        branch: Some("זמני-הגעה".into()),
        instructions: files(&["הנחיות.md", r"E:\code\AGENTS.md"]),
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "No branch, and instructions not known yet",
      Environment {
        branch: None,
        instructions: None,
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "In a worktree",
      Environment {
        worktree: Some(OwnWorktree {
          path: r"E:\code\ferry-times\.simpleharness\worktrees\last-csv-row".into(),
          branch: Branch {
            id: "worktree-in-card".into(),
            name: "last-csv-row".into(),
            from: Some("main".into()),
            from_with_commit: Some("main at 326f4f7".into()),
            stands: worktree::Stands::Commits(2),
            files_not_committed: 0,
            lines: None,
            room: Room::Card,
            is_beside: false,
            menu: None,
            is_restoring: false,
            on_restore: Arc::new(|| {}),
          },
        }),
        instructions: files(&["AGENTS.md"]),
        ..plain.clone()
      },
    )
    .within(
      CARD,
      "Worktrees that the chat has made",
      with_worktrees(plain.clone(), false),
    )
    .within(CARD, "The same, opened", with_worktrees(plain.clone(), true))
    .within(
      CARD,
      "Long names",
      Environment {
        folder: DEEP.into(),
        branch: Some("ada/import/arrival-times-of-every-operator-with-tests".into()),
        instructions: files(&["AGENTS-for-everybody-who-works-on-the-importers.md"]),
        ..plain
      },
    )
}

fn with_worktrees(card: Environment, is_open: bool) -> Element {
  let on_restore: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
  let gone = worktree::Stands::Lost {
    why: "folder is gone".into(),
    can_be_restored: true,
  };
  let made = [
    ("old-parser", gone, 0),
    ("csv-crate", worktree::Stands::Merged, 0),
    ("own-reader", worktree::Stands::Commits(1), 2),
    ("tide-tables", worktree::Stands::Commits(4), 0),
    ("gtfs", worktree::Stands::Unchanged, 0),
  ];
  folds(is_open, move |shows_all| {
    let made = made.clone().map(|(name, stands, files_not_committed)| {
      let branch = Branch {
        id: format!("beside-{is_open}-{name}").into(),
        name: name.into(),
        from: Some("main".into()),
        from_with_commit: Some("main at 326f4f7".into()),
        stands,
        files_not_committed,
        lines: None,
        room: Room::Card,
        is_beside: true,
        menu: None,
        is_restoring: false,
        on_restore: on_restore.clone(),
      };
      branch.into()
    });
    card.clone().with_worktrees(&shows_all, made.into())
  })
}

fn lies_over() -> Shown {
  let of = |added, removed| Changes {
    lines: Lines { added, removed },
    on_press: nothing(),
  };
  let cards = [of(23, 1), of(12_412, 9_096)];
  component("details::column_over").within(
    WIDTH_OVER,
    "Over the chat it is as high as its cards",
    column_over(cards.map(Some).map(card_if_any)),
  )
}

fn changes() -> Shown {
  let of = |added, removed| Changes {
    lines: Lines { added, removed },
    on_press: nothing(),
  };
  component("details::Changes")
    .within(CARD, "A few lines", of(23, 1))
    .within(CARD, "Only added", of(57, 0))
    .within(CARD, "Many", of(12_412, 9_096))
}

fn folds(is_open: bool, card: impl Fn(Signal<bool>) -> Element + Send + Sync + 'static) -> Element {
  let card = Arc::new(card);
  Element::component::<Folds>(FoldsProps { is_open, card })
}

#[derive(Clone)]
struct FoldsProps {
  is_open: bool,
  card: Arc<dyn Fn(Signal<bool>) -> Element + Send + Sync>,
}

impl PartialEq for FoldsProps {
  fn eq(&self, other: &Self) -> bool {
    self.is_open == other.is_open && Arc::ptr_eq(&self.card, &other.card)
  }
}

struct Folds {
  is_open: Signal<bool>,
}

impl Component for Folds {
  type Props = FoldsProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_open: Signal::new(ctx.props::<FoldsProps>().is_open),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let card = ctx.props::<FoldsProps>().card.clone();
    card(self.is_open.clone())
  }
}

fn contexts() -> Shown {
  let held = |agent: &str, holds, fits| Held {
    agent: agent.to_owned(),
    holds,
    fits,
  };
  let context = |is_open, holds, fits, agents: Vec<Held>| {
    let agents: Arc<[Held]> = agents.into();
    folds(is_open, move |is_open| {
      Context {
        chosen_agent_holds: holds,
        chosen_agent_fits: fits,
        agents: agents.clone(),
        is_open,
      }
      .into()
    })
  };
  let alone = |holds| {
    let fits = 1_000_000;
    context(false, holds, fits, vec![held("Claude Code", holds, Some(fits))])
  };
  let claude = held("Claude Code", 220_000, Some(1_000_000));
  let codex = held("Codex", 93_000, Some(272_000));
  let full = held("Codex", 251_000, Some(272_000));
  let unknown = held("OpenRouter", 93_000, None);
  component("details::Context")
    .within(CARD, "Just started", alone(30_000))
    .within(CARD, "More than half", alone(610_000))
    .within(CARD, "Nearly full", alone(920_000))
    .within(
      CARD,
      "Opened",
      context(true, 93_000, 272_000, vec![claude.clone(), codex]),
    )
    .within(
      CARD,
      "Opened, one nearly full and one whose size is not known",
      context(true, 220_000, 1_000_000, vec![claude, full, unknown]),
    )
}

fn helper(number: u32, name: &str, agent: &str, stands: Stands) -> Helper {
  Helper {
    number,
    name: name.into(),
    agent: agent.into(),
    worktree: None,
    lines: None,
    stands,
    goes_on: GoesOn::No,
    awaits_answer: false,
  }
}

fn is_done(after: u64) -> Stands {
  Stands::Done { after: Some(after) }
}

fn done(after: u64) -> State {
  State::Done { after: Some(after) }
}

fn five_helpers(now: u64) -> Vec<Helper> {
  vec![
    helper(
      1,
      "tests",
      "DeepSeek",
      Stands::Works {
        since: now - 48 * SECOND,
      },
    ),
    helper(2, "review", "Codex", is_done(2 * MINUTE + 5 * SECOND)),
    helper(3, "changelog", "DeepSeek", is_done(22 * SECOND)),
    helper(4, "docs", "OpenRouter", is_done(MINUTE + 40 * SECOND)),
    helper(5, "error texts", "Claude Code", is_done(52 * SECOND)),
  ]
}

fn helpers(now: u64) -> Shown {
  let card = |helpers: Vec<Helper>, is_open| {
    let (helpers, on_press): (Arc<[Helper]>, _) = (helpers.into(), nothing());
    folds(is_open, move |is_open| {
      Helpers {
        helpers: helpers.clone(),
        is_open,
        on_press: on_press.clone(),
      }
      .into()
    })
  };
  let hundred = |number: u32| {
    let agents = ["DeepSeek", "Codex", "Claude Code"];
    let agent = agents[number as usize % agents.len()];
    let state = match number {
      1..=2 => Stands::Works {
        since: now - u64::from(number) * 71 * SECOND,
      },
      3 => Stands::Failed,
      _ => is_done(u64::from(number) * 7 * SECOND),
    };
    helper(number, &format!("route {number}"), agent, state)
  };
  let winter = Helper {
    worktree: Some("winter".into()),
    lines: Some(Lines {
      added: 212,
      removed: 40,
    }),
    ..helper(
      3,
      "winter",
      "Claude Code",
      Stands::Works {
        since: now - 6 * MINUTE,
      },
    )
  };
  let side_by_side = vec![
    Helper {
      worktree: Some("faster-routes".into()),
      ..helper(1, "routes", "DeepSeek", Stands::WaitsForYou)
    },
    helper(
      2,
      "importer",
      "Codex",
      Stands::AtLimit {
        until: Some("until 16:00".into()),
      },
    ),
    winter,
    helper(4, "error texts", "Codex", Stands::WaitsForPlace),
    helper(5, "last-row", "Codex", Stands::MakesWorktree),
    helper(6, "docs", "Codex", Stands::WaitsFor("Claude Code".into())),
  ];
  component("details::Helpers")
    .within(CARD, "Who needs you comes first", card(side_by_side.clone(), false))
    .within(CARD, "The same, opened", card(side_by_side, true))
    .within(CARD, "One works", card(five_helpers(now)[..1].to_vec(), false))
    .within(
      CARD,
      "Over in every way",
      card(
        vec![
          helper(1, "tests", "DeepSeek", Stands::Failed),
          helper(2, "review", "Codex", Stands::StoppedByYou),
          helper(3, "docs", "OpenRouter", is_done(MINUTE + 14 * SECOND)),
        ],
        false,
      ),
    )
    .within(CARD, "Many", card(five_helpers(now), false))
    .within(CARD, "Many, opened", card(five_helpers(now), true))
    .within(CARD, "A hundred", card((1..=100).map(hundred).collect(), false))
    .within(
      CARD,
      "Long names",
      card(
        vec![
          helper(
            1,
            "check that every importer keeps the last row",
            "DeepSeek",
            Stands::Works {
              since: now - 9 * MINUTE,
            },
          ),
          helper(2, "בדיקות לשורה האחרונה", "Codex", is_done(22 * SECOND)),
        ],
        false,
      ),
    )
}

fn task(id: u32, command: &str, state: State) -> Task {
  Task {
    id,
    command: command.into(),
    agent: "Codex".into(),
    says: None,
    state,
    has_left_programs: false,
    is_stopping: false,
  }
}

fn four_tasks(now: u64) -> Vec<Task> {
  let since = |minutes: u64| State::Running {
    since: now - minutes * MINUTE,
  };
  vec![
    task(1, "cargo test --workspace -- --include-ignored", since(3)),
    task(2, "cargo watch -x test", since(12)),
    task(3, "cargo build --release", done(MINUTE + 8 * SECOND)),
    task(4, "python scripts/fetch_timetables.py --year 2026", done(41 * SECOND)),
  ]
}

fn tasks(now: u64) -> Shown {
  let card = |tasks: Vec<Task>, is_open| {
    let (tasks, on_press): (Arc<[Task]>, _) = (tasks.into(), nothing());
    folds(is_open, move |is_open| {
      Tasks {
        tasks: tasks.clone(),
        is_open,
        on_press: on_press.clone(),
      }
      .into()
    })
  };
  let serve = |state| Task {
    says: Some("Starts the server with the timetables".into()),
    ..task(1, "cargo run -- serve", state)
  };
  let has_left = Task {
    has_left_programs: true,
    ..task(2, "npm run dev &", State::Running { since: now })
  };
  component("details::Tasks")
    .within(
      CARD,
      "One runs",
      card(
        vec![serve(State::Running {
          since: now - 3 * MINUTE,
        })],
        false,
      ),
    )
    .within(
      CARD,
      "Failed, and over with programs that still run",
      card(vec![serve(State::Failed { after: None }), has_left], false),
    )
    .within(CARD, "Many", card(four_tasks(now), false))
    .within(CARD, "Many, opened", card(four_tasks(now), true))
}

fn held_files() -> Shown {
  let card = |files: &[(&str, &str)], is_open| {
    let files = (1..).zip(files).map(|(id, (name, holder))| HeldFile {
      id,
      name: (*name).into(),
      holder: (*holder).into(),
    });
    let (files, on_press): (Arc<[HeldFile]>, _) = (files.collect(), nothing());
    folds(is_open, move |is_open| {
      HeldFiles {
        files: files.clone(),
        is_open,
        on_press: on_press.clone(),
      }
      .into()
    })
  };
  let many = [
    ("feed.rs", "Read the winter timetable"),
    ("import/mod.rs", "this chat"),
    ("search/mod.rs", "this chat"),
    ("a-table-of-every-harbour-of-the-north.csv", "Speed up route search"),
    ("routes.rs", "Speed up route search"),
  ];
  component("details::HeldFiles")
    .within(CARD, "One", card(&many[..1], false))
    .within(CARD, "Many", card(&many, false))
    .within(CARD, "Many, opened", card(&many, true))
}

fn server(name: &str, state: ServerState) -> Server {
  Server {
    name: name.into(),
    state,
  }
}

fn servers() -> Shown {
  use ServerState::{Connects, Failed, NeedsSignIn, WaitsForBrowser, Works};
  let card = |servers: Vec<Server>, is_open| {
    let (servers, on_press): (Arc<[Server]>, _) = (servers.into(), nothing());
    folds(is_open, move |is_open| {
      Servers {
        servers: servers.clone(),
        is_open,
        on_press: on_press.clone(),
      }
      .into()
    })
  };
  let seven = || {
    let works = ["GitHub", "Postgres", "Sentry", "Linear", "Notion", "Slack"];
    let works = works.map(|name| server(name, Works));
    [server("Figma", NeedsSignIn { why: None })]
      .into_iter()
      .chain(works)
      .collect()
  };
  component("details::Servers")
    .within(
      CARD,
      "Two need you",
      card(
        vec![
          server("Figma", NeedsSignIn { why: None }),
          server("Postgres", Failed { why: None }),
          server("GitHub", Works),
        ],
        false,
      ),
    )
    .within(
      CARD,
      "While one is helped",
      card(
        vec![server("Figma", WaitsForBrowser), server("Postgres", Connects)],
        false,
      ),
    )
    .within(
      CARD,
      "It did not help",
      card(
        vec![
          server(
            "Figma",
            NeedsSignIn {
              why: Some("The sign-in was not finished within five minutes.".into()),
            },
          ),
          server(
            "Postgres",
            Failed {
              why: Some(
                "npx could not be started: the network is not reachable, and the package is not on this computer."
                  .into(),
              ),
            },
          ),
        ],
        false,
      ),
    )
    .within(CARD, "Many", card(seven(), false))
    .within(CARD, "Many, opened", card(seven(), true))
}

fn high(height: f32, shows: impl Into<Element>) -> Column {
  Column::new().height(height).child(shows)
}
