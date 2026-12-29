use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::{Hands, with_both_hands};
use super::window::Window;

const NOT_SENT: &str = "not sent";
const FIRST: &str = "plan the timetable";
const CHANGED: &str = "read what is there";
const SECOND: &str = "edit the import";

fn waiting(window: &mut Window, words: &str) -> String {
  window.last_with_text("waiting-", words)
}

#[test]
fn whole_waiting_message_one_byte_too_long_stays_in_the_box() {
  let computer = Computer::with_the_project();
  let mut window = Window::open(&computer, Hands::Keys);
  window.says("command");
  window.awaits_id("approval");
  let chat = window.desk.known.shown().get_untracked();
  let text = "x".repeat(simpleharness_link::wire::LONGEST_MESSAGE + 1);
  // Exercise the draft and the real runner without laying out 63 MiB of text.
  chat.draft.text.set(text.clone());
  chat.send();
  window
    .backstage
    .until("the runner has answered", || !chat.sending.get_untracked());
  let refused = chat.refused.get_untracked().expect("the message was too long");
  assert_eq!(refused.refusal.told.key, "chat.message_too_long");
  assert!(refused.refusal.told.sentence.contains("too long"));
  assert!(chat.in_box_untracked().text.with_untracked(|draft| *draft == text));
  assert!(chat.waiting.get_untracked().is_empty());
  chat.draft.text.set(String::new());
  window.denies();
  window.awaits_the_end();
}

#[test]
fn whole_gives_a_message_to_the_agent_after_its_step() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("command");
    window.awaits_id("approval");
    window.says_meanwhile(SECOND);
    let second = waiting(&mut window, SECOND);
    window.awaits_in(&second, "when Claude Code is done");
    window.press(&format!("{second}-send"));
    window.awaits("Claude Code hasn’t read this yet");
    window.allows();
    window.awaits_that_it_is_gone(&second);
    window.awaits("You wrote this while I worked:");
    window.awaits("All three tests pass.");
    window.awaits_the_end();
    let chat = window.text("lines");
    let at = |what: &str| chat.find(what).unwrap_or_else(|| panic!("“{what}” is not in {chat}"));
    let (asked, says) = (at(SECOND), at("You wrote this while I worked:"));
    assert_eq!(chat[asked..says].matches("Claude Code").count(), 1, "{chat}");
    assert_eq!(chat[..asked].matches("Claude Code").count(), 1, "{chat}");
    assert!(says < at("All three tests pass."), "it is the same turn");
  });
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
    window.awaits_in(&first, "when Claude Code is done");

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

#[test]
fn whole_messages_for_the_same_agent_go_together_and_each_stays_one_of_its_own() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, hands);
    window.says("command");
    window.awaits_id("approval");
    window.says_meanwhile(CHANGED);
    window.says_meanwhile(SECOND);
    let (first, second) = (waiting(&mut window, CHANGED), waiting(&mut window, SECOND));
    window.press(&format!("{first}-change"));
    window.awaits_id("message-editing");
    window.denies();
    window.awaits_in(&second, NOT_SENT);
    window.awaits_the_end();
    window.wait(DOUBLE);
    window.key("Escape");
    window.awaits_that_it_is_gone(&second);
    window.awaits("I got 2 messages together");
    window.awaits("The rest looks alike.");
    window.awaits("three new tests");
    window.awaits_the_end();

    let chat = window.text("lines");
    let at = |what: &str| chat.find(what).unwrap_or_else(|| panic!("“{what}” is not in {chat}"));
    let (red, blue, says) = (at(CHANGED), at(SECOND), at("I got 2 messages together"));
    assert!(red < blue && blue < says, "{chat}");
    assert!(!chat[red..blue].contains("Claude Code"), "{chat}");
    assert_eq!(chat[blue..].matches("Claude Code").count(), 1, "{chat}");
    for words in [CHANGED, SECOND] {
      let message = window.last_with_text("message-", words);
      let number = message.strip_prefix("message-").unwrap();
      for button in ["edit", "copy", "back"] {
        assert!(
          window.is_there(&format!("under-{number}-{button}")),
          "{button} of {words}"
        );
      }
    }
  });
}
