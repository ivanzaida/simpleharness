use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_link::changes::Lines;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::pane::Room;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::worktree::{Branch, LostFiles, Pick, Picks, Stands, branch_menu};

use crate::support::Screen;
use crate::words::english;

const CARD: u32 = 264;
const PANE: u32 = 496;
const REST: Duration = Duration::from_millis(600);

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn branch(name: &str, stands: Stands, room: Room) -> Branch {
  Branch {
    id: "branch".into(),
    name: name.into(),
    from: Some("main".into()),
    began: Some("main at 326f4f7".into()),
    stands,
    lines: None,
    room,
    menu: None,
    is_restoring: false,
    on_restore: Arc::new(|| {}),
  }
}

fn alone(branch: Branch, width: u32) -> Screen {
  let mut screen = Screen::of((width, 200), move |_| {
    Column::new().id("all").child(branch.clone()).into()
  });
  screen.settle();
  screen
}

fn lost(says: &str, can_be_restored: bool) -> Stands {
  Stands::Lost {
    says: says.into(),
    can_be_restored,
  }
}

#[test]
fn worktree_branch_says_what_is_on_it() {
  let shown = |stands, room, expected: &str, read_out: &str| {
    let mut screen = alone(
      branch("last-csv-row", stands, room),
      if room == Room::Card { CARD } else { PANE },
    );
    assert_eq!(says(&screen, "branch"), expected);
    assert_eq!(screen.label("branch"), read_out);
  };
  for (stands, note) in [
    (Stands::Commits(1), "1 commit"),
    (Stands::Commits(1200), "1,200 commits"),
    (Stands::Merged, "merged"),
    (Stands::NotMerged, "not merged"),
    (Stands::NotCommitted(3), "3 files not committed"),
    (Stands::BeingMade, "being made"),
  ] {
    let read_out = format!("Branch last-csv-row, from main, {note}");
    shown(stands.clone(), Room::Card, &format!("last-csv-row {note}"), &read_out);
    shown(
      stands,
      Room::Pane,
      &format!("last-csv-row · from main {note}"),
      &read_out,
    );
  }
  let read_out = "Branch last-csv-row, from main";
  shown(Stands::Unchanged, Room::Card, "last-csv-row", read_out);
  shown(Stands::NotKnown, Room::Pane, "last-csv-row · from main", read_out);
  shown(
    lost("folder is gone", true),
    Room::Card,
    "last-csv-row · folder is gone Restore",
    "Branch last-csv-row, from main, folder is gone",
  );
  shown(
    lost("can’t be looked into", false),
    Room::Card,
    "last-csv-row · can’t be looked into",
    "Branch last-csv-row, from main, can’t be looked into",
  );
}

#[test]
fn worktree_branch_cuts_its_name_and_never_a_number() {
  let long = "skip-duplicate-imports-from-two-cameras".repeat(2);
  for (stands, note) in [
    (Stands::Commits(2), "2 commits"),
    (lost("folder is gone", true), "Restore"),
  ] {
    let shown = Branch {
      lines: Some(Lines {
        added: 12_345,
        removed: 6_789,
      }),
      ..branch(&long, stands, Room::Pane)
    };
    let mut screen = alone(shown, CARD);
    let says = says(&screen, "branch");
    assert!(says.contains("+12,345 −6,789") && says.ends_with(note), "{says}");
    assert_eq!(screen.sticks_out_of("all"), [""; 0]);
    screen.hover("branch");
    screen.wait(REST);
    assert!(screen.shows("from main at 326f4f7"));
  }
}

#[test]
fn worktree_is_restored_once_and_the_focus_stays_in_its_row() {
  let restored = Arc::new(Mutex::new(0));
  let own = Signal::new((lost("folder is gone", true), false));
  let mut screen = {
    let (own, restored) = (own.clone(), restored.clone());
    let on_restore: Arc<dyn Fn() + Send + Sync> = Arc::new(move || *restored.lock().unwrap() += 1);
    Screen::of((CARD, 200), move |_| {
      let (stands, is_restoring) = own.get();
      let branch = Branch {
        is_restoring,
        on_restore: on_restore.clone(),
        ..branch("last-csv-row", stands, Room::Card)
      };
      Column::new().child(branch).into()
    })
  };
  assert_eq!(screen.label("restore-branch"), "Restore the worktree last-csv-row");
  while screen.focus().as_deref() != Some("restore-branch") {
    screen.key("Tab");
  }
  screen.key("Enter");
  own.set((lost("folder is gone", true), true));
  screen.settle();
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.click("restore-branch");
  assert_eq!(*restored.lock().unwrap(), 1);
  assert_eq!(screen.said("restore-branch", "a11y_busy").as_deref(), Some("true"));
  own.set((Stands::Commits(2), false));
  screen.settle();
  assert!(!screen.is_there("restore-branch"));
}

#[test]
fn worktree_menu_offers_what_can_be_done() {
  let picked = Arc::new(Mutex::new(Vec::new()));
  let shown = |picks: Picks| {
    let (kept, words, picked): (Mutex<Option<Handle>>, _, _) = (Mutex::default(), english(), picked.clone());
    let mut screen = Screen::of((600, 400), move |ctx| {
      let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
      let own = Branch {
        menu: Some(handle.clone()),
        ..branch("winter", Stands::Commits(2), Room::Pane)
      };
      let picked = picked.clone();
      let menu = branch_menu(&words, &handle, "branch", Some(&picks), move |pick| {
        picked.lock().unwrap().push(pick);
      });
      Column::new().width(480.0).child(own).child(menu).into()
    });
    screen.click("branch");
    screen.settle();
    screen
  };
  for (line, pick) in [
    ("branch-changes", Pick::ShowChanges),
    ("branch-open", Pick::OpenFolder),
    ("branch-copy", Pick::CopyPath),
    ("branch-remove", Pick::Remove),
  ] {
    let mut screen = shown(Picks {
      changes: Some(true),
      has_folder: true,
      ..Picks::default()
    });
    assert_eq!(screen.bounds("branch-menu").width, 240.0);
    screen.click(line);
    screen.settle();
    assert_eq!(std::mem::take(&mut *picked.lock().unwrap()), [pick]);
    assert!(!screen.is_there(line), "it is closed");
  }
  let mut screen = shown(Picks {
    changes: Some(false),
    has_folder: true,
    says: Some("Git knows a file “aux.c” in this repository.".into()),
    not_to_be_removed: Some("still working".into()),
  });
  assert_eq!(says(&screen, "branch-remove"), "Remove worktree still working");
  assert!(says(&screen, "branch-menu").starts_with("Git knows a file “aux.c” in this repository."));
  screen.click("branch-remove");
  screen.click("branch-changes");
  assert_eq!(*picked.lock().unwrap(), []);
  assert!(
    !shown(Picks::default()).is_there("branch-changes"),
    "those of a chat have a card"
  );
}

#[test]
fn worktree_menu_is_walked_with_the_arrows() {
  let kept: Mutex<Option<Handle>> = Mutex::default();
  let words = english();
  let mut screen = Screen::of((600, 400), move |ctx| {
    let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
    let own = Branch {
      menu: Some(handle.clone()),
      ..branch("winter", Stands::Commits(2), Room::Pane)
    };
    let picks = handle.is_open().then(|| Picks {
      changes: Some(true),
      has_folder: true,
      ..Picks::default()
    });
    let menu = branch_menu(&words, &handle, "branch", picks.as_ref(), |_| {});
    Column::new().width(480.0).child(own).child(menu).into()
  });
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("branch"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("branch-changes"));
  screen.key("Down");
  assert_eq!(screen.focus().as_deref(), Some("branch-open"));
  screen.key("Esc");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("branch"));
}

#[test]
fn worktree_names_the_files_that_are_lost() {
  let shown = |files: usize, count: usize| {
    let files = (1..=files).map(|number| format!("src/file-{number}.rs")).collect();
    let lost = LostFiles {
      id: "lost".into(),
      files,
      count,
    };
    let mut screen = Screen::of((432, 700), move |_| Column::new().id("all").child(lost.clone()).into());
    screen.settle();
    screen
  };
  let one = shown(1, 1);
  assert_eq!(
    says(&one, "all"),
    "1 file is not committed and will be lost: src/file-1.rs"
  );
  let mut many = shown(7, 1204);
  let says_first = says(&many, "all");
  assert!(
    says_first.starts_with("1,204 files are not committed and will be lost:"),
    "{says_first}"
  );
  assert!(says_first.contains("src/file-3.rs") && !says_first.contains("src/file-4.rs"));
  many.click("lost-more");
  many.settle();
  let all = says(&many, "all");
  assert!(
    all.contains("src/file-7.rs") && all.contains("1,197 more files"),
    "{all}"
  );
}
