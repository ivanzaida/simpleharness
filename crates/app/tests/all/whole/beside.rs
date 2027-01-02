use std::path::Path;
use std::process::Command;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

/// The same repository on both, as far as its address says.
fn has_an_origin(computer: &Computer) {
  let git = |does: &[&str]| {
    let project: &Path = computer.project();
    let done = Command::new("git").arg("-C").arg(project).args(does).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
  };
  git(&["remote", "add", "origin", "https://github.com/kim/ferry-times.git"]);
}

#[test]
fn whole_works_with_two_computers_in_one_window() {
  with_both_hands(|hands| {
    let (here, mini) = (Computer::with_the_project(), Computer::with_the_project());
    has_an_origin(&here);
    has_an_origin(&mini);
    let mut window = Window::beside(&here, &mini, hands);
    window.says("question");
    window.awaits_id("question");
    window.press("sidebar-new-chat");
    window.until("both have told that it is one project", |window| {
      window.is_there("under-box-computer")
    });
    window.picks("under-box-computer", "choose-computer-1");
    window.awaits_in("under-box-computer", "Mini PC");
    window.says("plan the work");
    window.awaits("This takes several steps.");
    // The first chat of each has the same number.
    window.awaits_id("chat-1-1");

    let gone = mini.kills_the_runner();
    window.press("chat-1");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-0");
    window.press("question-answer");
    window.last_with_text("reply-", "Chosen: \"Stop and say which one\"");
    drop(gone);

    window.press("chat-1-1");
    window.awaits("This takes several steps.");
    window.says("question");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-0");
    window.press("question-answer");
    window.last_with_text("reply-", "Chosen: \"Stop and say which one\"");
    assert_eq!((here.runners_so_far(), mini.runners_so_far()), (1, 2));
    drop(window);

    let mut window = Window::beside(&here, &mini, hands);
    window.awaits_id("chat-1-1");
    window.press("chat-1-1");
    window.awaits("This takes several steps.");
  });
}
