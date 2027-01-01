use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::pane::Room;
use simpleharness_ui::theme::{Shade, Space};
use simpleharness_ui::worktree::{
  Branch, Deleted, DeletedToo, Listed, ListedPicks, LostFile, LostFiles, Pick, PickOfListed, Picks, Stands, Why,
  branch_menu,
};

use crate::pages::Page;
use crate::show::{Shown, all, component, note};

pub const PAGE: Page = Page::of("worktree", "Worktrees", draw);

const CARD: f32 = 288.0;
const PANE: f32 = 496.0;
const QUESTION: f32 = 432.0;
const SETTINGS: f32 = 792.0;

const LONG: &str = "skip-duplicate-imports-from-two-cameras";
const NOT_READABLE: &str = "Git knows a file “aux.c” in this repository, and no file on Windows can be called so.";

fn draw(_: &mut Ctx) -> Element {
  all([in_the_card(), menus(), in_the_settings(), deleted_too(), lost()])
}

fn branch(id: &'static str, name: &str, stands: Stands) -> Begins {
  Begins {
    id,
    name: name.into(),
    from: Some("main".into()),
    stands,
    files_not_committed: 0,
    lines: None,
    room: Room::Card,
    is_beside: false,
    picks: Picks::default(),
  }
}

fn with_files(files_not_committed: usize, begins: Begins) -> Begins {
  Begins {
    files_not_committed,
    ..begins
  }
}

fn beside(files_not_committed: usize, begins: Begins) -> Begins {
  Begins {
    is_beside: true,
    ..with_files(files_not_committed, begins)
  }
}

fn of_helper(id: &'static str, name: &str, stands: Stands, added: u64, removed: u64) -> Begins {
  let branch = branch(id, name, stands);
  Begins {
    lines: Some(Lines { added, removed }),
    room: Room::Pane,
    picks: Picks {
      has_changes: Some(true),
      ..branch.picks
    },
    ..branch
  }
}

fn lost_folder(why: &str, can_be_restored: bool) -> Stands {
  Stands::Lost {
    why: why.into(),
    can_be_restored,
  }
}

fn in_the_card() -> Shown {
  let states = [
    (
      "In the card of a chat",
      branch("own", "last-csv-row", Stands::Commits(2)),
    ),
    ("A long name", branch("long", LONG, Stands::Commits(2))),
    (
      "Nothing is on it yet",
      branch("unchanged", "last-csv-row", Stands::Unchanged),
    ),
    (
      "Something is not committed",
      with_files(3, branch("uncommitted", "last-csv-row", Stands::Unchanged)),
    ),
    (
      "Commits, and something that is not",
      with_files(7, branch("both", "last-csv-row", Stands::Commits(2))),
    ),
    ("While it is made", branch("made", "New worktree", Stands::BeingMade)),
    (
      "Its folder is gone",
      branch("gone", "last-csv-row", lost_folder("folder is gone", true)),
    ),
    (
      "You have removed it",
      Begins {
        picks: Picks {
          is_removed: true,
          ..Picks::default()
        },
        ..branch("removed", "last-csv-row", Stands::Removed)
      },
    ),
    (
      "Beside the chat, and merged",
      beside(0, branch("beside", "csv-crate", Stands::Merged)),
    ),
    (
      "Beside the chat, with files that are not committed",
      beside(2, branch("beside-files", "own-reader", Stands::Commits(1))),
    ),
    (
      "Beside the chat, with a long name",
      beside(2, branch("beside-long", LONG, Stands::Commits(1))),
    ),
    (
      "Beside the chat, and its folder is gone",
      beside(
        0,
        branch("beside-gone", "old-parser", lost_folder("folder is gone", true)),
      ),
    ),
    (
      "Its folder is gone, and a long name",
      branch("gone-long", LONG, lost_folder("folder is gone", true)),
    ),
  ];
  let cards = states.into_iter().fold(
    component("worktree::Branch").on(Shade::Raised),
    |shown, (word, begins)| shown.within(CARD, word, tried(begins)),
  );
  let not_readable = Begins {
    picks: Picks {
      why_unseen: Some(NOT_READABLE.into()),
      ..Picks::default()
    },
    ..branch("unseen", "last-csv-row", lost_folder("can’t be looked into", false))
  };
  let states = [
    (
      "Above the task of a helper that works",
      of_helper("winter", "winter", Stands::Commits(2), 212, 40),
    ),
    (
      "Something is not committed there",
      with_files(1, of_helper("routes-too", "routes", Stands::Commits(1), 38, 12)),
    ),
    (
      "The helper is done",
      of_helper("last-row", "last-row", Stands::NotMerged, 23, 1),
    ),
    (
      "It is merged",
      of_helper("changelog", "changelog", Stands::Merged, 6, 0),
    ),
    (
      "The folder of a helper is gone",
      of_helper("routes", "routes", lost_folder("folder is gone", true), 0, 0),
    ),
  ];
  let panes = states.into_iter().fold(
    cards
      .within(CARD, "Nobody can look into it", tried(not_readable))
      .on(Shade::Panel),
    |shown, (word, begins)| shown.within(PANE, word, tried(begins)),
  );
  panes.within(
    CARD,
    "With little room",
    tried(of_helper("narrow", LONG, Stands::Commits(2), 71, 8)),
  )
}

fn menus() -> Shown {
  let still_works = Begins {
    picks: Picks {
      why_not_removed: Some("still working".into()),
      ..Picks::default()
    },
    ..branch("works", "last-csv-row", Stands::Commits(2))
  };
  let none = Begins {
    picks: Picks {
      has_changes: Some(false),
      ..Picks::default()
    },
    ..of_helper("by-commands", "winter", Stands::Commits(2), 212, 40)
  };
  component("worktree::branch_menu")
    .on(Shade::Raised)
    .within(CARD, "While somebody works in it", tried(still_works))
    .on(Shade::Panel)
    .within(PANE, "Only commands have changed something", tried(none))
}

fn in_list(id: &'static str, name: &str, whose: &str, stands: Stands) -> InList {
  InList {
    id,
    name: name.into(),
    whose: whose.into(),
    stands,
    files_not_committed: 0,
    busy: None,
    refused: None,
    picks: ListedPicks {
      has_folder: true,
      can_open_folder: true,
      ..ListedPicks::default()
    },
  }
}

fn in_the_settings() -> Shown {
  let with_files = |files_not_committed, line| InList {
    files_not_committed,
    ..line
  };
  let made_with_git = in_list(
    "try-libheif",
    "try-libheif",
    "made with git, no chat works in it",
    Stands::Commits(5),
  );
  let unseen = in_list(
    "unseen",
    "old-parser",
    "Last CSV row missing",
    lost_folder("can’t be looked into", false),
  );
  let gone = in_list(
    "route-cache",
    "route-cache",
    "Speed up route search",
    lost_folder("folder is gone", true),
  );
  let works = in_list(
    "winter-timetable",
    "winter-timetable",
    "Winter timetable parser",
    Stands::Commits(2),
  );
  let states = [
    (
      "Commits, and files that are not committed",
      with_files(
        2,
        in_list("own-reader", "own-reader", "Last CSV row missing", Stands::Commits(1)),
      ),
    ),
    (
      "Of a helper",
      with_files(
        3,
        in_list(
          "quoted-commas",
          "quoted-commas",
          "helper “tests” in Last CSV row missing",
          Stands::Unchanged,
        ),
      ),
    ),
    (
      "It is merged",
      in_list("csv-crate", "csv-crate", "Last CSV row missing", Stands::Merged),
    ),
    (
      "While somebody works in it",
      InList {
        busy: Some("still working".into()),
        picks: ListedPicks {
          why_not_removed: Some("still working".into()),
          ..works.picks.clone()
        },
        ..works
      },
    ),
    ("Its folder is gone", gone.clone()),
    (
      "It could not be restored",
      InList {
        id: "refused",
        refused: Some("The branch route-cache is open in another worktree.".into()),
        ..gone
      },
    ),
    (
      "Nobody can look into it",
      InList {
        picks: ListedPicks {
          why_unseen: Some(NOT_READABLE.into()),
          ..unseen.picks.clone()
        },
        ..unseen
      },
    ),
    (
      "Made with git",
      InList {
        picks: ListedPicks {
          is_made_with_git: true,
          ..made_with_git.picks.clone()
        },
        ..made_with_git
      },
    ),
    (
      "Long names",
      with_files(
        148,
        in_list(
          "long-in-list",
          "skip-duplicate-imports-from-two-cameras-and-a-phone",
          "Skip duplicate imports from two harbours that send the same file",
          Stands::Commits(12),
        ),
      ),
    ),
  ];
  states.into_iter().fold(
    component("worktree::Listed").on(Shade::Raised),
    |shown, (word, begins)| {
      let line = Element::component_keyed::<TriedInList>(begins.id, begins);
      shown.within(SETTINGS, word, line)
    },
  )
}

fn deleted_too() -> Shown {
  let deleted = |branch: &str, detail: Option<&str>, note: &str| Deleted {
    branch: branch.into(),
    detail: detail.map(Arc::from),
    note: (!note.is_empty()).then(|| note.into()),
  };
  let too = |id: &str, worktrees: Vec<Deleted>| DeletedToo {
    id: id.into(),
    worktrees: worktrees.into(),
  };
  let many = vec![
    deleted(LONG, None, "12 commits"),
    deleted("tide-tables", None, "4 commits"),
    deleted("csv-crate", None, "merged"),
    deleted("old-parser", Some("folder is gone"), ""),
    deleted("own-reader", None, "1 commit"),
  ];
  component("worktree::DeletedToo")
    .within(
      QUESTION,
      "That of the chat",
      too("too-one", vec![deleted("last-csv-row", None, "2 commits")]),
    )
    .within(
      QUESTION,
      "Those of helpers",
      too(
        "too-helpers",
        vec![
          deleted("winter", Some("still working"), "2 commits"),
          deleted("csv-crate", None, "merged"),
          deleted("quoted-commas", Some("helper “tests”"), "2 commits"),
        ],
      ),
    )
    .within(QUESTION, "Many", too("too-many", many))
}

fn lost() -> Shown {
  let of = |id: &str, why, files: Vec<(Option<&str>, &str)>, count| LostFiles {
    id: id.into(),
    why,
    files: files
      .into_iter()
      .map(|(branch, path)| LostFile {
        branch: branch.map(Arc::from),
        path: path.into(),
      })
      .collect(),
    count,
  };
  let files = |id: &str, names: &[&str], count| {
    let files = names.iter().map(|name| (None, *name)).collect();
    of(id, Why::NotCommitted, files, count)
  };
  let seven = [
    "src/import/csv.rs",
    "tests/csv_rows.rs",
    "notes.md",
    "src/import/gtfs.rs",
    "src/import/json.rs",
    "docs/importers.md",
    "README.md",
  ];
  let deep = format!("{}ferries.csv", "timetables/checked-by-hand/".repeat(6));
  component("worktree::LostFiles")
    .within(
      QUESTION,
      "One of several worktrees",
      of("one", Why::NotCommitted, vec![(Some("winter"), "src/time.rs")], 1),
    )
    .within(
      QUESTION,
      "A long branch",
      of(
        "branches",
        Why::NotCommitted,
        vec![
          (Some(LONG), "src/import/dedupe.rs"),
          (Some(LONG), "tests/fixtures/timetables/two_harbours.rs"),
        ],
        2,
      ),
    )
    .within(
      QUESTION,
      "Ignored by git",
      of("ignored", Why::Ignored, vec![(None, ".env"), (None, "target/")], 2),
    )
    .within(QUESTION, "Seven", files("seven", &seven, 7))
    .within(QUESTION, "More than are named", files("many", &seven, 1204))
    .within(
      QUESTION,
      "Long names",
      files("deep", &[&deep, "notes/\u{202e}fdp.exe"], 2),
    )
}

fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  name: Arc<str>,
  from: Option<Arc<str>>,
  stands: Stands,
  files_not_committed: usize,
  lines: Option<Lines>,
  room: Room,
  is_beside: bool,
  picks: Picks,
}

struct Tried {
  menu: Handle,
  is_restoring: Signal<bool>,
  said: Signal<Option<Pick>>,
  on_restore: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let is_restoring = ctx.signal(false);
    let restores = is_restoring.clone();
    Self {
      menu: Handle::new(ctx),
      is_restoring,
      said: ctx.signal(None),
      on_restore: Arc::new(move || restores.set(true)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<Begins>().clone();
    let id = format!("branch-{}", begins.id);
    let picks = self.menu.is_open().then_some(&begins.picks);
    let said = self.said.clone();
    let menu = branch_menu(&Words::of(ctx), &self.menu, &id, picks, move |pick| {
      said.set(Some(pick))
    });
    let branch = Branch {
      id: id.into(),
      name: begins.name,
      from_with_commit: begins.from.as_ref().map(|from| format!("{from} at 326f4f7").into()),
      from: begins.from,
      stands: begins.stands,
      files_not_committed: begins.files_not_committed,
      lines: begins.lines,
      room: begins.room,
      is_beside: begins.is_beside,
      menu: Some(self.menu.clone()),
      is_restoring: self.is_restoring.get(),
      on_restore: self.on_restore.clone(),
    };
    Column::new()
      .spacing(Space::Xs)
      .child(branch)
      .child(menu)
      .with_children(self.said.get().map(|pick| note(&format!("Pressed: {pick:?}"))))
  }
}

#[derive(Clone, PartialEq)]
struct InList {
  id: &'static str,
  name: Arc<str>,
  whose: Arc<str>,
  stands: Stands,
  files_not_committed: usize,
  busy: Option<Arc<str>>,
  refused: Option<Arc<str>>,
  picks: ListedPicks,
}

struct TriedInList {
  menu: Handle,
  is_restoring: Signal<bool>,
  said: Signal<Option<PickOfListed>>,
  on_pick: Arc<dyn Fn(PickOfListed) + Send + Sync>,
}

impl Component for TriedInList {
  type Props = InList;

  fn create(ctx: &mut Ctx) -> Self {
    let (is_restoring, said) = (ctx.signal(false), ctx.signal(None));
    let (restores, says) = (is_restoring.clone(), said.clone());
    Self {
      menu: Handle::new(ctx),
      is_restoring,
      said,
      on_pick: Arc::new(move |pick| match pick {
        PickOfListed::Restore => restores.set(true),
        _ => says.set(Some(pick)),
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<InList>().clone();
    let listed = Listed {
      id: format!("listed-{}", begins.id).into(),
      name: begins.name,
      whose: begins.whose,
      stands: begins.stands,
      files_not_committed: begins.files_not_committed,
      is_running: begins.busy.is_some(),
      busy: begins.busy,
      is_restoring: self.is_restoring.get(),
      refused: begins.refused,
      picks: begins.picks,
      menu: self.menu.clone(),
      on_pick: self.on_pick.clone(),
    };
    Column::new()
      .spacing(Space::Xs)
      .child(listed)
      .with_children(self.said.get().map(|pick| note(&format!("Pressed: {pick:?}"))))
  }
}
