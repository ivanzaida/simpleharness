use simpleharness_ios::made_up::{ALL_OFFLINE, ONE_OFFLINE, TWO_COMPUTERS};
use simpleharness_link::approval::Mode;

use crate::support::{connected, connected_with, keyboard_comes, keyboard_goes, last_sent, opens, presses};

#[test]
fn iphone_starts_a_chat_with_all_that_was_chosen() {
  let (mut screen, phone) = connected_with(TWO_COMPUTERS);
  presses(&mut screen, "new-chat");
  screen.picture_of_a_moment("iphone-new-chat");
  presses(&mut screen, "start-chat");
  assert!(screen.is_there("start-chat"), "nothing is written");

  presses(&mut screen, "new-project");
  screen.picture_of_a_moment("iphone-new-chat-project");
  presses(&mut screen, "new-project-1");
  assert!(!screen.is_there("new-computer"), "this project is on one computer only");
  presses(&mut screen, "new-project");
  presses(&mut screen, "new-project-0");
  presses(&mut screen, "new-computer");
  screen.picture_of_a_moment("iphone-new-chat-computer");
  presses(&mut screen, "new-computer-0");
  presses(&mut screen, "new-mode");
  screen.picture_of_a_moment("iphone-new-chat-mode");
  presses(&mut screen, "new-mode-0");
  presses(&mut screen, "new-agent");
  presses(&mut screen, "used-1");
  assert!(screen.shows("GPT-6.3-Astra"));

  screen.begins_to_write_in("first-message");
  keyboard_comes(&mut screen);
  screen.write("Let people find a stop while they type, also for the harbours.");
  screen.settle();
  assert!(screen.is_there("choices"), "the choices are one row while one writes");
  screen.picture_of_a_moment("iphone-new-chat-writing");
  presses(&mut screen, "choices");
  keyboard_goes(&mut screen);
  assert!(screen.is_there("new-project"));

  presses(&mut screen, "start-chat");
  assert!(screen.shows("Search that finds a stop while you type"));
  let live = phone.live("stop-search");
  assert_eq!(live.choice.get_untracked().agent, "codex");
  assert_eq!(live.mode.get_untracked(), Mode::Read);
  assert!(live.waiting.get_untracked().is_empty());
  assert_eq!(
    last_sent(&phone, "stop-search"),
    "Let people find a stop while they type, also for the harbours."
  );
  presses(&mut screen, "start");
  presses(&mut screen, "back");
  assert!(screen.is_there("chat-stop-search"));
}

#[test]
fn iphone_begins_no_chat_on_a_computer_that_is_offline() {
  let (mut screen, _) = connected_with(ONE_OFFLINE);
  presses(&mut screen, "new-chat");
  assert!(screen.shows("Mini PC is offline, so no chat can begin there."));
  screen.picture_of_a_moment("iphone-new-chat-offline");
  screen.begins_to_write_in("first-message");
  screen.write("Go on.");
  presses(&mut screen, "start-chat");
  assert!(screen.is_there("start-chat"));
  presses(&mut screen, "use-other");
  assert!(!screen.is_there("new-offline"));
  presses(&mut screen, "start-chat");
  assert!(!screen.is_there("start-chat"));

  let (mut screen, _) = connected_with(ALL_OFFLINE);
  presses(&mut screen, "new-chat");
  assert!(screen.is_there("new-offline") && !screen.is_there("use-other"));
}

#[test]
fn iphone_chooses_agent_and_model() {
  let (mut screen, phone) = opens("search-in-header");
  let choice = &phone.live("search-in-header").choice;
  screen.begins_to_write_in("message");
  screen.settle();
  presses(&mut screen, "agent-choice");
  screen.picture_of_a_moment("iphone-agents");
  presses(&mut screen, "agent-codex");
  screen.picture_of_a_moment("iphone-agent");
  presses(&mut screen, "account");
  presses(&mut screen, "account-1");
  assert!(screen.shows("Reached its limit, back at 16:00."));
  presses(&mut screen, "model-0");
  assert!(screen.is_there("model-0"), "it can take none of them now");
  presses(&mut screen, "account");
  presses(&mut screen, "account-2");
  assert!(screen.shows("Signed out."));
  assert!(!screen.is_there("model-0"));
  presses(&mut screen, "account");
  presses(&mut screen, "account-0");
  presses(&mut screen, "more-models");
  presses(&mut screen, "effort");
  screen.picture_of_a_moment("iphone-agent-effort");
  presses(&mut screen, "effort-3");
  presses(&mut screen, "model-1");
  let now = choice.get_untracked();
  assert_eq!(
    (&*now.agent, &*now.model, now.effort.as_deref()),
    ("codex", "GPT-6.2-Astra", Some("High"))
  );
}

#[test]
fn iphone_finds_a_model_or_takes_its_name() {
  let (mut screen, phone) = opens("search-in-header");
  let choice = &phone.live("search-in-header").choice;
  screen.begins_to_write_in("message");
  screen.settle();
  presses(&mut screen, "agent-choice");
  screen.begins_to_write_in("search-models");
  keyboard_comes(&mut screen);
  screen.write("sonnet");
  screen.settle();
  assert!(screen.shows("sonnet, as typed"));
  screen.picture_of_a_moment("iphone-agent-search");
  presses(&mut screen, "found-claude-Client-Sonnet 5.6");
  let now = choice.get_untracked();
  assert_eq!((&*now.account, &*now.model), ("Client", "Sonnet 5.6"));

  screen.begins_to_write_in("message");
  presses(&mut screen, "agent-choice");
  keyboard_goes(&mut screen);
  presses(&mut screen, "agent-ollama");
  presses(&mut screen, "take-model");
  screen.begins_to_write_in("model-name");
  screen.write("qwen4:32b");
  screen.settle();
  screen.picture_of_a_moment("iphone-agent-by-name");
  presses(&mut screen, "take-model");
  assert_eq!(choice.get_untracked().model, "qwen4:32b");
}

#[test]
fn iphone_keeps_a_new_chat_that_was_put_away() {
  let (mut screen, _) = connected();
  presses(&mut screen, "new-chat");
  screen.begins_to_write_in("first-message");
  screen.write("Half a thought");
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "new-chat");
  assert_eq!(screen.value("first-message"), "Half a thought");
}
