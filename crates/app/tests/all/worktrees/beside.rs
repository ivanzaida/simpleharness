use simpleharness_link::chat::Now;
use simpleharness_link::messages::{Ask, News};
use simpleharness_link::worktree::{Stage as At, Stand, WorktreeId};
use simpleharness_ui::presses::DOUBLE;

use super::{SECOND, opened, restored, says, shown};
use crate::support::helping::{ROUTES, WINTER, folder_of, in_a_worktree, side_by_side};
use crate::support::scene::{self, CSV};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::worktrees::contents;
use crate::support::world::World;

fn rows(screen: &Screen<'_>) -> Vec<String> {
  let ids = screen.ids("worktree-");
  ids
    .into_iter()
    .filter(|id| id["worktree-".len()..].parse::<WorktreeId>().is_ok())
    .collect()
}

fn made_two() -> World {
  let mut world = in_a_worktree();
  world.chat_mut(CSV).unwrap().tasks.clear();
  world.has_made(2, CSV, contents("csv-crate", 1, 0, &[]));
  world.has_made(3, CSV, contents("own-reader", 1, 1, &["src/reader.rs", "notes.md"]));
  world
}

fn tells_the_chat(stage: &Stage) {
  let shown = stage.world(|world| world.chat(CSV).unwrap().shown());
  stage.tells(&News::Chat(shown));
}

#[test]
fn beside_the_branch_of_the_chat_stand_those_that_its_agents_have_made() {
  let stage = Stage::with(made_two());
  let mut screen = opened(&stage);
  screen.until("somebody has looked", |screen| rows(screen).len() == 2);
  screen.awaits("2 files");
  assert_eq!(rows(&screen), ["worktree-3", "worktree-2"], "the newest first");
  screen.settle();
  let all = stage.asked(|ask| matches!(ask, Ask::WorktreesOfChat(_)).then_some(()));
  assert_eq!(all.len(), 1);
  let alone = stage.asked(|ask| match ask {
    Ask::LookAtWorktree(worktree) => Some(*worktree),
    _ => None,
  });
  assert!(!alone.contains(&2) && !alone.contains(&3), "looked at twice: {alone:?}");
  assert_eq!(says(&screen, "branch"), "last-csv-row 2 commits");
  assert_eq!(says(&screen, "worktree-2"), "csv-crate · worktree merged");
  assert_eq!(says(&screen, "worktree-3"), "own-reader · worktree 2 files");
  assert_eq!(
    screen.label("worktree-3"),
    "Branch own-reader, from main, 1 commit, 2 files not committed"
  );
  let (own, made) = (screen.bounds("branch"), screen.bounds("worktree-3"));
  assert!(own.y < made.y);
  assert!(!screen.is_there("more-worktrees"));
  screen.picture("environment-with-worktrees");
}

#[test]
fn beside_a_chat_in_the_folder_of_the_project_they_stand_as_well() {
  let mut world = Stage::drawn().world(Clone::clone);
  world.has_made(2, CSV, contents("csv-crate", 0, 0, &[]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits_id("worktree-2");
  assert_eq!(says(&screen, "worktree-2"), "csv-crate · worktree");
}

#[test]
fn beside_the_chat_one_comes_and_goes_without_opening_the_chat_anew() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.wait(SECOND);
  assert_eq!(rows(&screen), [""; 0]);
  stage.change(|world| world.has_made(2, CSV, contents("csv-crate", 0, 0, &[])));
  tells_the_chat(&stage);
  screen.awaits_id("worktree-2");
  stage.change(|world| world.tree(2).worktree.stage = At::Removed);
  tells_the_chat(&stage);
  screen.until("it is gone", |screen| rows(screen).is_empty());
}

#[test]
fn beside_the_chat_what_an_agent_does_there_is_seen_while_it_works() {
  let stage = Stage::with(made_two());
  let mut screen = opened(&stage);
  screen.awaits("2 files");
  stage.change(|world| world.holds(2, contents("csv-crate", 2, 2, &[])));
  let path = serde_json::json!({"path": "src/import/csv.rs"});
  stage.chat(CSV, |chat| chat.uses("one-more", "read_file", path, ""));
  screen.until("it is looked at again", |screen| {
    screen.wait(SECOND);
    says(screen, "worktree-2").ends_with("2 commits")
  });
}

#[test]
fn beside_the_chat_a_line_that_grows_is_no_reason_to_look_again() {
  let stage = Stage::with(made_two());
  let mut screen = opened(&stage);
  screen.awaits("2 files");
  let rests = |screen: &mut Screen<'_>| {
    for _ in 0..12 {
      screen.wait(SECOND);
      screen.settle();
    }
  };
  let lines = |screen: &Screen<'_>| shown(screen).lines.with_untracked(|lines| lines.len());
  stage.chat(CSV, |chat| chat.text("The last row"));
  screen.awaits("The last row");
  rests(&mut screen);
  let before = lines(&screen);
  stage.forget_asked();
  for word in [" is", " read", " now."] {
    stage.chat(CSV, |chat| chat.text(word));
    rests(&mut screen);
  }
  screen.awaits("The last row is read now.");
  assert_eq!(lines(&screen), before, "the text has to go on in the same line");
  let looks = stage.asked(|ask| matches!(ask, Ask::WorktreesOfChat(_) | Ask::LookAtWorktree(_)).then_some(()));
  assert_eq!(looks.len(), 0);
}

#[test]
fn beside_the_chat_one_whose_folder_is_gone_comes_first_and_is_restored() {
  let mut world = made_two();
  for (id, branch) in [(4, "tide-tables"), (5, "gtfs")] {
    world.has_made(id, CSV, contents(branch, 0, 0, &[]));
  }
  world.tree(2).stand = Stand::Gone;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  screen.awaits_id("restore-worktree-2");
  assert_eq!(rows(&screen), ["worktree-2", "worktree-5", "worktree-4"]);
  assert_eq!(says(&screen, "worktree-2"), "csv-crate · folder is gone Restore");
  assert_eq!(says(&screen, "more-worktrees"), "Show more · 1");
  screen.picture("environment-with-one-that-is-gone");
  screen.click("more-worktrees");
  screen.settle();
  assert_eq!(rows(&screen), ["worktree-2", "worktree-5", "worktree-4", "worktree-3"]);
  screen.wait(DOUBLE);
  screen.click("restore-worktree-2");
  screen.until("it is there again", |screen| !screen.is_there("restore-worktree-2"));
  assert_eq!(restored(&stage), 1);
  screen.until("it is no longer first", |screen| {
    rows(screen) == ["worktree-5", "worktree-4", "worktree-3", "worktree-2"]
  });
}

#[test]
fn beside_the_chat_each_has_the_menu_of_a_branch() {
  let stage = Stage::with(made_two());
  let mut screen = opened(&stage);
  screen.awaits("2 files");
  let opens = |screen: &mut Screen<'_>| {
    screen.wait(DOUBLE);
    screen.click("worktree-3");
    screen.awaits_id("worktree-3-remove");
    screen.settle();
  };
  opens(&mut screen);
  screen.click("worktree-3-copy");
  screen.settle();
  assert_eq!(screen.copied(), Some(folder_of("own-reader")));
  opens(&mut screen);
  screen.click("worktree-3-remove");
  screen.awaits_id("lost-file-0");
  let shown = says(&screen, "remove-worktree");
  assert!(
    shown.contains("own-reader") && shown.contains("src/reader.rs"),
    "{shown}"
  );
  screen.wait(SECOND);
  screen.click("remove");
  let removed = |stage: &Stage| {
    stage.asked(|ask| match ask {
      Ask::RemoveWorktree { worktree, .. } => Some(*worktree),
      _ => None,
    })
  };
  screen.until("it is removed", |screen| !screen.is_there("remove-worktree"));
  assert_eq!(removed(&stage), [3]);
}

#[test]
fn beside_the_chat_none_is_removed_while_an_agent_works() {
  let stage = Stage::with(made_two());
  stage.chat(CSV, |chat| {
    chat.said("Go on.");
    chat.begins(&scene::claude());
    chat.listed.now = Now::Working;
  });
  let mut screen = opened(&stage);
  screen.awaits_id("worktree-3");
  screen.click("worktree-3");
  screen.awaits_id("worktree-3-remove");
  assert!(screen.is_dimmed("worktree-3-remove"));
}

#[test]
fn beside_the_name_of_a_helper_stands_that_it_has_a_worktree() {
  let mut world = side_by_side();
  world.holds(13, contents("quoted-commas", 0, 0, &[]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  let row = |screen: &Screen<'_>, helper: u32| says(screen, &format!("helper-{helper}"));
  screen.until("somebody has looked", |screen| {
    row(screen, ROUTES).starts_with("routes · quoted-commas")
  });
  let winter = row(&screen, WINTER);
  assert!(winter.starts_with("winter · worktree +212 −40"), "{winter}");
  assert!(rows(&screen).is_empty(), "those of helpers stand with the helpers");
  screen.picture("helpers-in-worktrees");
}
