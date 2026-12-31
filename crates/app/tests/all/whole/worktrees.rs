use std::fs;

use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const NOTES: &str = "practice.md";

pub fn worktrees(computer: &Computer) -> usize {
  let own = computer.project().join(".simpleharness/worktrees");
  let folders = fs::read_dir(own).map(|own| own.filter(|entry| entry.as_ref().unwrap().path().is_dir()).count());
  folders.unwrap_or(0)
}

#[test]
fn whole_chat_works_in_a_worktree_of_its_own() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.picks("under-box-works", "in-worktree");
    window.awaits_in("under-box-works", "New worktree");
    assert_eq!(worktrees(&computer), 0, "the first message makes it");
    window.says("commit what I have written");
    window.allows();
    window.awaits_the_end();
    window.awaits_in("branch", "1 commit");
    window.awaits_in("project-folder", "worktree");
    let works = window.text("under-box-works");
    assert!(!works.contains("New worktree"), "{works}");
    assert_eq!(worktrees(&computer), 1);
    assert!(
      !computer.project().join(NOTES).exists(),
      "nothing was written into the project"
    );

    window.reads("branch");
    window.picks("branch", "branch-remove");
    window.awaits_in("remove-worktree", "the 1 commit stays on the branch");
    window.wait(DOUBLE);
    window.press("remove");
    window.awaits_that_it_is_gone("remove-worktree");
    window.awaits_in("branch", "removed");
    window.until("its folder is gone", |_| worktrees(&computer) == 0);
    window.awaits_that_it_is_gone("changes");
    window.reads("branch");
    window.picks("branch", "branch-restore");
    window.awaits_in("branch", "1 commit");
    window.awaits_id("changes");
    window.press("title-bar-changes");
    window.awaits_id("changed-file-practice.md");
    window.press("close-changes");
    assert_eq!(worktrees(&computer), 1);

    window.press("sidebar-new-chat");
    window.awaits_in("under-box-works", "New worktree");
    window.desk.places.back();
    window.awaits_in("branch", "1 commit");
    window.picks("title-bar-name", "chat-delete");
    window.awaits_in("delete-chat", "Its 1 commit stays on the branch");
    window.wait(DOUBLE);
    window.press("delete");
    window.awaits_that_it_is_gone("delete-chat");
    window.until("its folder is gone", |_| worktrees(&computer) == 0);
  });
}

#[test]
fn whole_message_comes_back_if_no_worktree_can_be_made() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.picks("under-box-works", "in-worktree");
    window.awaits_in("under-box-works", "New worktree");
    // A file where the folder of all worktrees has to be.
    fs::create_dir_all(computer.project().join(".simpleharness")).unwrap();
    fs::write(computer.project().join(".simpleharness/worktrees"), "").unwrap();
    let message = "commit what I have written";
    window.types("message-text", message);
    window.key("Enter");
    window.awaits_id("refused-close");
    window.until("the message is back", |own| own.value("message-text") == message);
    window.awaits_in("under-box-works", "New worktree");
    assert!(!computer.project().join(NOTES).exists());
  });
}

#[test]
fn whole_helpers_work_side_by_side() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("helpers");
    for _ in 0..2 {
      window.awaits_id("approval");
      window.reads("approval");
      let asked = window.text("approval-body");
      assert!(asked.contains("importer · ") || asked.contains("routes · "), "{asked}");
      window.allows();
      window.until("it is answered", |own| {
        !own.is_there("approval") || own.text("approval-body") != asked
      });
    }
    window.press("helpers");
    window.awaits_id("close-helpers");
    window.until("two have committed something", |own| {
      let done = [1, 2, 3].map(|helper| own.text(&format!("pane-helper-{helper}")).contains("done"));
      done.into_iter().filter(|is_done| *is_done).count() >= 2
    });
    window.awaits("is done");
    window.awaits("1 commit");
    assert_eq!(worktrees(&computer), 3);

    window.repeats("the second helper is shown", |own| {
      // Another one can end just now, and then this one has moved.
      own.reads("pane-helper-2");
      own.press("pane-helper-2");
      own.is_there("branch-of-2")
    });
    window.awaits_in("branch-of-2", "routes · from main");
    window.awaits_in("branch-of-2", "not merged");
    window.reads("branch-of-2");
    window.picks("branch-of-2", "branch-of-2-changes");
    window.awaits_id("close-changes");
    window.until("the change is that of this helper", |own| {
      let files = own.ids("changed-file-");
      let mut chosen = files
        .iter()
        .filter(|id| own.said(id, "a11y_selected").as_deref() == Some("true"));
      chosen.next().is_some_and(|id| id.contains("routes"))
    });

    window.picks("title-bar-name", "chat-delete");
    window.awaits_in("delete-chat", "Its 3 worktrees are deleted too");
    window.wait(DOUBLE);
    window.press("delete");
    window.awaits_that_it_is_gone("delete-chat");
    window.until("their folders are gone", |_| worktrees(&computer) == 0);
  });
}

#[test]
fn whole_message_waits_in_the_box_until_a_folder_is_restored() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.picks("under-box-works", "in-worktree");
    window.awaits_in("under-box-works", "New worktree");
    window.says("read what is there");
    window.awaits_the_end();
    window.awaits_id("branch");
    assert_eq!(worktrees(&computer), 1);
    let folder = computer.project().join(".simpleharness/worktrees");
    // While git looks through it, Windows lets nobody delete it.
    window.until("its folder is deleted", |_| {
      let _ = fs::remove_dir_all(&folder);
      !folder.exists()
    });
    let message = "read it once more";
    window.types("message-text", message);
    window.key("Enter");
    window.awaits("The worktree of this chat is no longer there");
    window.until("the message is back", |own| own.value("message-text") == message);
    window.awaits_in("branch", "folder is gone");
    window.press("restore-branch");
    window.awaits_that_it_is_gone("restore-branch");
    assert_eq!(worktrees(&computer), 1);
    window.press("message-send");
    window.until("it is sent", |own| own.value("message-text").is_empty());
    window.awaits_the_end();
  });
}

#[test]
fn whole_window_that_is_opened_again_finds_all_helpers() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("crowd");
    window.awaits_id("question");
    window.closes(|window| window.press("closing-keep"));

    let mut window = Window::open(&computer, hands);
    window.awaits_in("question", "question · ");
    window.awaits("question waits for your answer");
    window.press("helpers");
    window.awaits_id("close-helpers");
    window.awaits("1 waits for you, 2 stopped");
    window.awaits_in("pane-helper-4", "waits for you");
    window.awaits_in("pane-helper-2", "at its limit until");
    window.press("message-stop");
    window.awaits_in("pane-helper-4", "stopped by you");
    window.awaits_that_it_is_gone("question");
    window.awaits("Ask for a follow-up");
    window.reads("go-on-pane-helper-2");
    window.press("go-on-pane-helper-2");
    window.awaits_in("pane-helper-2", "done");
    window.awaits_the_end();
  });
}
