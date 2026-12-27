mod drawn;
mod helping;
mod lost;
mod planned;

use std::time::Duration;

use simpleharness::known::{Again, OpenChat};
use simpleharness::place::{Dialog, Pane, Place};
use simpleharness_link::chat::{ChatId, Now};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::settings::Change;
use simpleharness_link::worktree::{Obstacle, Stage as At, Stand, Worktrees};
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};

use crate::support::helping::{asks_to_run, folder_of, in_a_worktree};
use crate::support::scene::{CLAUDE, CODEX, CSV, FERRY_TIMES, NOTES_SITE, PHOTO_SORTER, ROUTES, attached};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::worktrees::contents;
use crate::support::world::{World, refusal};

const TEXT: &str = "The import loses the last row.";
const SECOND: Duration = Duration::from_secs(1);
const FULL: &str = "The disk is full.";
const TREE: u64 = 1;

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_dimmed(screen: &mut Screen<'_>, id: &str) -> bool {
  let own = screen.controls().into_iter().find(|control| control.id == id);
  let own = own.unwrap_or_else(|| panic!("nobody can press {id}"));
  own.is_unavailable || screen.points_at(&own).iter().all(|at| at.is_disabled)
}

#[track_caller]
fn goes_to(screen: &mut Screen<'_>, id: &str, key: &str) {
  for _ in 0..200 {
    if screen.focus().as_deref() == Some(id) {
      return;
    }
    screen.key(key);
  }
  panic!("{key} does not lead to {id}, only to {:?}", screen.focus());
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn begun(stage: &Stage) -> Vec<(&'static str, String)> {
  stage.asked(|ask| match ask {
    Ask::Begin { project, .. } => Some(("in the project", project.clone())),
    Ask::BeginInWorktree {
      project, from: None, ..
    } => Some(("in a worktree", project.clone())),
    _ => None,
  })
}

fn in_a_new_chat<'s>(stage: &'s Stage, project: &str) -> Screen<'s> {
  let mut screen = Screen::on(stage);
  goes_to_a_new_chat(&mut screen, project);
  screen
}

fn goes_to_a_new_chat(screen: &mut Screen<'_>, project: &str) {
  screen.desk.places.go(Place::NewChat {
    project: Some(project.to_owned()),
  });
  screen.settle();
}

fn chooses(screen: &mut Screen<'_>, line: &str) {
  screen.click("under-box-works");
  screen.awaits_id("places-menu");
  screen.click(line);
  screen.settle();
}

fn sends(screen: &mut Screen<'_>, text: &str) {
  screen.click("message-text");
  screen.write(text);
  screen.key("Enter");
  screen.settle();
}

#[track_caller]
fn number(screen: &mut Screen<'_>) -> ChatId {
  let mut number = None;
  screen.until("the chat has begun", |screen| {
    number = shown(screen).number.get_untracked();
    number.is_some()
  });
  number.unwrap()
}

#[track_caller]
fn is_being_made(screen: &mut Screen<'_>) -> ChatId {
  let chat = number(screen);
  screen.awaits_id("makes-worktree");
  chat
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen.wait(TO_SEE_IT);
  screen
}

fn looks(stage: &Stage) -> usize {
  let looks = stage.asked(|ask| matches!(ask, Ask::LookAtWorktree(_)).then_some(()));
  looks.len()
}

fn restored(stage: &Stage) -> usize {
  let restored = stage.asked(|ask| matches!(ask, Ask::RestoreWorktree(_)).then_some(()));
  restored.len()
}

fn loses_the_runner(screen: &mut Screen<'_>) {
  screen.stage.reach(Reach::Fails("The runner is not there.".to_owned()));
  screen.stage.cut();
  let known = screen.desk.known.clone();
  screen.until("the runner is away", |screen| {
    screen.wait(SECOND);
    known.is_away()
  });
}

fn finds_the_runner(screen: &mut Screen<'_>) {
  screen.stage.reach(Reach::Works);
  let known = screen.desk.known.clone();
  known.try_again();
  screen.until("the runner is there", |_| known.is_there());
  screen.settle();
}

fn uncommitted(files: u64) -> World {
  let mut world = Stage::drawn().world(Clone::clone);
  let mut possible = world_says(&world);
  if let Worktrees::Possible { uncommitted, .. } = &mut possible {
    *uncommitted = files;
  }
  world.can_have.insert(FERRY_TIMES.to_owned(), possible);
  world
}

fn world_says(world: &World) -> Worktrees {
  let around = world.surroundings[FERRY_TIMES].branch.clone();
  Worktrees::Possible {
    from: simpleharness_link::worktree::Beginning {
      branch: around,
      commit: crate::support::worktrees::COMMIT.to_owned(),
    },
    uncommitted: 0,
  }
}

#[test]
fn worktrees_a_new_chat_chooses_where_it_works() {
  let stage = Stage::with(uncommitted(3));
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  assert_eq!(says(&screen, "under-box-works"), "In the project");
  screen.click("under-box-works");
  screen.awaits_id("places-menu");
  assert_eq!(says(&screen, "in-project"), "In the project · main");
  assert_eq!(says(&screen, "in-worktree"), "In a new worktree · from main");
  let menu = says(&screen, "places-menu");
  let explained = "A copy with a branch of its own, so chats don’t write over each other. Your 3 uncommitted files and what \
                   git ignores, such as .env, are not in it.";
  assert!(menu.ends_with(explained), "{menu}");
  screen.click("in-worktree");
  screen.settle();
  assert_eq!(says(&screen, "under-box-works"), "New worktree");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.wait(SECOND);
  assert_eq!(begun(&stage), [], "the first message makes it");

  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  assert_eq!(begun(&stage), [("in a worktree", FERRY_TIMES.to_owned())]);
  assert!(says(&screen, "makes-worktree").starts_with("Making a worktree for this chat"));
  assert!(screen.shows("The worktree is being made"), "the box says it as well");
  assert!(screen.is_there("message-stop"));
  assert!(screen.shows(TEXT) && screen.shows("once its worktree is there"));
  stage.change(|world| world.makes_worktree(chat, "last-csv-row"));
  screen.until("it is made", |screen| !screen.is_there("makes-worktree"));
  screen.settle();
  assert_eq!(says(&screen, "under-box-works"), "last-csv-row");
  assert!(screen.shows(TEXT) && screen.shows("Claude Code"));
  let folder = folder_of("last-csv-row");
  let asks = stage.asked(|ask| match ask {
    Ask::Surroundings(folder) => Some(folder.clone()),
    _ => None,
  });
  assert_eq!(asks.last(), Some(&folder), "its instructions are those of the worktree");
}

#[test]
fn worktrees_a_place_is_chosen_with_the_keyboard() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  screen.click("message-text");
  goes_to(&mut screen, "under-box-works", "Tab");
  screen.key("Enter");
  screen.awaits_id("places-menu");
  screen.settle();
  goes_to(&mut screen, "in-worktree", "Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(says(&screen, "under-box-works"), "New worktree");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn worktrees_keep_the_first_recipient_while_the_folder_is_being_made() {
  let stage = Stage::drawn();
  let first = With {
    account: CLAUDE.into(),
    model: Some("claude-opus-5-6".into()),
    effort: Some("low".into()),
  };
  stage.change(|world| {
    world.settings.general.start_with_last = true;
    world.settings.general.last = Some(first.clone());
  });
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let id = is_being_made(&mut screen);
  screen.until("the first message waits", |screen| {
    shown(screen).waiting.get().len() == 1
  });
  assert!(shown(&screen).answers.get().is_none());
  let mut other = Screen::on(&stage);
  other.open(id);
  stage.change(|world| {
    world.settings.general.last = Some(With {
      account: CODEX.into(),
      model: Some("gpt-6.3-astra".into()),
      effort: Some("medium".into()),
    });
  });
  for window in [&mut screen, &mut other] {
    window.settle();
    assert_eq!(
      window
        .desk
        .known
        .settings()
        .get()
        .general
        .last
        .as_ref()
        .unwrap()
        .account,
      CODEX
    );
    assert_eq!(shown(window).goes_with().as_ref(), Some(&first));
  }
  sends(&mut screen, "And say why.");
  let sent = stage.asked(|ask| match ask {
    Ask::Say { chat, with, .. } if *chat == id => Some(with.clone()),
    _ => None,
  });
  assert_eq!(sent, [first.clone(), first]);
}

#[test]
fn worktrees_a_message_comes_back_if_none_can_be_made() {
  let stops = |stage: &Stage, screen: &mut Screen<'_>, _| {
    screen.click("message-stop");
    screen.until("it is asked", |_| {
      !stage.asked(|ask| matches!(ask, Ask::Stop(_)).then_some(())).is_empty()
    });
  };
  let fails = |stage: &Stage, _: &mut Screen<'_>, chat| {
    stage.change(|world| world.cannot_make_worktree(chat, Some(refusal(FULL))));
  };
  type Ends = fn(&Stage, &mut Screen<'_>, ChatId);
  for (ends, why) in [(fails as Ends, Some(FULL)), (stops as Ends, None)] {
    let stage = Stage::drawn();
    let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
    chooses(&mut screen, "in-worktree");
    shown(&screen).draft.pictures.set([attached()].into());
    sends(&mut screen, TEXT);
    let chat = is_being_made(&mut screen);
    sends(&mut screen, "And say why.");
    ends(&stage, &mut screen, chat);
    screen.until("the words are back", |screen| {
      screen.value("message-text").contains(TEXT) && shown(screen).number.get_untracked().is_none()
    });
    screen.settle();
    let words = screen.value("message-text");
    assert!(words.starts_with(TEXT) && words.ends_with("And say why."), "{words}");
    assert_eq!(shown(&screen).draft.pictures.get_untracked().len(), 1);
    assert_eq!(why.is_some_and(|why| screen.shows(why)), why.is_some());
    assert_eq!(
      says(&screen, "under-box-works"),
      "New worktree",
      "and not the project without a word"
    );
    let page = screen.desk.places.now().get_untracked();
    assert_eq!(
      page,
      Place::NewChat {
        project: Some(FERRY_TIMES.to_owned())
      }
    );
    screen.until("the chat is deleted", |_| {
      stage.world(|world| world.chat(chat).is_none())
    });
    assert_eq!(begun(&stage).len(), 1);
  }
}

#[test]
fn worktrees_a_message_that_waits_for_one_that_fails_elsewhere_is_not_lost() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  screen.open(CSV);
  goes_to_a_new_chat(&mut screen, FERRY_TIMES);
  screen.click("message-text");
  screen.write("Another one.");
  screen.settle();
  stage.change(|world| world.cannot_make_worktree(chat, Some(refusal(FULL))));
  screen.settle();
  assert_eq!(screen.value("message-text"), "Another one.");
  screen.desk.places.go(Place::Chat(chat));
  screen.awaits(FULL);
  screen.until("the words are in its box", |screen| {
    screen.value("message-text") == TEXT
  });
  assert_eq!(
    shown(&screen).number.get_untracked(),
    Some(chat),
    "there is another new one"
  );
  screen.key("Enter");
  is_being_made(&mut screen);
  stage.change(|world| world.makes_worktree(chat, "last-csv-row"));
  screen.until("it is made", |screen| says(screen, "under-box-works") == "last-csv-row");
}

#[test]
fn worktrees_the_time_that_one_takes_is_not_begun_anew() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  screen.wait(Duration::from_secs(90));
  assert_eq!(
    says(&screen, "makes-worktree"),
    "Making a worktree for this chat 1 min 30 s"
  );
  screen.open(CSV);
  screen.wait(Duration::from_secs(60));
  screen.open(chat);
  screen.awaits_id("makes-worktree");
  assert_eq!(
    says(&screen, "makes-worktree"),
    "Making a worktree for this chat 2 min 30 s"
  );

  let mut another = Screen::on(&stage);
  another.open(chat);
  another.awaits_id("makes-worktree");
  another.wait(SECOND);
  assert_eq!(
    says(&another, "makes-worktree"),
    "Making a worktree for this chat",
    "this window does not know since when"
  );
  another.picture("worktree-made-since-nobody-knows-when");
}

#[test]
fn worktrees_the_place_is_remembered_by_project() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  stage.change(|world| world.makes_worktree(chat, "last-csv-row"));
  screen.settle();
  goes_to_a_new_chat(&mut screen, FERRY_TIMES);
  assert_eq!(says(&screen, "under-box-works"), "New worktree");
  goes_to_a_new_chat(&mut screen, PHOTO_SORTER);
  assert_eq!(says(&screen, "under-box-works"), "In the project");

  stage.change(|world| {
    world.surroundings.get_mut(FERRY_TIMES).unwrap().branch = None;
    let none = Worktrees::Impossible(Obstacle::NoRepository);
    world.can_have.insert(FERRY_TIMES.to_owned(), none);
  });
  goes_to_a_new_chat(&mut screen, FERRY_TIMES);
  screen.until("it has lost its git", |screen| {
    says(screen, "under-box-works") == "In the project"
  });
  screen.click("under-box-works");
  screen.awaits("A worktree needs git, and this project has no repository.");
  assert!(is_dimmed(&mut screen, "in-worktree"));
  screen.click("in-worktree");
  screen.key("Esc");
  screen.settle();
  assert_eq!(says(&screen, "under-box-works"), "In the project");
  sends(&mut screen, "And now?");
  number(&mut screen);
  assert_eq!(
    begun(&stage),
    [
      ("in a worktree", FERRY_TIMES.to_owned()),
      ("in the project", FERRY_TIMES.to_owned())
    ]
  );
}

#[test]
fn worktrees_the_menu_says_why_there_can_be_none() {
  let stage = Stage::drawn();
  let no_commit = Obstacle::NoCommit {
    branch: Some("main".to_owned()),
  };
  stage.change(|world| {
    world
      .can_have
      .insert(PHOTO_SORTER.to_owned(), Worktrees::Impossible(no_commit));
  });
  let mut screen = in_a_new_chat(&stage, PHOTO_SORTER);
  screen.click("under-box-works");
  screen.awaits("A worktree needs a first commit.");
  assert!(is_dimmed(&mut screen, "in-worktree"));
  screen.picture("worktree-without-commit");
  screen.key("Esc");
  goes_to_a_new_chat(&mut screen, NOTES_SITE);
  assert!(
    !screen.is_there("under-box-works"),
    "it has no git, so there is nothing to choose"
  );
}

#[test]
fn worktrees_a_choice_stays_when_the_runner_says_that_it_cannot_be() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  let bare = Worktrees::Impossible(Obstacle::Bare);
  stage.change(|world| world.can_have.insert(FERRY_TIMES.to_owned(), bare));
  sends(&mut screen, TEXT);
  screen.awaits("No worktree can be made of this project.");
  assert_eq!(screen.value("message-text"), TEXT);
  assert_eq!(says(&screen, "under-box-works"), "New worktree");
  assert_eq!(begun(&stage).len(), 1);
}

#[test]
fn worktrees_an_old_chat_looks_as_it_did() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  assert!(!screen.is_there("under-box-works"));
  assert_eq!(says(&screen, "branch"), "main");
  screen.click("branch");
  screen.settle();
  assert!(!screen.is_there("branch-menu"));
  assert_eq!(looks(&stage), 0);
  assert!(says(&screen, "project-folder").starts_with(r"ferry-times · E:\code"));
}

#[test]
fn worktrees_the_card_says_what_is_on_the_branch() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.until("somebody has looked", |screen| {
    says(screen, "branch").ends_with("2 commits")
  });
  assert_eq!(says(&screen, "branch"), "last-csv-row 2 commits");
  assert_eq!(says(&screen, "project-folder"), "ferry-times · worktree");
  assert_eq!(says(&screen, "under-box-works"), "last-csv-row");
  screen.hover("branch");
  screen.wait(SECOND);
  screen.awaits("from main at 326f4f7");
  screen.leave();
  for (now, expected) in [
    (contents("last-csv-row", 2, 0, &[]), "last-csv-row merged"),
    (
      contents("last-csv-row", 0, 0, &["a.rs", "b.rs"]),
      "last-csv-row 2 files not committed",
    ),
    (contents("another", 1, 1, &[]), "another 1 commit"),
    (contents("last-csv-row", 0, 0, &[]), "last-csv-row"),
  ] {
    stage.change(|world| world.holds(TREE, now));
    screen.desk.known.looks_at_worktree(TREE, Again::AtOnce);
    screen.until(expected, |screen| says(screen, "branch") == expected);
    assert_eq!(says(&screen, "under-box-works"), expected.split(' ').next().unwrap());
  }
}

#[test]
fn worktrees_the_menu_of_the_branch_opens_copies_and_removes() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  let folder = folder_of("last-csv-row");
  let picks = |screen: &mut Screen<'_>, line: &str| {
    screen.wait(DOUBLE);
    screen.click("branch");
    screen.awaits_id(line);
    screen.settle();
    screen.click(line);
    screen.settle();
  };
  picks(&mut screen, "branch-open");
  assert_eq!(stage.opened_folders().last(), Some(&folder));
  picks(&mut screen, "branch-copy");
  assert_eq!(screen.copied(), Some(folder));
  goes_to(&mut screen, "branch", "Tab");
  screen.key("Enter");
  screen.awaits_id("branch-menu");
  assert!(!screen.is_there("branch-changes"), "those have a card of their own");
  screen.settle();
  goes_to(&mut screen, "branch-remove", "Down");
  assert!(
    !is_dimmed(&mut screen, "branch-remove"),
    "{}",
    says(&screen, "branch-menu")
  );
  screen.key("Enter");
  screen.awaits_id("remove-worktree");
}

#[test]
fn worktrees_nothing_is_removed_while_somebody_works_in_it() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| {
    chat.tasks.clear();
    chat.said("Go on.");
    chat.begins(&crate::support::scene::claude());
  });
  let mut screen = opened(&stage);
  screen.click("branch");
  screen.awaits_id("branch-remove");
  assert!(says(&screen, "branch-remove").ends_with("still working"));
  screen.picture("worktree-menu");
  stage.chat(CSV, |chat| {
    asks_to_run(chat, 0, "DeepSeek", FERRY_TIMES, "cargo bench");
    chat.listed.now = Now::Waiting;
  });
  screen.until("it waits", |screen| {
    says(screen, "branch-remove").ends_with("waits for you")
  });
  assert!(is_dimmed(&mut screen, "branch-remove"));
  screen.click("branch-remove");
  screen.settle();
  assert!(!screen.is_there("remove-worktree"));
}

#[test]
fn worktrees_the_card_names_what_is_not_committed_beside_commits() {
  let mut world = in_a_worktree();
  let files = ["1.rs", "2.rs", "3.rs", "4.rs", "5.rs", "6.rs", "7.rs"];
  world.holds(TREE, contents("last-csv-row", 2, 2, &files));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits("7 files not committed");
  assert_eq!(says(&screen, "branch"), "last-csv-row 7 files not committed");
  assert_eq!(
    screen.label("branch"),
    "Branch last-csv-row, from main, 2 commits, 7 files not committed"
  );
  screen.hover("branch");
  screen.wait(Duration::from_millis(600));
  screen.awaits("2 commits, 7 files not committed");
  screen.picture("worktree-commits-and-files");
}

#[test]
fn worktrees_one_that_the_person_has_removed_is_nothing_wrong() {
  let mut world = in_a_worktree();
  world.tree(TREE).worktree.stage = At::Removed;
  world.tree(TREE).stand = Stand::Gone;
  let own = world.chat_mut(CSV).unwrap();
  own.listed.worktree.as_mut().unwrap().stage = At::Removed;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  assert_eq!(says(&screen, "branch"), "last-csv-row removed");
  assert!(!screen.is_there("restore-branch"));
  screen.picture("worktree-removed");
  screen.click("branch");
  screen.awaits_id("branch-menu");
  assert_eq!(says(&screen, "branch-menu"), "Restore");
  screen.click("branch-restore");
  screen.until("it is there again", |screen| says(screen, "branch") == "last-csv-row");
  assert_eq!(restored(&stage), 1);
}

#[test]
fn worktrees_a_folder_that_is_gone_can_be_restored() {
  let mut world = in_a_worktree();
  world.tree(TREE).stand = Stand::Gone;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits_id("restore-branch");
  assert_eq!(says(&screen, "branch"), "last-csv-row · folder is gone Restore");
  screen.picture("worktree-gone");
  let restores = stage.holds(|ask| matches!(ask, Ask::RestoreWorktree(_)));
  screen.double_click("restore-branch");
  screen.until("it is asked", |_| restored(&stage) > 0);
  screen.wait(DOUBLE);
  screen.click("restore-branch");
  screen.settle();
  assert_eq!(restored(&stage), 1, "it is pressed three times");
  restores.go();
  screen.until("it is there again", |screen| !screen.is_there("restore-branch"));
  assert_eq!(says(&screen, "branch"), "last-csv-row");
  assert_eq!(restored(&stage), 1);
}

#[test]
fn worktrees_the_chat_says_why_a_folder_was_not_restored() {
  let mut world = in_a_worktree();
  world.tree(TREE).stand = Stand::Replaced;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits_id("restore-branch");
  assert_eq!(
    says(&screen, "branch"),
    "last-csv-row · something else is in its folder Restore"
  );
  let why = "The branch last-csv-row is gone.";
  stage.refuses(|ask| matches!(ask, Ask::RestoreWorktree(_)), why);
  goes_to(&mut screen, "restore-branch", "Tab");
  screen.key("Enter");
  screen.awaits(why);
  assert!(screen.is_there("restore-branch"));
}

#[test]
fn worktrees_what_nobody_can_look_into_is_not_restored() {
  let mut world = in_a_worktree();
  world.tree(TREE).stand = Stand::Unseen {
    why: Obstacle::ImpossibleName {
      name: "aux.c".to_owned(),
    },
    unseen: "nobody".to_owned(),
  };
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits("can’t be looked into");
  assert!(!screen.is_there("restore-branch"));
  screen.click("branch");
  screen.awaits("Git knows a file “aux.c” in this repository, and no file on Windows can be called so.");
}

#[test]
fn worktrees_an_agent_at_work_does_not_make_git_look_all_the_time() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.until("somebody has looked", |_| looks(&stage) > 0);
  screen.settle();
  stage.chat(CSV, |chat| {
    chat.said("Go on.");
    chat.begins(&crate::support::scene::claude());
  });
  screen.settle();
  stage.forget_asked();
  for number in 0..50 {
    let call = format!("many-{number}");
    let path = serde_json::json!({"path": "src/import/csv.rs"});
    stage.chat(CSV, |chat| chat.uses(&call, "read_file", path, ""));
    screen.wait(Duration::from_millis(100));
  }
  let while_it_works = looks(&stage);
  assert!(
    (1..=2).contains(&while_it_works),
    "{while_it_works} looks in five seconds"
  );
  screen.wait(Duration::from_secs(6));
  let call = serde_json::json!({"path": "src/import/csv.rs"});
  stage.chat(CSV, |chat| chat.uses("one-more", "read_file", call.clone(), ""));
  screen.settle();
  stage.chat(CSV, |chat| chat.uses("and-another", "read_file", call, ""));
  screen.settle();
  let before = looks(&stage);
  screen.desk.known.looks_at_worktree(TREE, Again::AtOnce);
  screen.settle();
  assert_eq!(looks(&stage), before + 1, "somebody waits for it");
}

#[test]
fn worktrees_a_window_that_is_back_looks_again() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.until("somebody has looked", |screen| {
    says(screen, "branch").ends_with("2 commits")
  });
  loses_the_runner(&mut screen);
  assert_eq!(says(&screen, "branch"), "last-csv-row 2 commits");
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 3, 3, &[])));
  finds_the_runner(&mut screen);
  screen.until("it is looked at again", |screen| {
    says(screen, "branch").ends_with("3 commits")
  });

  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  screen.settle();
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 4, 4, &[])));
  in_front.set(true);
  screen.until("the window is in front again", |screen| {
    screen.wait(SECOND);
    says(screen, "branch").ends_with("4 commits")
  });
}

#[test]
fn worktrees_the_window_tells_where_the_files_of_a_chat_are() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.desk.side.open(Pane::File {
    path: "src/import/csv.rs".to_owned(),
  });
  screen.settle();
  let project = stage.asked(|ask| match ask {
    Ask::File { project, .. } => Some(project.clone()),
    _ => None,
  });
  assert_eq!(project, [folder_of("last-csv-row")]);
  screen.click("message-text");
  screen.write("@cs");
  screen.settle();
  let found = stage.asked(|ask| match ask {
    Ask::Find { project, .. } => Some(project.clone()),
    _ => None,
  });
  assert!(found.iter().all(|project| *project == folder_of("last-csv-row")) && !found.is_empty());
}

#[test]
fn worktrees_two_chats_of_one_project_have_their_own() {
  let mut world = in_a_worktree();
  world.has_worktree(2, ROUTES, None, contents("faster-routes", 1, 0, &[]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.until("it is looked at", |screen| {
    says(screen, "branch") == "last-csv-row 2 commits"
  });
  screen.open(ROUTES);
  screen.until("and the other one", |screen| {
    says(screen, "branch") == "faster-routes merged"
  });
  screen.open(CSV);
  screen.settle();
  assert_eq!(says(&screen, "branch"), "last-csv-row 2 commits");
}

#[test]
fn worktrees_a_place_is_told_by_the_settings_too() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  stage.change(|world| {
    world
      .set(Change::ProjectInWorktree {
        project: FERRY_TIMES.to_owned(),
        on: true,
      })
      .unwrap();
  });
  screen.until("another window has chosen", |screen| {
    says(screen, "under-box-works") == "New worktree"
  });
}

#[test]
fn worktrees_a_chat_that_another_window_deletes_takes_its_question_along() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.desk.dialogs.open(Dialog::RemoveWorktree {
    worktree: TREE,
    chat: CSV,
  });
  screen.awaits_id("remove-worktree");
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  screen.until("the question is gone", |screen| !screen.is_there("remove-worktree"));
}
