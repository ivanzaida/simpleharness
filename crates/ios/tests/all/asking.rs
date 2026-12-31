use simpleharness_ios::made_up::Entry;
use simpleharness_link::approval::Mode;

use crate::support::{connected, keyboard_comes, keyboard_goes, last_sent, opens, presses, rests};

#[test]
fn iphone_asks_for_the_next_thing_when_one_is_allowed() {
  let (mut screen, _) = opens("winter-timetable");
  assert!(screen.shows("Run a Command?"));
  screen.picture_of_a_moment("iphone-command");
  presses(&mut screen, "allow-once");
  assert!(screen.shows("Change a File?"));
  screen.picture_of_a_moment("iphone-change");
  presses(&mut screen, "deny");
  assert!(!screen.is_there("deny"));
  presses(&mut screen, "back");
  assert!(screen.shows("Brings in the winter timetable"));
}

#[test]
fn iphone_leads_back_to_what_was_only_put_away() {
  let (mut screen, phone) = opens("winter-timetable");
  presses(&mut screen, "sheet-close");
  assert!(!screen.is_there("allow-once"));
  assert!(screen.shows("Codex wants to run a command"));
  assert!(screen.shows("Codex waits for your answer"));
  screen.picture_of_a_moment("iphone-put-away");
  presses(&mut screen, "review");
  assert!(screen.is_there("allow-once"));
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "stop");
  assert!(!screen.is_there("waits"));
  assert!(screen.shows("You stopped Codex here."));
  assert!(!phone.live("winter-timetable").works.get_untracked());
}

#[test]
fn iphone_asks_one_question_after_the_other() {
  let (mut screen, phone) = opens("speed-up-search");
  assert!(screen.shows("Claude Asks, 1 of 3"));
  assert!(!screen.is_there("question-back"));
  presses(&mut screen, "answer");
  assert!(screen.shows("Claude Asks, 1 of 3"), "nothing is chosen");
  presses(&mut screen, "choice-0");
  presses(&mut screen, "choice-1");
  screen.picture_of_a_moment("iphone-question");
  presses(&mut screen, "answer");

  assert!(screen.shows("Choose all that fit."));
  presses(&mut screen, "choice-1");
  presses(&mut screen, "choice-0");
  let own = screen.ids("choice-").len() - 1;
  presses(&mut screen, &format!("choice-{own}"));
  keyboard_comes(&mut screen);
  assert_eq!(screen.focus().as_deref(), Some("own-words"));
  screen.write("An empty field, and one that has only spaces in it");
  screen.settle();
  screen.picture_of_a_moment("iphone-own-words");
  presses(&mut screen, "own-done");
  keyboard_goes(&mut screen);
  assert!(screen.shows("An empty field, and one that has only spaces in it"));
  screen.picture_of_a_moment("iphone-question-several");
  presses(&mut screen, "answer");

  assert!(screen.shows("Claude Asks, 3 of 3"));
  presses(&mut screen, "question-back");
  assert!(screen.shows("Claude Asks, 2 of 3"));
  presses(&mut screen, "answer");
  presses(&mut screen, "skip");
  assert!(!screen.is_there("skip"));

  let talk = phone.live("speed-up-search").talk.get_untracked();
  let answers = talk.iter().find_map(|entry| match entry {
    Entry::Answers { answers } => Some(answers.clone()),
    _ => None,
  });
  let said: Vec<_> = answers.unwrap().into_iter().map(|answer| answer.said).collect();
  assert_eq!(said[0].as_deref(), Some("Stops and routes"));
  assert_eq!(
    said[1].as_deref(),
    Some("Names with a hyphen. Names with accents. An empty field, and one that has only spaces in it.")
  );
  assert_eq!(said[2], None);
  screen.picture_of_a_moment("iphone-answers");
  presses(&mut screen, "back");
  assert!(screen.shows("Changes the search"));
}

#[test]
fn iphone_sends_a_plan_back_with_what_should_be_different() {
  let (mut screen, phone) = connected();
  presses(&mut screen, "new-chat");
  screen.begins_to_write_in("first-message");
  screen.write("Also for the harbours.");
  presses(&mut screen, "start-chat");
  assert!(screen.shows("Search that finds a stop while you type"));
  screen.picture_of_a_moment("iphone-plan");
  screen.begins_to_write_in("different");
  keyboard_comes(&mut screen);
  screen.write("Leave out the accents, nobody types them.");
  screen.settle();
  assert!(!screen.is_there("start"));
  screen.picture_of_a_moment("iphone-plan-different");
  presses(&mut screen, "send-back");
  rests(&mut screen);
  assert_eq!(
    last_sent(&phone, "stop-search"),
    "Leave out the accents, nobody types them."
  );
}

#[test]
fn iphone_starts_a_plan_that_asks_before_each_edit() {
  let (mut screen, phone) = connected();
  phone.live("stop-search").is_listed.set(true);
  screen.settle();
  presses(&mut screen, "chat-stop-search");
  presses(&mut screen, "edits");
  screen.picture_of_a_moment("iphone-plan-edits");
  presses(&mut screen, "edits-1");
  assert!(screen.shows("Ask Before Each"));
  presses(&mut screen, "start");
  assert!(!screen.is_there("start"));
  assert_eq!(phone.live("stop-search").mode.get_untracked(), Mode::Read);
}
