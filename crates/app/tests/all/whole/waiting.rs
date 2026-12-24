use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const NOT_SENT: &str = "not sent";
const FIRST: &str = "plan the timetable";
const CHANGED: &str = "read what is there";
const SECOND: &str = "edit the import";

fn waiting(window: &mut Window, words: &str) -> String {
  window.last_with_text("waiting-", words)
}

#[test]
fn whole_keeps_messages_until_the_agent_can_have_them() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    // It works for as long as nobody has answered what it asks.
    window.says("command");
    window.awaits_id("approval");
    window.says_meanwhile(FIRST);
    window.says_meanwhile(SECOND);
    let (first, second) = (waiting(&mut window, FIRST), waiting(&mut window, SECOND));
    window.awaits_in(&first, "after this step");

    window.press(&format!("{first}-change"));
    window.awaits_id("message-editing");
    window.awaits_that_it_is_gone(&first);
    assert_eq!(window.value("message-text"), FIRST);
    window.types("message-text", CHANGED);
    window.wait(DOUBLE);
    window.key("Enter");
    window.awaits_that_it_is_gone("message-editing");
    let changed = waiting(&mut window, CHANGED);
    assert!(
      window.bounds(&changed).y < window.bounds(&second).y,
      "it keeps its place"
    );

    window.press(&format!("{second}-remove"));
    window.awaits_that_it_is_gone(&second);
    window.press("message-stop");
    window.awaits_in(&changed, NOT_SENT);
    window.awaits_the_end();
    assert!(
      !window.shows("The rest looks alike."),
      "nothing goes by itself after a stop"
    );

    window.press(&format!("{changed}-send"));
    window.awaits_that_it_is_gone(&changed);
    window.awaits("The rest looks alike.");
    window.awaits_the_end();
    let chat = window.text("lines");
    assert_eq!(chat.matches(CHANGED).count(), 1, "{chat}");
    assert!(!chat.contains(FIRST) && !chat.contains(SECOND));
  });
}
