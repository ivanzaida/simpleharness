use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const NOT_SENT: &str = "not sent";
const OF_THE_PERSON: &str = "read the evening report";
const TOMORROW: &str = "read the morning report";
const OF_THE_AGENT: &str = "whether the timetable is still the same";
const AGAIN_OF_THE_AGENT: &str = "run the tests for CSV files once more";
const HAS_READ: &str = "The rest looks alike.";

fn has_plans_of_an_agent(window: &mut Window) {
  window.picks("under-box-mode", "choose-mode-autopilot");
  window.awaits_in("under-box-mode", "Autopilot");
  window.says("later");
  window.awaits("This is what is planned now:");
  window.awaits_the_end();
}

fn plans(window: &mut Window, message: &str, when: &str) -> String {
  window.types("message-text", message);
  window.press("message-later");
  window.picks_in_it(when);
  window.last_with_text("waiting-", message)
}

fn begins_another(window: &mut Window) {
  window.press("sidebar-new-chat");
  window.awaits("What should we work on in ferry-times?");
}

fn is_all_planned(window: &mut Window) -> String {
  has_plans_of_an_agent(window);
  let said = window.text("lines");
  begins_another(window);
  plans(window, OF_THE_PERSON, "message-later-hour");
  plans(window, TOMORROW, "message-later-tomorrow");
  begins_another(window);
  window.says("slow, please");
  window.awaits("A timetable begins as a spreadsheet");
  said
}

/// Of each message there is one row that says so, also if it is one of a series that goes on.
fn was_missed(window: &mut Window, words: &str) {
  window.until(&format!("“{words}” was not sent"), |own| {
    let rows = own.ids("waiting-");
    let mut rows = rows.iter().map(|row| own.text(row));
    rows.any(|row| row.contains(words) && row.contains(NOT_SENT))
  });
}

fn nothing_has_begun(window: &mut Window, said: &str) {
  window.press("chat-1");
  for words in [OF_THE_AGENT, AGAIN_OF_THE_AGENT] {
    was_missed(window, words);
  }
  assert_eq!(window.text("lines"), said);
  window.press("chat-2");
  was_missed(window, OF_THE_PERSON);
  assert!(!window.shows(HAS_READ));
}

#[test]
fn whole_nothing_runs_once_everything_was_stopped_whatever_is_planned() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    let said = is_all_planned(&mut window);
    window.closes(|window| {
      window.awaits_in("closing", "Messages are planned in 2 chats.");
      window.press("closing-stop");
    });
    computer.clock_is_ahead(61);
    computer.comes_to_rest();

    let mut window = Window::open(&computer, hands);
    assert_eq!(computer.runners_so_far(), 2);
    nothing_has_begun(&mut window, &said);
    let tomorrow = window.last_with_text("waiting-", TOMORROW);
    assert!(!window.text(&tomorrow).contains(NOT_SENT));
  });
}

#[test]
fn whole_nothing_begins_beside_a_second_window_once_the_first_has_stopped_everything() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    let mut second = Window::open(&computer, hands);
    let said = is_all_planned(&mut window);
    window.closes(|window| window.press("closing-stop"));
    computer.clock_is_ahead(61);
    nothing_has_begun(&mut second, &said);
    assert_eq!(computer.runners_so_far(), 1);
    // What is still planned is of the person, and that is nothing to ask about.
    second.closes_without_a_question();
    computer.comes_to_rest();
  });
}

#[test]
fn whole_planned_messages_go_without_a_window_that_was_closed_to_keep_working() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    is_all_planned(&mut window);
    window.closes(|window| window.press("closing-keep"));
    computer.clock_is_ahead(3);

    let mut window = Window::open(&computer, hands);
    assert_eq!(computer.runners_so_far(), 1);
    window.press("chat-1");
    window.awaits(HAS_READ);
    let line = window.last_with_text("own-message-", OF_THE_AGENT);
    let says = window.label(&line);
    assert!(says.ends_with("· planned by Claude Code"), "{says}");
    let row = window.last_with_text("waiting-", AGAIN_OF_THE_AGENT);
    window.awaits_in(&row, "every 5 minutes");
    window.press(&format!("{row}-remove"));
    window.awaits_that_it_is_gone(&row);
  });
}
