use lurq::app::events::{ClipboardContent, ClipboardImage};
use simpleharness::known::Attached;
use simpleharness_link::turn::Image;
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
    window.awaits("Claude Code reads this once you have answered");
    window.allows();
    window.awaits_that_it_is_gone(&second);
    window.awaits("You wrote this while I worked:");
    window.awaits("The tests go on, and I am told how they went.");
    window.awaits_the_end();
    let chat = window.text("lines");
    let at = |what: &str| chat.find(what).unwrap_or_else(|| panic!("“{what}” is not in {chat}"));
    let (asked, says) = (at(SECOND), at("You wrote this while I worked:"));
    assert_eq!(chat[asked..says].matches("Claude Code").count(), 1, "{chat}");
    assert_eq!(chat[..asked].matches("Claude Code").count(), 1, "{chat}");
    assert!(says < at("The tests go on"), "it is the same turn");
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

pub fn pixels() -> ClipboardImage {
  ClipboardImage::from_rgba(2, 1, vec![255; 8]).unwrap()
}

pub fn has_pictures(window: &mut Window, count: usize) {
  let chat = window.desk.known.shown().get_untracked();
  window.until(&format!("{count} pictures are in the box"), |_| {
    chat
      .in_box_untracked()
      .pictures
      .with_untracked(|all| all.len() == count)
  });
}

#[test]
fn whole_queue_goes_on_after_a_picture_too_many_for_a_message_that_waits() {
  let computer = Computer::with_the_project();
  let mut window = Window::open(&computer, Hands::Keys);
  window.says("command");
  window.awaits_id("approval");
  window.says_meanwhile(CHANGED);
  window.key("Up");
  window.awaits_id("message-editing");
  for count in 1..=20 {
    window.paste(ClipboardContent::image(pixels()));
    has_pictures(&mut window, count);
  }
  window.paste(ClipboardContent::image(pixels()));
  window.awaits("20 pictures at most. 1 was left out.");
  has_pictures(&mut window, 20);
  window.key("Down");
  window.awaits_that_it_is_gone("message-editing");
  waiting(&mut window, CHANGED);
  window.says_meanwhile(SECOND);
  window.denies();
  window.awaits("I got 2 messages together");
  window.awaits("The rest looks alike.");
  window.awaits("three new tests");
  window.awaits_the_end();
  let chat = window.desk.known.shown().get_untracked();
  assert!(chat.refused.get_untracked().is_none());
}

#[test]
fn whole_message_whose_change_is_refused_goes_back_as_it_was_and_holds_nothing_up() {
  let picture = |bytes: Vec<u8>| {
    Attached::from(Image {
      media_type: "image/png".into(),
      bytes: bytes.into(),
    })
  };
  let png = pixels().to_png().unwrap();
  let too_many: Vec<_> = (0..21).map(|_| picture(png.clone())).collect();
  let too_long_for_the_way = vec![picture(vec![0; 51_000_000])];
  for (pictures, why) in [
    (too_many, "chat.too_many_pictures"),
    (too_long_for_the_way, "runner.not_sent"),
  ] {
    let computer = Computer::with_the_project();
    let mut window = Window::open(&computer, Hands::Keys);
    window.says("command");
    window.awaits_id("approval");
    window.says_meanwhile(CHANGED);
    window.key("Up");
    window.awaits_id("message-editing");
    let chat = window.desk.known.shown().get_untracked();
    let count = pictures.len();
    // The box itself would leave them out.
    chat.in_box_untracked().pictures.set(pictures.into());
    window.key("Down");
    window.until("it is refused", |_| chat.refused.get_untracked().is_some());
    assert_eq!(chat.refused.get_untracked().unwrap().refusal.told.key, why);
    waiting(&mut window, CHANGED);
    assert_eq!(window.value("message-text"), CHANGED);
    has_pictures(&mut window, count);
    window.until("it is back as it was", |_| {
      chat
        .waiting
        .with_untracked(|rows| rows.len() == 1 && rows[0].pictures.is_empty())
    });
    chat.draft.is_emptied();
    window.says_meanwhile(SECOND);
    window.denies();
    window.awaits("I got 2 messages together");
    window.awaits("three new tests");
    window.awaits_the_end();
  }
}

#[test]
fn whole_message_goes_back_as_it_was_also_if_another_runner_refuses_its_change() {
  let computer = Computer::with_the_project();
  let mut window = Window::open(&computer, Hands::Keys);
  window.says("command");
  window.awaits_id("approval");
  window.paste(ClipboardContent::image(pixels()));
  has_pictures(&mut window, 1);
  window.says_meanwhile(CHANGED);
  waiting(&mut window, CHANGED);
  window.key("Up");
  window.awaits_id("message-editing");
  has_pictures(&mut window, 1);
  drop(computer.kills_the_runner());
  window.until("another runner is there", |own| {
    computer.runners_so_far() == 2 && own.desk.known.is_there()
  });

  let chat = window.desk.known.shown().get_untracked();
  let broken = Attached::from(Image {
    media_type: "image/png".into(),
    bytes: vec![0; 9].into(),
  });
  let draft = chat.in_box_untracked();
  draft.text.set(FIRST.to_owned());
  draft.pictures.set([broken].into());
  window.key("Down");
  window.until("it is refused", |_| chat.refused.get_untracked().is_some());
  let refused = chat.refused.get_untracked().unwrap().refusal;
  assert_eq!(refused.told.key, "chat.picture_not_sent");
  assert_eq!(window.value("message-text"), FIRST);
  let is_as_it_was = |_: &mut Window| {
    chat
      .waiting
      .with_untracked(|rows| rows.len() == 1 && rows[0].words == CHANGED && rows[0].pictures.len() == 1)
  };
  window.until("it is back as it was", is_as_it_was);

  drop(computer.kills_the_runner());
  window.until("a third runner is there", |own| {
    computer.runners_so_far() == 3 && own.desk.known.is_there()
  });
  window.until("it is there once", is_as_it_was);
  chat.draft.is_emptied();
  let row = waiting(&mut window, CHANGED);
  window.press(&format!("{row}-send"));
  window.awaits_that_it_is_gone(&row);
  window.awaits("The rest looks alike.");
  window.awaits_the_end();
  assert!(chat.waiting.get_untracked().is_empty());
  let lines = window.text("lines");
  assert_eq!(lines.matches(CHANGED).count(), 1, "{lines}");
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
