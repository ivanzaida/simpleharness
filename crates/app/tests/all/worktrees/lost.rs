use std::collections::BTreeMap;

use simpleharness::place::Dialog;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::told;
use simpleharness_link::turn::Ended;
use simpleharness_link::worktree::{Obstacle, Stand, WorktreeId};
use simpleharness_ui::presses::DOUBLE;

use super::{SECOND, TREE, finds_the_runner, is_dimmed, loses_the_runner, opened, says};
use crate::support::helping::{Order, REVIEW, ROUTES, WINTER, delegates, ended, in_a_worktree, side_by_side};
use crate::support::scene::{self, CSV, codex};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::worktrees::contents;
use crate::support::world::{World, refusal};

type Seen = BTreeMap<WorktreeId, String>;

fn removed(stage: &Stage) -> Vec<(WorktreeId, String)> {
  stage.asked(|ask| match ask {
    Ask::RemoveWorktree { worktree, seen } => Some((*worktree, seen.clone())),
    _ => None,
  })
}

fn deleted(stage: &Stage) -> Vec<(ChatId, Seen)> {
  stage.asked(|ask| match ask {
    Ask::Delete(chat) => Some((*chat, Seen::new())),
    Ask::DeleteWithWorktrees { chat, seen } => Some((*chat, seen.clone())),
    _ => None,
  })
}

fn asks_to_remove(screen: &mut Screen<'_>) {
  screen.click("branch");
  screen.awaits_id("branch-remove");
  screen.settle();
  screen.click("branch-remove");
  screen.awaits_id("remove-worktree");
}

fn asks_to_delete(screen: &mut Screen<'_>) {
  screen.desk.dialogs.open(Dialog::DeleteChat { chat: CSV });
  screen.awaits_id("delete-chat");
}

/// All of its helpers are over, so that nothing is in the way.
fn helpers_are_over(mut world: World) -> World {
  let chat = world.chat_mut(CSV).unwrap();
  for question in chat.open_questions() {
    chat.answered(question, simpleharness_link::chat::Reply::Dropped);
  }
  for number in [WINTER, ROUTES, REVIEW] {
    ended(chat, number, Ended::Done, None);
  }
  world
}

#[test]
fn worktrees_what_is_lost_with_one_is_said_before() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  asks_to_remove(&mut screen);
  screen.until("it is looked at", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  assert_eq!(
    says(&screen, "remove-worktree"),
    "Remove this worktree? last-csv-row · from main 2 commits Its folder is deleted, also what git ignores there, such as \
     .env. The chat stays, and the 2 commits stay on the branch last-csv-row. Remove Cancel"
  );
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("cancel"), "Enter loses nothing");
  screen.picture("remove-worktree");
  screen.key("Esc");
  screen.settle();

  let files = ["src/a.rs", "src/b.rs", "notes/", "d.md"];
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 0, 0, &files)));
  screen.wait(DOUBLE);
  asks_to_remove(&mut screen);
  screen.awaits("4 files are not committed and will be lost");
  let shown = says(&screen, "remove-worktree");
  assert!(shown.contains("such as .env. The chat stays."), "{shown}");
  assert_eq!(
    screen.ids("lost-file-").len(),
    4,
    "three, and where the rest is: {shown}"
  );
  screen.click("lost-file-more");
  screen.awaits("d.md");
  screen.click("remove");
  screen.until("it is removed", |screen| !screen.is_there("remove-worktree"));
  assert_eq!(removed(&stage), [(TREE, format!("seen {files:?}"))]);
  screen.awaits_id("restore-branch");
  assert_eq!(says(&screen, "branch"), "last-csv-row · folder is gone Restore");
  assert!(screen.is_there("lines"), "the chat stays");
}

#[test]
fn worktrees_nothing_can_be_removed_before_it_is_looked_at() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  screen.settle();
  let looks = stage.holds_replies(|ask| matches!(ask, Ask::LookAtWorktree(_)));
  asks_to_remove(&mut screen);
  screen.awaits("Looking at what would be lost");
  assert!(is_dimmed(&mut screen, "remove"));
  assert_eq!(screen.focus().as_deref(), Some("cancel"), "from the start");
  looks.go();
  screen.until("the answer is there", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("cancel"), "and with the answer");
  assert!(!is_dimmed(&mut screen, "remove"));
  assert_eq!(removed(&stage), []);
}

#[test]
fn worktrees_the_question_is_put_again_if_more_would_be_lost() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  asks_to_remove(&mut screen);
  screen.until("it is looked at", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 2, 2, &["notes.md"])));
  screen.click("remove");
  screen.awaits("1 file is not committed and will be lost");
  screen.awaits("notes.md");
  screen.settle();
  let shown = says(&screen, "remove-worktree");
  assert!(
    shown.contains("Something was added to this worktree that you have not been told of"),
    "{shown}"
  );
  assert_eq!(removed(&stage).len(), 1);
  assert!(
    stage.world(|world| world.trees[0].stand != Stand::Gone),
    "nothing is gone yet"
  );
  screen.click("remove");
  screen.until("it is removed", |screen| !screen.is_there("remove-worktree"));
  assert_eq!(removed(&stage).len(), 2);
}

#[test]
fn worktrees_a_folder_that_a_program_holds_stays_and_the_question_says_why() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let why = "Windows does not let go of the folder.";
  stage.refuses(|ask| matches!(ask, Ask::RemoveWorktree { .. }), why);
  let mut screen = opened(&stage);
  asks_to_remove(&mut screen);
  screen.until("it is looked at", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  screen.double_click("remove");
  screen.awaits(why);
  assert_eq!(removed(&stage).len(), 1, "it was pressed twice");
  assert!(!screen.is_there("restore-branch"));
}

#[test]
fn worktrees_the_question_waits_for_a_runner_that_is_away() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  asks_to_remove(&mut screen);
  screen.until("it is looked at", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  loses_the_runner(&mut screen);
  assert!(is_dimmed(&mut screen, "remove"));
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 3, 3, &[])));
  finds_the_runner(&mut screen);
  screen.until("it is looked at again", |screen| {
    says(screen, "remove-worktree").contains("3 commits")
  });
  assert!(!is_dimmed(&mut screen, "remove"));
}

#[test]
fn worktrees_a_chat_goes_with_its_own() {
  let stage = Stage::with(in_a_worktree());
  stage.chat(CSV, |chat| chat.tasks.clear());
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.until("it is looked at", |screen| {
    says(screen, "delete-chat").contains("2 commits")
  });
  let shown = says(&screen, "delete-chat");
  assert!(
    shown.contains(
      "All that was said in it is gone for good, and the folder of its worktree is deleted, also what git ignores there, \
       such as .env. Its 2 commits stay on the branch last-csv-row."
    ),
    "{shown}"
  );
  screen.picture("delete-chat-with-its-worktree");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  let seen = Seen::from([(TREE, "seen []".to_owned())]);
  assert_eq!(deleted(&stage), [(CSV, seen)]);
}

#[test]
fn worktrees_a_chat_goes_with_those_of_its_helpers() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  screen.settle();
  let shown = says(&screen, "delete-chat");
  for expected in [
    "last-row 2 commits",
    "winter · still working 2 commits",
    "routes · waits for you",
    "All that was said in it is gone for good, and its 3 helpers are stopped. The folders of these 3 worktrees are deleted, \
     also what git ignores there, such as .env. Commits that are merged nowhere stay on their branches.",
    "2 files are not committed and will be lost",
    "winter: src/time.rs",
    "routes: src/routes.rs",
  ] {
    assert!(shown.contains(expected), "“{expected}” is not in “{shown}”");
  }
  screen.picture("delete-chat-with-helpers");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  let ids: Vec<_> = deleted(&stage).remove(0).1.into_keys().collect();
  assert_eq!(ids, [11, 12, 13]);
}

#[test]
fn worktrees_a_chat_waits_until_somebody_has_looked() {
  for (world, id) in [
    (in_a_worktree(), Some("looks")),
    (Stage::drawn().world(Clone::clone), None),
  ] {
    let stage = Stage::with(world);
    let mut screen = opened(&stage);
    let looks = stage.holds_replies(|ask| matches!(ask, Ask::WorktreesOfChat(_)));
    asks_to_delete(&mut screen);
    screen.turn();
    assert_eq!(
      screen.shows("Looking at what would be lost"),
      id.is_some(),
      "a word too early only flickers"
    );
    assert!(is_dimmed(&mut screen, "delete"));
    screen.click("delete");
    screen.wait(SECOND);
    screen.awaits("Looking at what would be lost");
    assert_eq!(deleted(&stage), []);
    looks.go();
    screen.until("the answer is there", |screen| {
      !screen.shows("Looking at what would be lost")
    });
    assert!(!is_dimmed(&mut screen, "delete"));
    screen.click("delete");
    screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  }
}

#[test]
fn worktrees_a_chat_is_asked_about_again_if_one_has_come_along() {
  let stage = Stage::with(helpers_are_over(side_by_side()));
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  stage.change(|world| {
    let another = Order::of("changelog", codex()).in_worktree(14);
    delegates(world.chat_mut(CSV).unwrap(), 5, &another);
    ended(world.chat_mut(CSV).unwrap(), 5, Ended::Done, None);
    world.has_worktree(14, CSV, Some(5), contents("changelog", 1, 1, &[]));
  });
  screen.settle();
  screen.click("delete");
  screen.until("it is there as well", |screen| {
    says(screen, "delete-chat").contains("changelog 1 commit")
  });
  screen.settle();
  assert!(
    says(&screen, "delete-chat").contains("A worktree goes with this chat, and nobody has said what is lost with it")
  );
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  assert_eq!(deleted(&stage).len(), 2);
}

#[test]
fn worktrees_what_cannot_be_named_is_said_to_be_lost() {
  let mut world = helpers_are_over(side_by_side());
  let why = || Obstacle::ImpossibleName {
    name: "aux.c".to_owned(),
  };
  world.tree(11).stand = Stand::Unseen {
    why: why(),
    unseen: "one".to_owned(),
  };
  world.tree(12).stand = Stand::Forgotten {
    unseen: Some("two".to_owned()),
  };
  world.tree(13).stand = Stand::Gone;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits(
    "What in last-row is not committed can’t be named, and all of it will be lost. Git knows a file “aux.c” in this \
     repository, and no file on Windows can be called so.",
  );
  screen.awaits("What in winter is not committed can’t be named, for the repository of this worktree was deleted");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  let seen = [(11, "one"), (12, "two"), (13, "")].map(|(id, seen)| (id, seen.to_owned()));
  assert_eq!(deleted(&stage), [(CSV, Seen::from(seen))]);
}

#[test]
fn worktrees_a_forgotten_one_has_to_be_restored_first() {
  let mut world = helpers_are_over(side_by_side());
  world.tree(12).stand = Stand::Forgotten { unseen: None };
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits("Git has forgotten the worktree winter");
  screen.settle();
  assert!(is_dimmed(&mut screen, "delete"));
}

#[test]
fn worktrees_one_in_which_another_chat_works_stays() {
  let mut world = in_a_worktree();
  world.chat_mut(CSV).unwrap().tasks.clear();
  let worktree = world.chat(CSV).unwrap().listed.worktree.clone();
  world.chat_mut(scene::ROUTES).unwrap().listed.worktree = worktree;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits("All that was said in it is gone for good. Its worktree stays, for another chat works in it.");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  assert_eq!(deleted(&stage), [(CSV, Seen::new())]);
  assert_eq!(stage.world(|world| world.trees.len()), 1);
}

#[test]
fn worktrees_a_helper_that_ends_while_it_is_asked_changes_nothing_that_was_read() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  let mut refusal = refusal("");
  refusal.told = told!("worktree.changed_since").whole();
  stage.change(|world| {
    world.holds(12, contents("winter", 3, 3, &["src/time.rs", "notes.md"]));
    ended(world.chat_mut(CSV).unwrap(), WINTER, Ended::Done, None);
  });
  screen.click("delete");
  screen.awaits(&refusal.told.sentence);
  screen.awaits("winter: notes.md");
  assert!(stage.world(|world| world.chat(CSV).is_some()));
}
