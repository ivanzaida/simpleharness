use std::time::Duration;

use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;
use super::worktrees::worktrees;

const FIRST: &str = "read what is there";
const CHANGED: &str = "read it once more";
const SERIES: &str = "plan the work";
const HOUR: u64 = 60;
const DAY: u64 = 24 * HOUR;

const TO_ITSELF: &str = "later";

fn row(window: &mut Window, words: &str) -> String {
  window.last_with_text("waiting-", words)
}

fn opens_the_menu(window: &mut Window, message: &str) {
  window.types("message-text", message);
  window.press("message-later");
  window.awaits_id("message-later-menu");
}

fn the_clocks_of_both_go_on(computer: &Computer, window: &mut Window, before: &mut u64, minutes: u64) {
  *before += minutes;
  computer.clock_is_ahead(*before);
  window.wait(Duration::from_secs(minutes * 60));
}

fn changes(window: &mut Window, planned: &str) {
  window.press(&format!("{planned}-change"));
  window.awaits_id("message-editing");
  window.awaits_that_it_is_gone(planned);
  window.wait(DOUBLE);
  window.types("message-text", CHANGED);
}

#[test]
fn whole_message_is_planned_changed_sent_at_its_time_and_missed_without_a_runner() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    let mut ahead = 0;
    opens_the_menu(&mut window, FIRST);
    window.picks_in_it("message-later-hour");
    let first = row(&mut window, FIRST);
    window.press(&format!("{first}-change"));
    window.awaits_id("message-editing");
    window.awaits_that_it_is_gone(&first);
    assert_eq!(window.value("message-text"), FIRST);
    window.wait(DOUBLE);
    window.types("message-text", CHANGED);
    window.key("Enter");
    window.awaits_that_it_is_gone("message-editing");
    let changed = row(&mut window, CHANGED);
    assert!(!window.is_there("message-stop") && !window.shows("The rest looks alike."));

    the_clocks_of_both_go_on(&computer, &mut window, &mut ahead, HOUR + 1);
    window.awaits_that_it_is_gone(&changed);
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    assert!(window.text("lines").contains(CHANGED));

    opens_the_menu(&mut window, SERIES);
    window.picks_in_it("message-later-another");
    window.awaits_id("message-later-time");
    window.picks_in_it("message-later-repeat");
    window.picks_in_it("message-later-every-day");
    window.awaits_in("message-later-repeat", "Every day");
    window.picks_in_it("message-later-send");
    let series = row(&mut window, "every day at 9:00, next");
    window.until("the sidebar says so too", |own| {
      own.ids("chat-").iter().any(|id| id.ends_with("-next"))
    });

    window.until("it is saved", |_| computer.has_written(SERIES));
    let is_gone = computer.kills_the_runner();
    the_clocks_of_both_go_on(&computer, &mut window, &mut ahead, 2 * DAY);
    drop(is_gone);
    let missed = row(&mut window, "not sent");
    assert_ne!(missed, series);
    window.awaits_in(&missed, "was for");
    window.awaits_in(&series, "every day at 9:00, next");
    assert!(!window.shows("All ten steps are done."), "it is not sent by itself");

    window.press(&format!("{missed}-send"));
    window.awaits_that_it_is_gone(&missed);
    window.awaits("All ten steps are done.");
    window.awaits_the_end();
    window.press(&format!("{series}-remove"));
    window.awaits_that_it_is_gone(&series);
  });
}

#[test]
fn whole_message_that_was_missed_makes_its_worktree_only_with_the_arrow() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    let mut ahead = 0;
    window.picks("under-box-works", "in-worktree");
    window.awaits_in("under-box-works", "New worktree");
    opens_the_menu(&mut window, FIRST);
    window.picks_in_it("message-later-hour");
    row(&mut window, FIRST);

    window.until("it is saved", |_| computer.has_written(FIRST));
    let is_gone = computer.kills_the_runner();
    the_clocks_of_both_go_on(&computer, &mut window, &mut ahead, 3 * HOUR);
    drop(is_gone);
    let missed = row(&mut window, "not sent");
    window.awaits_in(&missed, "was for");
    window.wait(Duration::from_secs(1));
    assert!(window.is_there(&missed) && window.value("message-text").is_empty());
    assert_eq!(worktrees(&computer), 0);

    window.press(&format!("{missed}-send"));
    window.awaits_that_it_is_gone(&missed);
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    assert_eq!(worktrees(&computer), 1);
  });
}

#[test]
fn whole_message_is_still_being_changed_when_the_window_is_opened_again() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    opens_the_menu(&mut window, FIRST);
    window.picks_in_it("message-later-hour");
    let first = row(&mut window, FIRST);
    changes(&mut window, &first);
    window.closes_without_a_question();

    let mut window = Window::open(&computer, hands);
    window.until("it is in the box again", |own| own.value("message-text") == CHANGED);
    // Not before the runner holds it back for this window as well.
    window.until("it can be sent", |own| own.takes_a_press("message-send"));
    window.key("Enter");
    row(&mut window, CHANGED);
    window.awaits_that_it_is_gone("message-editing");

    window.wait(DOUBLE);
    window.says(TO_ITSELF);
    for _ in 0..2 {
      window.allows();
    }
    window.awaits_the_end();
    let of_the_agent = row(&mut window, "whether the timetable is still the same");
    changes(&mut window, &of_the_agent);
    window.closes(|window| window.press("closing-stop"));

    let mut window = Window::open(&computer, hands);
    window.until("it is in the box again", |own| own.value("message-text") == CHANGED);
    assert!(window.is_there("message-editing"));
    window.press("message-stop-editing");
    row(&mut window, "whether the timetable is still the same");
    window.awaits_that_it_is_gone("message-editing");
    window.closes(|window| window.press("closing-stop"));
  });
}

#[test]
fn whole_agent_that_plans_messages_says_for_when_they_are() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says(TO_ITSELF);
    window.allows();
    window.last_with_text("step-", "Planned a message to go");
    window.allows();
    window.awaits("This is what is planned now:");
    window.awaits_the_end();
    // Three steps are folded into one line, and in there two of the same tool into another.
    for fold in ["-more", "-times"] {
      window.until(&format!("a step ends with `{fold}`"), |own| {
        own.ids("step-").iter().any(|id| id.ends_with(fold))
      });
      let folded = window.ids("step-").into_iter().rfind(|id| id.ends_with(fold));
      window.press(&folded.unwrap());
    }
    window.last_with_text("step-", "Planned a message to go every 5 minutes");
    window.last_with_text("step-", "Looked at what is planned");
    for words in ["whether the timetable is still the same", "run the tests for CSV files"] {
      let planned = row(&mut window, words);
      window.press(&format!("{planned}-remove"));
      window.awaits_that_it_is_gone(&planned);
    }
  });
}
