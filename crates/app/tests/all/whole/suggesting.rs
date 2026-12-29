use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const TAKES: &str = "message-takes-suggestion";

#[test]
fn whole_suggests_the_next_message_and_tab_takes_it() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("next");
    window.awaits_the_end();
    assert!(!window.is_there(TAKES));
    window.says("next");
    window.awaits_the_end();
    window.awaits_id(TAKES);
    assert_eq!(window.value("message-text"), "");
    window.types("message-text", "read");
    assert!(!window.is_there(TAKES));
    window.types("message-text", "");
    window.key("Backspace");
    window.awaits_id(TAKES);
    window.key("Tab");
    window.until("the suggestion is in the box", |own| {
      !own.value("message-text").is_empty() && !own.is_there(TAKES)
    });
  });
}
