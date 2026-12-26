use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const STOPS: &str = "The runner, which does the work, has stopped. Starting it again…";
const INTERRUPTED: &str = "Interrupted: the runner, which does the work, stopped.";

#[test]
fn whole_goes_on_when_the_runner_was_killed() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("silent, please");
    window.last_with_text("unanswered-", "No answer yet");
    // What is saved comes up to half a second after what is shown.
    window.until("all of it is saved", |_| computer.has_written(r#""retry""#));
    computer.kills_the_next_runner_at_its_start();
    let is_gone = computer.kills_the_runner();
    window.awaits(STOPS);
    drop(is_gone);
    window.awaits(INTERRUPTED);
    window.until("nothing says any more that it is gone", |window| !window.shows(STOPS));
    assert_eq!(
      computer.runners_so_far(),
      3,
      "the first, the one that was doomed, and the one that is there now"
    );

    let again = window.last_with_text("try-again-", "Try again");
    window.press(&again);
    window.awaits("I go on where this was cut off.");
    window.awaits("This time it went well, and I am done.");
    window.awaits_the_end();
    let lines = window.text("lines");
    for once in ["silent, please", "I begin with a look at the project.", INTERRUPTED] {
      assert_eq!(lines.matches(once).count(), 1, "“{once}” in {lines}");
    }
  });
}

#[test]
fn whole_asks_nobody_any_more_when_the_runner_was_killed() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("command");
    window.awaits_id("approval");
    window.until("the question is saved", |_| computer.has_written(r#""asked""#));
    drop(computer.kills_the_runner());
    window.awaits_that_it_is_gone("approval");
    window.last_with_text("step-", "broke off");
    window.says("command, please");
    window.allows();
    window.awaits("All three tests pass.");
  });
}

#[test]
fn whole_finds_everything_in_a_new_window() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("question");
    window.awaits_id("question");
    window.press("sidebar-new-chat");
    window.awaits("What should we work on in ferry-times?");
    window.says("plan the work");
    window.awaits("This takes several steps.");
    drop(window);

    let mut window = Window::open(&computer, hands);
    window.press("chat-2");
    window.awaits("This takes several steps.");
    window.awaits("All ten steps are done.");
    window.awaits_the_end();
    let seen = window.text("lines");
    assert!(seen.contains("10 of 10 done"), "{seen}");
    drop(window);

    let mut window = Window::open(&computer, hands);
    window.press("chat-2");
    window.awaits("All ten steps are done.");
    assert_eq!(window.text("lines"), seen);
    window.press("chat-1");
    window.chooses_in_a_group("question-choice-", "Down", "question-choice-0");
    window.press("question-answer");
    window.last_with_text("reply-", "Chosen: \"Stop and say which one\"");
    assert_eq!(computer.runners_so_far(), 1);
  });
}

#[test]
fn whole_goes_on_without_a_window_or_stops_everything() {
  with_both_hands(|hands| {
    const NOT_SENT: &str = "slow, and not sent yet";
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("background");
    window.allows();
    window.awaits("goes on when I am done.");
    window.awaits_the_end();
    window.types("message-text", NOT_SENT);
    window.closes(|window| window.press("closing-keep"));

    let mut window = Window::open(&computer, hands);
    window.awaits("goes on when I am done.");
    window.until("what was not sent is there again", |window| {
      window.value("message-text") == NOT_SENT
    });
    let task = window.last_with_text("task-", "http://localhost:8080");
    window.reads(&task);
    window.press(&task);
    window.awaits_in("place-of-panes", "GET  /routes  200");
    window.press("message-send");
    window.awaits("A timetable begins as a spreadsheet");
    window.closes(|window| window.press("closing-stop"));
    computer.comes_to_rest();

    let mut window = Window::open(&computer, hands);
    window.awaits("You stopped Claude Code here.");
    let started = window.last_with_text("step-", "in the background");
    window.press(&started);
    window.awaits("It no longer runs, and what it printed is not kept.");
    assert_eq!(computer.runners_so_far(), 2);
  });
}
