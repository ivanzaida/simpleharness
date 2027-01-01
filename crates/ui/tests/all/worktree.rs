use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_link::changes::Lines;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::pane::Room;
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};
use simpleharness_ui::worktree::{
  Branch, Deleted, DeletedToo, Listed, ListedPicks, LostFile, LostFiles, Pick, Picks, Stands, Why, branch_menu,
};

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
    from_with_commit: Some("main at 326f4f7".into()),
    stands,
    files_not_committed: 0,
    lines: None,
    room,
    is_beside: false,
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

fn lost(why: &str, can_be_restored: bool) -> Stands {
  Stands::Lost {
    why: why.into(),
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
    (Stands::BeingMade, "being made"),
    (Stands::Removed, "removed"),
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
fn worktree_branch_names_what_would_be_lost_before_its_commits() {
  let shown = |name: &str, stands, files_not_committed, lines, (room, width)| {
    let branch = Branch {
      files_not_committed,
      lines,
      ..branch(name, stands, room)
    };
    let mut screen = alone(branch, width);
    screen.wait(TO_SEE_IT);
    screen
  };
  let lines = Some(Lines {
    added: 212,
    removed: 40,
  });
  for (stands, note) in [
    (Stands::Commits(2), "2 commits, 7 files not committed"),
    (Stands::Merged, "merged, 7 files not committed"),
    (Stands::NotMerged, "not merged, 7 files not committed"),
    (Stands::Unchanged, "7 files not committed"),
  ] {
    let mut pane = shown("winter", stands.clone(), 7, lines, (Room::Pane, PANE));
    assert_eq!(says(&pane, "branch"), format!("winter · from main +212 −40 {note}"));
    assert_eq!(pane.label("branch"), format!("Branch winter, from main, {note}"));
    let mut card = shown("last-csv-row", stands, 7, None, (Room::Card, CARD));
    assert_eq!(says(&card, "branch"), "last-csv-row 7 files not committed");
    assert_eq!(card.label("branch"), format!("Branch last-csv-row, from main, {note}"));
    card.hover("branch");
    card.wait(REST);
    assert!(card.shows(note));
    assert_eq!(card.sticks_out_of("all"), [""; 0]);
  }
  let short = shown("fix", Stands::Merged, 1, None, (Room::Card, 288));
  assert_eq!(
    says(&short, "branch"),
    "fix merged, 1 file not committed",
    "it has room beside a short name"
  );
  let mut long = shown(
    &"winter-".repeat(9),
    Stands::Commits(1200),
    1300,
    lines,
    (Room::Pane, PANE),
  );
  assert!(says(&long, "branch").ends_with("+212 −40 1,300 files not committed"));
  assert_eq!(long.sticks_out_of("all"), [""; 0]);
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
    screen.wait(TO_SEE_IT);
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
      has_changes: Some(true),
      ..Picks::default()
    });
    assert_eq!(screen.bounds("branch-menu").width, 240.0);
    screen.click(line);
    screen.settle();
    assert_eq!(std::mem::take(&mut *picked.lock().unwrap()), [pick]);
    assert!(!screen.is_there(line), "it is closed");
  }
  let mut screen = shown(Picks {
    is_removed: false,
    has_changes: Some(false),
    why_unseen: Some("Git knows a file “aux.c” in this repository.".into()),
    why_not_removed: Some("still working".into()),
    is_elsewhere: true,
  });
  assert!(!screen.is_there("branch-open"), "nobody here can open it");
  assert_eq!(says(&screen, "branch-remove"), "Remove worktree still working");
  assert!(says(&screen, "branch-menu").starts_with("Git knows a file “aux.c” in this repository."));
  screen.click("branch-remove");
  screen.click("branch-changes");
  assert_eq!(*picked.lock().unwrap(), []);
  assert!(
    !shown(Picks::default()).is_there("branch-changes"),
    "those of a chat have a card"
  );
  let mut screen = shown(Picks {
    is_removed: true,
    ..Picks::default()
  });
  assert_eq!(says(&screen, "branch-menu"), "Restore");
  screen.click("branch-restore");
  assert_eq!(*picked.lock().unwrap(), [Pick::Restore]);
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
      has_changes: Some(true),
      ..Picks::default()
    });
    let menu = branch_menu(&words, &handle, "branch", picks.as_ref(), |_| {});
    Column::new().width(480.0).child(own).child(menu).into()
  });
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("branch"));
  screen.wait(TO_SEE_IT);
  assert!(screen.shows("from main at 326f4f7"));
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
fn worktree_menu_puts_its_branch_tip_away() {
  let kept: Mutex<Option<Handle>> = Mutex::default();
  let words = english();
  let mut screen = Screen::of((600, 400), move |ctx| {
    let handle = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
    let own = Branch {
      menu: Some(handle.clone()),
      ..branch("winter", Stands::Commits(2), Room::Pane)
    };
    let picks = handle.is_open().then(|| Picks {
      has_changes: Some(true),
      ..Picks::default()
    });
    let menu = branch_menu(&words, &handle, "branch", picks.as_ref(), |_| {});
    Column::new().width(480.0).child(own).child(menu).into()
  });
  screen.wait(TO_SEE_IT);
  screen.hover("branch");
  screen.wait(REST);
  assert!(screen.shows("from main at 326f4f7"));
  screen.click("branch");
  screen.settle();
  assert!(screen.is_there("branch-menu"));
  assert!(!screen.shows("from main at 326f4f7"), "the tip stays under the menu");
  screen.click("branch-open");
  screen.settle();
  assert!(!screen.is_there("branch-menu"));
  assert!(
    !screen.shows("from main at 326f4f7"),
    "the tip does not come back after the menu"
  );
}

#[test]
fn worktree_names_the_files_that_are_lost() {
  let shown = |files: usize, count: usize| {
    let files = (1..=files).map(|number| LostFile {
      branch: None,
      path: format!("src/file-{number}.rs").into(),
    });
    let lost = LostFiles {
      id: "lost".into(),
      why: Why::NotCommitted,
      files: files.collect(),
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

#[test]
fn worktree_beside_the_chat_says_so_and_names_its_files_in_short() {
  let shown = |stands, files_not_committed| {
    let branch = Branch {
      is_beside: true,
      files_not_committed,
      ..branch("own-reader", stands, Room::Card)
    };
    let mut screen = alone(branch, 288);
    screen.wait(TO_SEE_IT);
    screen
  };
  assert_eq!(
    says(&shown(Stands::Merged, 0), "branch"),
    "own-reader · worktree merged"
  );
  assert_eq!(says(&shown(Stands::Unchanged, 0), "branch"), "own-reader · worktree");
  let gone = shown(lost("folder is gone", true), 0);
  assert_eq!(says(&gone, "branch"), "own-reader · folder is gone Restore");
  let mut files = shown(Stands::Unchanged, 2);
  assert_eq!(says(&files, "branch"), "own-reader · worktree 2 files");
  assert_eq!(
    files.label("branch"),
    "Branch own-reader, from main, 2 files not committed"
  );
  files.hover("branch");
  files.wait(REST);
  assert!(files.shows("2 files not committed"));
}

#[test]
fn worktree_names_those_that_go_with_a_chat() {
  let shown = |many: usize| {
    let worktrees = (1..=many).map(|number| Deleted {
      branch: format!("branch-{number}").into(),
      detail: (number == 2).then(|| "helper “tests”".into()),
      note: (number == 1).then(|| "merged".into()),
    });
    let too = DeletedToo {
      id: "too".into(),
      worktrees: worktrees.collect(),
    };
    let mut screen = Screen::of((432, 700), move |_| Column::new().id("all").child(too.clone()).into());
    screen.settle();
    screen
  };
  assert_eq!(says(&shown(1), "all"), "Its worktree is deleted too: branch-1 merged");
  let mut five = shown(5);
  assert_eq!(
    says(&five, "all"),
    "Its 5 worktrees are deleted too: branch-1 merged branch-2 · helper “tests” branch-3 Show more · 2"
  );
  five.click("too-more");
  five.settle();
  assert!(says(&five, "all").ends_with("branch-5 Show less"));
}

/// How wide each letter is that one sees in the row, without its symbol.
fn letters(screen: &mut Screen, id: &str) -> Vec<f32> {
  let row = screen.bounds(id);
  let list = screen.drawn();
  let mut letters: Vec<_> = list
    .glyphs
    .iter()
    .map(|glyph| (glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0, glyph.width))
    .filter(|(x, y, _)| (row.x + 28.0..row.x + row.width).contains(x) && (row.y..row.y + row.height).contains(y))
    .collect();
  letters.sort_by(|one, other| one.0.total_cmp(&other.0));
  letters.into_iter().map(|(.., width)| width).collect()
}

#[test]
fn worktree_cuts_a_long_branch_before_the_name_of_a_file() {
  let long = "own-reader-of-the-timetables-of-both-harbours";
  for path in [
    "src/reader.rs",
    "tests/fixtures/timetables/two_harbours.rs",
    "冬季旅客船運航時刻表改訂版港別出発到着予定表.csv",
  ] {
    let file = |branch: Option<&str>| LostFile {
      branch: branch.map(Into::into),
      path: path.into(),
    };
    let lost = LostFiles {
      id: "lost".into(),
      why: Why::NotCommitted,
      files: Arc::new([file(None), file(Some(long)), file(Some("import-winter-timetables"))]),
      count: 3,
    };
    let mut screen = Screen::of((432, 700), move |_| Column::new().id("all").child(lost.clone()).into());
    screen.settle();
    screen.hold_still();
    let alone = letters(&mut screen, "lost-0");
    assert!(alone.len() > 10, "{path}: {alone:?}");
    for row in ["lost-1", "lost-2"] {
      let both = letters(&mut screen, row);
      let end = &both[both.len() - alone.len()..];
      let is_whole = end.iter().zip(&alone).all(|(one, other)| (one - other).abs() < 1.5);
      assert!(
        is_whole && both.len() > alone.len() + 3,
        "{path} in {row}: {both:?}, alone {alone:?}"
      );
    }
    assert_eq!(screen.sticks_out_of("all"), [""; 0]);
    assert_eq!(screen.label("lost-2"), format!("import-winter-timetables: {path}"));
    screen.wait(TO_SEE_IT);
    screen.hover("lost-1");
    screen.wait(REST);
    assert!(screen.shows(&format!("{long}: {path}")), "the tip has all of it");
  }
}

#[test]
fn worktree_in_the_list_shows_enough_of_a_long_branch_and_of_a_long_title() {
  const NOTE: &str = "12 commits, 148 files not committed";
  let row = |name: &'static str, whose: &'static str| {
    let kept: Mutex<Option<Handle>> = Mutex::default();
    let on_pick: Arc<dyn Fn(_) + Send + Sync> = Arc::new(|_| {});
    let mut screen = Screen::of((792, 100), move |ctx| {
      let menu = kept.lock().unwrap().get_or_insert_with(|| Handle::new(ctx)).clone();
      let listed = Listed {
        id: "listed".into(),
        name: name.into(),
        whose: whose.into(),
        stands: Stands::Commits(12),
        files_not_committed: 148,
        busy: None,
        is_running: false,
        is_restoring: false,
        refused: None,
        picks: ListedPicks::default(),
        menu,
        on_pick: on_pick.clone(),
      };
      Column::new().child(listed).into()
    });
    screen.settle();
    screen.hold_still();
    letters(&mut screen, "listed")
  };
  let branch = "skip-duplicate-imports-from-two-cameras-and-a-phone";
  let both = row(
    branch,
    "Skip duplicate imports from two harbours that send the same file",
  );
  let alone = row(branch, "x");
  let same = both
    .iter()
    .zip(&alone)
    .take_while(|(one, other)| (*one - *other).abs() < 0.5);
  let of_branch = same.count();
  let of_title = both.len() - of_branch - NOTE.replace(' ', "").len();
  assert!(of_branch > 18 && of_title > 18, "{of_branch} and {of_title}");
}

#[test]
fn worktree_names_what_one_cannot_see_in_the_name_of_a_file() {
  let files = ["notes.md", "\u{a0}notes.md", " notes.md", "notes.md ", "notes\n.md"];
  let lost = LostFiles {
    id: "lost".into(),
    why: Why::NotCommitted,
    files: files
      .map(|path| LostFile {
        branch: None,
        path: path.into(),
      })
      .into(),
    count: files.len(),
  };
  let mut screen = Screen::of((432, 700), move |_| Column::new().id("all").child(lost.clone()).into());
  screen.click("lost-more");
  screen.settle();
  let shown = [0, 1, 2, 3, 4].map(|at| says(&screen, &format!("lost-{at}")));
  let expected = [
    "notes.md",
    r"\u{A0}notes.md",
    r"\u{20}notes.md",
    r"notes.md\u{20}",
    r"notes\u{A}.md",
  ];
  assert_eq!(shown, expected);
}
