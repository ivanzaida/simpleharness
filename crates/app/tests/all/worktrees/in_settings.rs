use simpleharness::place::{Page, Place};
use simpleharness_link::chat::Now;
use simpleharness_link::messages::Ask;
use simpleharness_link::told;
use simpleharness_link::turn::{Ended, FailureKind};
use simpleharness_link::worktree::{Obstacle, Stage as At, Stand, WorktreeId};
use simpleharness_ui::presses::DOUBLE;

use super::{SECOND, restored, says};
use crate::support::helping::{Order, delegates, ended, folder_of};
use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, NOTES_SITE, PARSER, PHOTO_SORTER, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::worktrees::contents;
use crate::support::world::World;

const ROUTE_CACHE: WorktreeId = 1;
const QUOTED_COMMAS: WorktreeId = 2;
const OWN_READER: WorktreeId = 3;
const CSV_CRATE: WorktreeId = 4;
const WINTER: WorktreeId = 5;
const HEIC_DATES: WorktreeId = 6;
const TESTS: u32 = 9;
const LIBHEIF: &str = r"made-with-git-D:\beside\try-libheif";

fn drawn() -> World {
  let mut world = Stage::drawn().world(Clone::clone);
  world.has_worktree(ROUTE_CACHE, ROUTES, None, contents("route-cache", 1, 1, &[]));
  world.tree(ROUTE_CACHE).stand = Stand::Gone;
  world.has_worktree(
    QUOTED_COMMAS,
    CSV,
    Some(TESTS),
    contents("quoted-commas", 2, 2, &["src/csv.rs"]),
  );
  let chat = world.chat_mut(CSV).unwrap();
  let order = Order::of("tests", scene::claude()).in_worktree(QUOTED_COMMAS);
  delegates(chat, TESTS, &order);
  ended(chat, TESTS, Ended::Done, None);
  let files = ["src/reader.rs", "tests/quotes.rs"];
  world.has_made(OWN_READER, CSV, contents("own-reader", 1, 1, &files));
  world.has_made(CSV_CRATE, CSV, contents("csv-crate", 1, 0, &[]));
  world.has_worktree(WINTER, PARSER, None, contents("winter-timetable", 2, 2, &[]));
  world.chat_mut(PARSER).unwrap().listed.now = Now::Working;
  world.has_worktree(
    HEIC_DATES,
    HEIC,
    None,
    contents("heic-dates", 0, 0, &["a.rs", "b.rs", "c.rs"]),
  );
  world.has_made_with_git(PHOTO_SORTER, "try-libheif", 5);
  world
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Worktrees));
  screen.awaits_id("settings-page");
  screen.settle();
  screen.wait(SECOND);
  screen.settle();
  screen
}

fn line(id: WorktreeId) -> String {
  format!("worktree-{id}")
}

fn lines(screen: &Screen<'_>) -> Vec<WorktreeId> {
  let ids = screen.ids("worktree-").into_iter();
  ids.filter_map(|id| id["worktree-".len()..].parse().ok()).collect()
}

fn opens_menu(screen: &mut Screen<'_>, line: &str) -> String {
  screen.wait(DOUBLE);
  screen.click(&format!("options-{line}"));
  let menu = format!("{line}-menu");
  screen.awaits_id(&menu);
  screen.settle();
  says(screen, &menu)
}

fn removed(stage: &Stage) -> Vec<(WorktreeId, String)> {
  stage.asked(|ask| match ask {
    Ask::RemoveWorktree { worktree, seen } => Some((*worktree, seen.clone())),
    _ => None,
  })
}

#[test]
fn worktrees_in_the_settings_are_those_of_all_projects() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("5 commits");
  let order = [ROUTE_CACHE, WINTER, CSV_CRATE, OWN_READER, QUOTED_COMMAS, HEIC_DATES];
  assert_eq!(lines(&screen), order, "those that are gone, and then the newest first");
  for (id, expected) in [
    (
      ROUTE_CACHE,
      "route-cache · Speed up route search folder is gone Restore",
    ),
    (WINTER, "winter-timetable · Winter timetable parser still working"),
    (CSV_CRATE, "csv-crate · Last CSV row missing merged"),
    (
      OWN_READER,
      "own-reader · Last CSV row missing 1 commit, 2 files not committed",
    ),
    (
      QUOTED_COMMAS,
      "quoted-commas · helper “tests” in Last CSV row missing 2 commits, 1 file not committed",
    ),
    (HEIC_DATES, "heic-dates · Read HEIC photo dates 3 files not committed"),
  ] {
    assert_eq!(says(&screen, &line(id)), expected);
  }
  assert_eq!(
    says(&screen, LIBHEIF),
    "try-libheif · made with git, no chat works in it 5 commits"
  );
  let sections = screen.ids("worktrees-in-");
  assert_eq!(
    sections,
    [FERRY_TIMES, PHOTO_SORTER].map(|project| format!("worktrees-in-{project}"))
  );
  assert!(!screen.is_there("no-worktrees"));
  screen.picture("settings-worktrees");
}

#[test]
fn worktrees_in_the_settings_are_six_of_each_project_until_more_are_wanted() {
  let mut world = drawn();
  for id in 10..19 {
    world.has_made(id, CSV, contents(&format!("more-{id}"), 1, 1, &[]));
  }
  let long = "skip-duplicate-imports-from-two-cameras-and-one-phone-that-has-both-of-them";
  world.holds(18, contents(long, 12, 12, &["a.rs"]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  let more = format!("more-in-{FERRY_TIMES}");
  assert_eq!(says(&screen, &more), "Show more · 8");
  assert_eq!(lines(&screen), [ROUTE_CACHE, 18, 17, 16, 15, 14, HEIC_DATES]);
  let looked = stage.asked(|ask| match ask {
    Ask::LookAtWorktree(id) => Some(*id),
    _ => None,
  });
  assert!(!looked.contains(&13), "nobody sees it: {looked:?}");
  screen.picture("settings-worktrees-many");
  screen.click(&more);
  screen.settle();
  assert_eq!(lines(&screen).len(), 15);
  assert_eq!(says(&screen, &more), "Show less");
}

#[test]
fn worktrees_in_the_settings_show_what_nobody_tells_of_while_one_looks() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("3 files not committed");
  let does = |world: &mut World, commits| {
    world.has_made_with_git(PHOTO_SORTER, &format!("by-hand-{commits}"), 0);
    world.holds(HEIC_DATES, contents("heic-dates", commits, commits, &[]));
  };
  stage.change(|world| does(world, 7));
  screen.settle();
  assert!(!screen.shows("7 commits"), "nobody has told of it");
  screen.wait(SECOND * 11);
  screen.awaits("7 commits");
  screen.awaits("by-hand-7");

  screen.desk.places.in_front().set(false);
  screen.settle();
  stage.change(|world| does(world, 8));
  screen.wait(SECOND * 11);
  screen.settle();
  assert!(!screen.shows("8 commits"), "less often behind another window");
  screen.until("it has looked once more", |screen| {
    screen.wait(SECOND * 11);
    screen.shows("8 commits")
  });
  screen.awaits("by-hand-8");
}

#[test]
fn worktrees_in_the_settings_lead_to_the_copy_once_the_chat_that_made_them_is_deleted() {
  let mut world = drawn();
  let copy = world.chat(ROUTES).unwrap().listed.title.clone();
  world.trees.retain(|tree| tree.worktree.id == OWN_READER);
  world.chat_mut(ROUTES).unwrap().listed.worktree = None;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  let own = line(OWN_READER);
  screen.until("it is of the first chat", |screen| {
    says(screen, &own).contains("Last CSV row missing")
  });
  stage.change(|world| {
    world.tree(OWN_READER).made_by = Some(ROUTES);
    world.chats.retain(|chat| chat.listed.id != CSV);
  });
  screen.until("it is of the copy", |screen| says(screen, &own).contains(&copy));
  opens_menu(&mut screen, &own);
  screen.click(&format!("{own}-chat"));
  screen.settle();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(ROUTES));
}

#[test]
fn worktrees_in_the_settings_say_so_if_there_is_none() {
  let stage = Stage::drawn();
  let held = stage.holds_replies(|ask| matches!(ask, Ask::WorktreesInProject(project) if project == NOTES_SITE));
  let mut screen = opened(&stage);
  assert!(!screen.is_there("no-worktrees"), "one project has not answered yet");
  assert!(screen.shows("Looking for worktrees"));
  held.go();
  screen.awaits_id("no-worktrees");
  screen.settle();
  assert_eq!(
    says(&screen, "no-worktrees"),
    "No worktrees. Choose “New worktree” under the message box of a new chat, and it works in a folder of its own. \
     Agents can make some as well."
  );
  screen.picture("settings-worktrees-none");
}

#[test]
fn worktrees_in_the_settings_are_there_before_git_has_answered_and_say_why_it_does_not() {
  let mut world = drawn();
  let own = world.beside_git.entry(FERRY_TIMES.to_owned()).or_default();
  own.why_not = Some(Obstacle::DoesNotAnswer);
  let none = world.beside_git.entry(NOTES_SITE.to_owned()).or_default();
  none.why_not = Some(Obstacle::NoRepository);
  world.tree(CSV_CRATE).stand = Stand::Unknown(Obstacle::DoesNotAnswer);
  let stage = Stage::with(world);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::WorktreesInProject(project) if project == FERRY_TIMES));
  let mut screen = opened(&stage);
  screen.awaits("3 files not committed");
  assert!(screen.shows("5 commits"), "the other project has answered");
  assert_eq!(
    says(&screen, &line(OWN_READER)),
    "own-reader · Last CSV row missing",
    "only what is known without git"
  );
  held.go();
  screen.awaits("Git does not answer.");
  screen.awaits("1 commit, 2 files not committed");
  let menu = opens_menu(&mut screen, &line(CSV_CRATE));
  assert!(menu.starts_with("Git does not answer."), "{menu}");
  assert!(says(&screen, &line(CSV_CRATE)).ends_with("can’t be looked into"));
  assert!(
    !screen.is_there(&format!("worktrees-in-{NOTES_SITE}")),
    "it can have none"
  );
}

#[test]
fn worktrees_in_the_settings_of_a_project_without_its_folder_cannot_be_restored() {
  let stage = Stage::with(drawn());
  stage.answers(|ask| match ask {
    Ask::WorktreesInProject(project) if project == FERRY_TIMES => Some(Err(simpleharness_link::messages::Refusal {
      kind: FailureKind::Other,
      told: told!("project.folder_gone", folder = FERRY_TIMES).whole(),
    })),
    _ => None,
  });
  let mut screen = opened(&stage);
  screen.awaits(FERRY_TIMES);
  assert!(!screen.is_there("restore-worktree-1"));
  let menu = opens_menu(&mut screen, &line(ROUTE_CACHE));
  assert_eq!(menu, "Open chat Copy path Remove worktree can’t be looked into");
}

#[test]
fn worktrees_in_the_settings_have_the_menu_that_fits_them() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("5 commits");
  let all = "Open chat Open folder Copy path Remove worktree";
  assert_eq!(opens_menu(&mut screen, &line(OWN_READER)), all);
  screen.click("worktree-3-open");
  screen.settle();
  assert_eq!(stage.opened_folders(), [folder_of("own-reader")]);

  assert_eq!(opens_menu(&mut screen, &line(WINTER)), format!("{all} still working"));
  assert!(screen.is_dimmed("worktree-5-remove"));
  screen.picture("settings-worktrees-menu");
  screen.click("worktree-5-copy");
  screen.settle();
  assert_eq!(screen.copied(), Some(folder_of("winter-timetable")));

  assert_eq!(opens_menu(&mut screen, LIBHEIF), "Open folder Copy path");
  screen.click(&format!("{LIBHEIF}-copy"));
  screen.settle();
  assert_eq!(screen.copied().as_deref(), Some(r"D:\beside\try-libheif"));

  let gone = opens_menu(&mut screen, &line(ROUTE_CACHE));
  assert_eq!(gone, "Open chat Restore Remove worktree");
  screen.click("worktree-1-chat");
  screen.settle();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(ROUTES));
}

#[test]
fn worktrees_in_the_settings_on_another_computer_open_no_folder_here() {
  let stage = Stage::with(drawn());
  stage.is_on("the mini");
  let mut screen = opened(&stage);
  screen.awaits("5 commits");
  let menu = opens_menu(&mut screen, &line(OWN_READER));
  assert_eq!(menu, "Open chat Copy path Remove worktree");
}

#[test]
fn worktrees_in_the_settings_are_removed_after_a_question() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("1 commit, 2 files not committed");
  opens_menu(&mut screen, &line(OWN_READER));
  screen.click("worktree-3-remove");
  screen.awaits("2 files are not committed and will be lost");
  screen.settle();
  assert_eq!(
    says(&screen, "remove-worktree"),
    "Remove this worktree? own-reader · ferry-times 1 commit Its folder is deleted, also what git ignores there, such as \
     .env. The chat “Last CSV row missing” stays, and the commit stays on the branch own-reader. 2 files are not committed \
     and will be lost: src/reader.rs tests/quotes.rs Remove Cancel"
  );
  screen.picture("settings-worktrees-remove");
  screen.wait(DOUBLE);
  screen.click("remove");
  screen.until("its line is gone", |screen| {
    !screen.is_there("remove-worktree") && !lines(screen).contains(&OWN_READER)
  });
  assert_eq!(removed(&stage).len(), 1);
  screen.settle();
  assert_eq!(
    screen.focus(),
    Some(format!("options-{}", line(QUOTED_COMMAS))),
    "the next one"
  );
}

#[test]
fn worktrees_in_the_settings_whose_folder_is_gone_are_restored_or_only_leave_the_list() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits_id("restore-worktree-1");
  stage.refuses(|ask| matches!(ask, Ask::RestoreWorktree(_)), "The disk is full.");
  screen.click("restore-worktree-1");
  screen.awaits("The disk is full.");
  stage.obeys();
  screen.wait(DOUBLE);
  screen.click("restore-worktree-1");
  screen.until("it is there again, where its age puts it", |screen| {
    !screen.is_there("restore-worktree-1") && lines(screen)[4] == ROUTE_CACHE
  });
  assert_eq!(restored(&stage), 2);
  assert!(!screen.shows("The disk is full."));

  stage.change(|world| world.tree(CSV_CRATE).stand = Stand::Gone);
  for is_in_front in [false, true] {
    screen.desk.places.in_front().set(is_in_front);
    screen.settle();
  }
  screen.awaits_id("restore-worktree-4");
  opens_menu(&mut screen, &line(CSV_CRATE));
  screen.click("worktree-4-remove");
  screen.until("its line is gone", |screen| !lines(screen).contains(&CSV_CRATE));
  assert!(!screen.is_there("remove-worktree"), "nothing is lost with it");
  assert_eq!(removed(&stage), [], "that could take its branch as well");
  let forgotten = stage.asked(|ask| matches!(ask, Ask::ForgetWorktree(CSV_CRATE)).then_some(()));
  assert_eq!(forgotten.len(), 1);
}

#[test]
fn worktrees_in_the_settings_follow_what_changes_meanwhile() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("still working");
  stage.change(|world| world.has_made(7, CSV, contents("tide-tables", 0, 0, &[])));
  screen.until("the new one is there", |screen| lines(screen).contains(&7));
  stage.change(|world| {
    world.holds(WINTER, contents("winter-timetable", 3, 3, &[]));
    world.chat_mut(PARSER).unwrap().listed.now = Now::Idle;
  });
  screen.until("its agent is done", |screen| {
    screen.wait(SECOND);
    says(screen, &line(WINTER)).ends_with("3 commits")
  });
  stage.change(|world| world.chat_mut(CSV).unwrap().listed.title = "The last row".to_owned());
  screen.until("the chat has another name", |screen| {
    says(screen, &line(CSV_CRATE)).contains("The last row")
  });
  stage.change(|world| world.tree(7).worktree.stage = At::Removed);
  screen.until("it is gone", |screen| !lines(screen).contains(&7));
}

#[test]
fn worktrees_in_the_settings_render_only_with_what_a_new_look_has_found() {
  let stage = Stage::with(drawn());
  let mut screen = opened(&stage);
  screen.awaits("5 commits");
  let looks_again = |screen: &mut Screen<'_>| {
    stage.forget_asked();
    let renders = screen.renders(|screen| screen.wait(SECOND * 11));
    let looked = stage.asked(|ask| matches!(ask, Ask::WorktreesInProject(_)).then_some(()));
    assert!(!looked.is_empty(), "it has looked again");
    renders.get("WorktreesPage").copied().unwrap_or_default()
  };
  let with_nothing_new = looks_again(&mut screen);
  stage.change(|world| world.has_made_with_git(PHOTO_SORTER, "try-avif", 1));
  let with_another = looks_again(&mut screen);
  assert!(screen.shows("try-avif"));
  assert_eq!(with_nothing_new, 0);
  assert!(with_another > with_nothing_new);
}
