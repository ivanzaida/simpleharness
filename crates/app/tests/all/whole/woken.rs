use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const FIRST: &str = "read what is there";
const SECOND: &str = "tests, all of them";
const GOES_ON: &str = "I go on as soon as they are over.";
const IS_WOKEN: &str = "One of three tests fails";
const TOLD: &str = "The app has told me this";
const HAS_ENDED: &str = "has ended";
const NOT_TOLD: &str = "Claude Code hasn’t been told.";

#[test]
fn whole_chat_whose_agent_was_woken_can_be_read_forked_and_gone_back_in() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says(FIRST);
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    window.wait(DOUBLE);
    window.says(SECOND);
    window.allows();
    window.awaits(GOES_ON);
    window.awaits(IS_WOKEN);
    window.awaits_the_end();
    let line = window.last_with_text("woken-", HAS_ENDED);
    assert!(window.label(&line).contains("1 failed"), "{}", window.label(&line));
    window.press(&line);
    window.awaits_id("output-of-task-1");
    window.scroll("lines", -9000.0);
    window.awaits("The rest looks alike.");
    window.scroll("lines", 9000.0);
    window.awaits(IS_WOKEN);

    let fork = window.last_under("fork");
    window.press(&fork);
    window.awaits("Goes on from");
    window.awaits(IS_WOKEN);
    let line = window.ids("goes-on-").remove(0);
    window.press(&format!("{line}-chat"));
    window.awaits_that_it_is_gone(&line);
    window.awaits(IS_WOKEN);

    window.wait(DOUBLE);
    let second = window.last_with_text("message-", SECOND);
    let number = second.strip_prefix("message-").unwrap();
    window.press(&format!("under-{number}-back"));
    window.press("go-back");
    window.awaits_that_it_is_gone("go-back-in-chat");
    window.until("its words are in the box", |own| own.value("message-text") == SECOND);
    window.until("what came after is gone", |own| !own.text("lines").contains(GOES_ON));
    let chat = window.text("lines");
    assert!(chat.contains("The rest looks alike."), "{chat}");
    window.wait(DOUBLE);
    window.key("Enter");
    window.allows();
    window.awaits(IS_WOKEN);
    window.awaits_the_end();
  });
}

#[test]
fn whole_agent_that_was_stopped_is_told_of_its_task_only_at_a_press() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says(SECOND);
    window.allows();
    window.awaits(GOES_ON);
    window.awaits_the_end();
    window.wait(DOUBLE);
    window.says("slow");
    window.press("message-stop");
    window.awaits(NOT_TOLD);
    window.awaits_the_end();
    assert!(!window.shows(TOLD), "nobody has told it");
    let tell = window.last_with_text("woken-", "Tell it now");
    window.press(&tell);
    window.awaits_that_it_is_gone(&tell);
    window.awaits(TOLD);
    window.awaits_the_end();
    assert!(!window.shows(NOT_TOLD));
    let line = window.last_with_text("woken-", HAS_ENDED);
    assert!(window.label(&line).contains("1 failed"));
  });
}
