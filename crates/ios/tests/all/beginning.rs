use simpleharness_link::approval::Mode;
use simpleharness_link::phone::{Ask, Message, With};

use crate::support::computer::SEARCH_IN_HEADER;
use crate::support::{App, MINI, STUDIO, connected, connected_to_two, opens};

fn with(account: &str, model: &str, effort: Option<&str>) -> With {
  With {
    account: account.into(),
    model: Some(model.into()),
    effort: effort.map(Into::into),
  }
}

#[track_caller]
fn begun(app: &App, computer: &str) -> (String, Mode, Message, With) {
  let asked = app.relay.computer(computer).asked();
  let [
    Ask::Begin {
      project,
      mode,
      message,
      with,
    },
  ] = &asked[..]
  else {
    panic!("{asked:?}");
  };
  (project.clone(), *mode, message.clone(), with.clone())
}

#[test]
fn iphone_starts_a_chat_with_all_that_was_chosen() {
  let mut app = connected_to_two();
  app.presses("new-chat");
  app.picture_of_a_moment("iphone-new-chat");
  app.presses("start-chat");
  assert!(app.is_there("start-chat"), "nothing is written");

  app.presses("new-project");
  app.picture_of_a_moment("iphone-new-chat-project");
  app.presses("new-project-1");
  assert!(!app.is_there("new-computer"), "this project is on one computer only");
  app.presses("new-project");
  app.presses("new-project-0");
  app.presses("new-computer");
  app.picture_of_a_moment("iphone-new-chat-computer");
  app.presses("new-computer-0");
  app.presses("new-mode");
  app.picture_of_a_moment("iphone-new-chat-mode");
  app.presses("new-mode-0");
  app.presses("new-agent");
  app.presses("used-1");
  assert!(app.shows("GPT-6.3-Astra"));

  app.begins_to_write_in("first-message");
  app.keyboard_comes();
  app.write("Let people find a stop while they type.");
  app.settle();
  assert!(app.is_there("choices"), "the choices are one row while one writes");
  app.picture_of_a_moment("iphone-new-chat-writing");
  app.presses("choices");
  app.keyboard_goes();
  assert!(app.is_there("new-project"));

  app.presses("start-chat");
  app.awaits_id("message");
  assert!(app.shows("Let people find a stop while they type."));
  let (project, mode, message, chosen) = begun(&app, STUDIO);
  assert_eq!((&*project, mode), ("ferry-times", Mode::Read));
  assert_eq!(message.text, "Let people find a stop while they type.");
  assert_eq!(chosen, with("codex-work", "gpt-6.3-astra", Some("medium")));
  app.presses("back");
  assert!(app.shows("Let people find a stop while t"));
}

#[test]
fn iphone_keeps_the_words_of_a_chat_that_could_not_begin() {
  let mut app = connected();
  app.presses("new-chat");
  app.writes("first-message", "Go on.");
  app.studio().refuses(Some("The disk is full."));
  app.presses("start-chat");
  assert!(app.shows("The disk is full."));
  assert_eq!(app.value("first-message"), "Go on.");
  app.studio().refuses(None);
  app.presses("start-chat");
  app.awaits_id("message");
}

#[test]
fn iphone_begins_no_chat_on_a_computer_that_is_offline() {
  let mut app = connected_to_two();
  app.presses("new-chat");
  app.writes("first-message", "Go on.");
  app.relay.has(MINI, false);
  app.rests();
  assert!(app.shows("Mini PC is offline, so no chat can begin there."));
  app.picture_of_a_moment("iphone-new-chat-offline");
  app.presses("start-chat");
  assert!(app.is_there("start-chat"));
  app.presses("use-other");
  assert!(!app.is_there("new-offline"));
  app.presses("start-chat");
  app.awaits_id("message");
  assert_eq!(begun(&app, STUDIO).2.text, "Go on.");
  app.presses("back");

  app.relay.has(STUDIO, false);
  app.rests();
  app.presses("new-chat");
  assert!(app.is_there("new-offline") && !app.is_there("use-other"));
}

#[test]
fn iphone_chooses_agent_and_model() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.begins_to_write_in("message");
  app.write("Go on.");
  app.settle();
  app.presses("agent-choice");
  app.picture_of_a_moment("iphone-agents");
  app.presses("agent-Codex");
  app.picture_of_a_moment("iphone-agent");
  app.presses("account");
  app.presses("account-1");
  assert!(app.shows("Reached its limit, back at 16:00."));
  app.presses("model-0");
  assert!(app.is_there("model-0"), "it can take none of them now");
  app.presses("account");
  app.presses("account-2");
  assert!(app.shows("Signed out."));
  assert!(!app.is_there("model-0"));
  app.presses("account");
  app.presses("account-0");
  app.presses("more-models");
  app.presses("effort");
  app.picture_of_a_moment("iphone-agent-effort");
  app.presses("effort-3");
  app.presses("model-1");
  app.presses("send");
  let say = Ask::Say {
    chat: SEARCH_IN_HEADER,
    message: Message {
      text: "Go on.".into(),
      pictures: Vec::new(),
    },
    with: with("codex-work", "gpt-6.2-astra", Some("high")),
  };
  assert_eq!(app.studio().asked(), [say]);
}

#[test]
fn iphone_finds_a_model_or_takes_its_name() {
  let mut app = opens(SEARCH_IN_HEADER);
  let live = app.connection.phone.get_untracked().unwrap().computers.get_untracked()[0].live(SEARCH_IN_HEADER);
  app.begins_to_write_in("message");
  app.settle();
  app.presses("agent-choice");
  app.begins_to_write_in("search-models");
  app.keyboard_comes();
  app.write("sonnet");
  app.settle();
  assert!(app.shows("sonnet, as typed"));
  app.picture_of_a_moment("iphone-agent-search");
  app.presses("found-claude-client-sonnet-5.6");
  assert_eq!(
    live.choice.get_untracked(),
    Some(with("claude-client", "sonnet-5.6", None))
  );

  app.begins_to_write_in("message");
  app.presses("agent-choice");
  app.keyboard_goes();
  app.presses("agent-Ollama in the studio");
  app.presses("take-model");
  app.writes("model-name", "qwen4:32b");
  app.picture_of_a_moment("iphone-agent-by-name");
  app.presses("take-model");
  assert_eq!(
    live.choice.get_untracked(),
    Some(with("ollama-ollama", "qwen4:32b", None))
  );
}

#[test]
fn iphone_keeps_a_new_chat_that_was_put_away() {
  let mut app = connected();
  app.presses("new-chat");
  app.writes("first-message", "Half a thought");
  app.presses("sheet-close");
  app.presses("new-chat");
  assert_eq!(app.value("first-message"), "Half a thought");
}
