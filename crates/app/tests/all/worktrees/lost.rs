use std::collections::BTreeMap;

use simpleharness::place::Dialog;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::told;
use simpleharness_link::turn::Ended;
use simpleharness_link::worktree::{Obstacle, Stand, WorktreeId};
use simpleharness_ui::presses::DOUBLE;

use super::{SECOND, TREE, finds_the_runner, loses_the_runner, opened, says};
use crate::support::helping::{Order, REVIEW, ROUTES, WINTER, delegates, ended, in_a_worktree, side_by_side};
use crate::support::scene::{self, CSV, codex};
use crate::support::screen::Screen;
use crate::support::stage::{Held, Stage};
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
  screen.awaits("removed");
  assert_eq!(says(&screen, "branch"), "last-csv-row removed");
  assert!(!screen.is_there("restore-branch"), "nothing is wrong");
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
  assert!(screen.is_dimmed("remove"));
  assert_eq!(screen.focus().as_deref(), Some("cancel"), "from the start");
  looks.go();
  screen.until("the answer is there", |screen| {
    says(screen, "remove-worktree").contains("2 commits")
  });
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("cancel"), "and with the answer");
  assert!(!screen.is_dimmed("remove"));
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
  assert!(screen.is_dimmed("remove"));
  stage.change(|world| world.holds(TREE, contents("last-csv-row", 3, 3, &[])));
  finds_the_runner(&mut screen);
  screen.until("it is looked at again", |screen| {
    says(screen, "remove-worktree").contains("3 commits")
  });
  assert!(!screen.is_dimmed("remove"));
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
      "All that was said in it is gone for good. Its worktree is deleted too: last-csv-row 2 commits What git ignores there \
       goes too, such as .env. Its 2 commits stay on the branch."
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
  let expected = "All that was said in it is gone for good, and its 3 helpers are stopped. Its 3 worktrees are deleted too: \
    winter · still working 2 commits routes · waits for you last-row · helper “last-row” 2 commits \
    2 files are not committed and will be lost: winter : src/time.rs routes : src/routes.rs \
    What git ignores there goes too, such as .env. Commits that are merged nowhere stay on their branches.";
  assert!(shown.contains(expected), "“{expected}” is not in “{shown}”");
  screen.picture("delete-chat-with-helpers");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  let ids: Vec<_> = deleted(&stage).remove(0).1.into_keys().collect();
  assert_eq!(ids, [11, 12, 13]);
}

#[track_caller]
fn says_only_what_is_sure(screen: &Screen<'_>) {
  let shown = says(screen, "delete-chat");
  assert!(shown.contains("All that was said in it is gone for good."), "{shown}");
  assert!(
    !shown.contains("stay as they are") && !shown.contains("worktree"),
    "{shown}"
  );
}

#[test]
fn worktrees_a_look_that_is_refused_leaves_no_wrong_word() {
  let stage = Stage::with(in_a_worktree());
  let why = "Git does not answer.";
  let looks = |ask: &Ask| matches!(ask, Ask::WorktreesOfChat(_) | Ask::LookAtWorktree(_));
  stage.refuses(looks, why);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits(why);
  screen.wait(SECOND);
  says_only_what_is_sure(&screen);
  assert!(!screen.shows("Looking at what would be lost"));
  assert!(screen.is_dimmed("delete"));
  screen.key("Esc");
  screen.settle();

  screen.desk.dialogs.open(Dialog::RemoveWorktree {
    worktree: TREE,
    chat: CSV,
  });
  screen.awaits_id("remove-worktree");
  screen.awaits(why);
  assert_eq!(
    says(&screen, "remove-worktree"),
    format!("Remove this worktree? {why} Remove Cancel")
  );
  assert!(screen.is_dimmed("remove"));
}

#[test]
fn worktrees_a_press_does_not_count_for_an_answer_that_nobody_has_read() {
  let is_a_look = |ask: &Ask| matches!(ask, Ask::WorktreesOfChat(_) | Ask::LookAtWorktree(_));
  let lost = "1 file is not committed and will be lost";
  for (question, button) in [("delete-chat", "delete"), ("remove-worktree", "remove")] {
    let stage = Stage::with(in_a_worktree());
    stage.chat(CSV, |chat| chat.tasks.clear());
    let mut screen = opened(&stage);
    let went = |stage: &Stage| deleted(stage).len() + removed(stage).len();
    let answers = |screen: &mut Screen<'_>, looks: Held, expected: &str| {
      screen.wait(SECOND);
      assert!(screen.is_dimmed(button));
      looks.go();
      screen.until(expected, |screen| says(screen, question).contains(expected));
      assert!(!screen.is_dimmed(button));
      let before = went(&stage);
      screen.pressed_before(DOUBLE, |screen| screen.click(button));
      screen.settle();
      assert_eq!(went(&stage), before, "{button}: nobody can have read “{expected}”");
      screen.wait(SECOND);
    };

    let looks = stage.holds_replies(is_a_look);
    screen.desk.dialogs.open(match question {
      "delete-chat" => Dialog::DeleteChat { chat: CSV },
      _ => Dialog::RemoveWorktree {
        worktree: TREE,
        chat: CSV,
      },
    });
    screen.awaits_id(question);
    answers(&mut screen, looks, "2 commits");

    stage.change(|world| world.holds(TREE, contents("last-csv-row", 2, 2, &["notes.md"])));
    let looks = stage.holds_replies(is_a_look);
    screen.click(button);
    screen.awaits("Something was added to this worktree that you have not been told of");
    assert_eq!(went(&stage), 1);
    answers(&mut screen, looks, lost);
    screen.click(button);
    screen.until("it is gone", |screen| !screen.is_there(question));
    assert_eq!(went(&stage), 2);
  }
}

#[test]
fn worktrees_the_question_stays_as_it_was_read_while_the_chat_is_deleted() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  screen.settle();
  let read = says(&screen, "delete-chat");
  assert!(read.contains("and its 3 helpers are stopped"), "{read}");
  let deletes = stage.holds(|ask| matches!(ask, Ask::DeleteWithWorktrees { .. }));
  screen.click("delete");
  screen.until("it is asked", |_| !deleted(&stage).is_empty());
  stage.change(|world| {
    for number in [WINTER, ROUTES, REVIEW] {
      ended(world.chat_mut(CSV).unwrap(), number, Ended::Stopped, None);
    }
  });
  screen.until("the helpers are stopped", |screen| {
    let chat = screen.desk.known.shown().get_untracked();
    chat
      .helpers
      .with_untracked(|helpers| helpers.iter().all(|helper| helper.is_over()))
  });
  screen.settle();
  assert_eq!(
    says(&screen, "delete-chat").replace(" Delete", ""),
    read.replace(" Delete", "")
  );
  deletes.go();
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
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
    assert!(screen.is_dimmed("delete"));
    screen.click("delete");
    screen.wait(SECOND);
    screen.awaits("Looking at what would be lost");
    says_only_what_is_sure(&screen);
    screen.picture("delete-chat-while-somebody-looks");
    assert_eq!(deleted(&stage), []);
    looks.go();
    screen.until("the answer is there", |screen| {
      !screen.shows("Looking at what would be lost")
    });
    let has_worktree = id.is_some();
    assert_eq!(says(&screen, "delete-chat").contains("stay as they are"), !has_worktree);
    assert!(!screen.is_dimmed("delete"));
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
    says(screen, "delete-chat").contains("Its 4 worktrees are deleted too")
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
  assert!(screen.is_dimmed("delete"));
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
fn worktrees_the_question_names_the_chats_that_lose_the_folder_as_well() {
  let mut world = in_a_worktree();
  world.chat_mut(CSV).unwrap().tasks.clear();
  let worktree = world.chat(CSV).unwrap().listed.worktree.clone();
  world.chat_mut(scene::ROUTES).unwrap().listed.worktree = worktree.clone();
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  for expected in [
    "stay on the branch last-csv-row. 1 other chat works in it and loses the folder as well.",
    "stay on the branch last-csv-row. 2 other chats work in it and lose the folder as well.",
  ] {
    screen.desk.dialogs.open(Dialog::RemoveWorktree {
      worktree: TREE,
      chat: CSV,
    });
    screen.awaits_id("remove-worktree");
    screen.until(expected, |screen| says(screen, "remove-worktree").contains(expected));
    screen.picture("remove-worktree-of-several-chats");
    screen.key("Esc");
    screen.settle();
    stage.change(|world| {
      world
        .chat_mut(scene::PARSER)
        .unwrap()
        .listed
        .worktree
        .clone_from(&worktree)
    });
  }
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
  screen.awaits("notes.md");
  assert!(says(&screen, "delete-chat").contains("winter : notes.md"));
  assert!(stage.world(|world| world.chat(CSV).is_some()));
}

#[test]
fn worktrees_a_chat_goes_with_those_that_its_agents_have_made() {
  let mut world = in_a_worktree();
  world.has_made(2, CSV, contents("csv-crate", 1, 0, &[]));
  world.has_made(
    3,
    CSV,
    contents(
      "own-reader-of-the-timetables-of-both-harbours",
      1,
      1,
      &["src/reader.rs"],
    ),
  );
  let tests = Order::of("tests", codex()).in_worktree(4);
  delegates(world.chat_mut(CSV).unwrap(), 5, &tests);
  ended(world.chat_mut(CSV).unwrap(), 5, Ended::Done, None);
  world.has_worktree(4, CSV, Some(5), contents("quoted-commas", 2, 2, &[]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  screen.settle();
  let shown = says(&screen, "delete-chat");
  for expected in [
    "1 command All that was said in it is gone for good. The command in it is stopped. Its 4 worktrees are deleted too: \
     last-csv-row 2 commits own-reader-of-the-timetables-of-both-harbours 1 commit csv-crate merged Show more · 1",
    "1 file is not committed and will be lost: own-reader-of-the-timeta… : src/reader.rs",
  ] {
    assert!(shown.contains(expected), "“{expected}” is not in “{shown}”");
  }
  screen.picture("delete-chat-with-what-it-has-made");
  screen.click("deleted-worktree-more");
  screen.settle();
  let shown = says(&screen, "delete-chat");
  assert!(shown.contains("quoted-commas · helper “tests” 2 commits"), "{shown}");
  screen.click("delete");
  screen.until("it is deleted", |_| stage.world(|world| world.chat(CSV).is_none()));
  let ids: Vec<_> = deleted(&stage).remove(0).1.into_keys().collect();
  assert_eq!(ids, [1, 2, 3, 4]);
}

#[test]
fn worktrees_the_only_one_that_goes_with_a_chat_is_named_too() {
  let mut world = Stage::drawn().world(Clone::clone);
  world.chat_mut(CSV).unwrap().tasks.clear();
  world.has_made(2, CSV, contents("csv-crate", 1, 0, &["notes.md"]));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  asks_to_delete(&mut screen);
  screen.awaits_id("lost-file-0");
  let shown = says(&screen, "delete-chat");
  assert!(
    shown.contains("Its worktree is deleted too: csv-crate merged 1 file is not committed and will be lost: notes.md"),
    "one has no branch before its files: {shown}"
  );
}

#[test]
fn worktrees_the_helpers_of_a_chat_that_is_not_open_have_their_names() {
  let mut world = helpers_are_over(side_by_side());
  world.holds(12, contents("quoted-commas", 2, 2, &[]));
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.settle();
  asks_to_delete(&mut screen);
  screen.awaits("quoted-commas");
  let shown = says(&screen, "delete-chat");
  assert!(shown.contains("quoted-commas · helper “winter” 2 commits"), "{shown}");
}
