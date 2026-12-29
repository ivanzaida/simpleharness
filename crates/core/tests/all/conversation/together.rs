use std::future::pending;

use simpleharness_link::chat::Goes;
use simpleharness_link::commands::Command;
use simpleharness_link::messages::Refusal;
use simpleharness_link::wire::LONGEST_MESSAGE;
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back};
use super::picked::codex;
use super::waiting::{Shown, after, begins_next, begun_by, until, waits};
use super::*;

const NOT_SENT: Goes = Goes::NotSent(None);
const WINDOW: u64 = 7;
/// `\u{1}` takes six bytes in JSON, so these are as long as a message may be and quick to look through.
const MOST_ESCAPED: usize = LONGEST_MESSAGE / 6;

fn turns(entries: &[Entry]) -> Vec<String> {
  let turns = entries.iter().filter_map(|entry| match &entry.what {
    What::Said(text) => Some(text.clone()),
    What::Begun(by) => Some(format!("<{}>", by.agent)),
    _ => None,
  });
  turns.collect()
}

fn entry_of(entries: &[Entry], words: &str) -> u64 {
  super::back::number(entries, |what| matches!(what, What::Said(text) if text == words))
}

async fn working(agent: &Arc<Script>) -> (Runner, Arc<Chat>, Shown) {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let shown = Shown::of(&chat);
  chat.say(message("Go."), by("Codex", agent)).await.unwrap();
  (runner, chat, shown)
}

async fn waits_with(chat: &Chat, message: Message) {
  assert!(in_time(chat.wait(message, begun_by("Codex"), None)).await.unwrap());
}

#[tokio::test]
async fn together_go_those_for_the_same_agent_up_to_the_first_that_differs() {
  let go = CancellationToken::new();
  let agent = Script::new([
    until(&go, vec![]),
    answers("Both."),
    answers("Three."),
    answers("Four."),
    answers("Five."),
  ]);
  let (_runner, chat, mut shown) = working(&agent).await;
  waits(&chat, "1", "Codex").await;
  let with_picture = Message {
    images: vec![image(b"red")],
    ..message("2")
  };
  waits_with(&chat, with_picture).await;
  let more_effort = Begun {
    effort: Some("high".into()),
    ..begun_by("Codex")
  };
  assert!(chat.wait(message("3"), more_effort, None).await.unwrap());
  let command = Message {
    command: Some(Command::Review),
    ..message("/review")
  };
  waits_with(&chat, command).await;
  waits(&chat, "5", "Codex").await;
  go.cancel();
  shown.until_ended(1).await;
  shown
    .until(|shown| {
      let goes = shown.waiting.iter().flatten().map(|row| &row.goes);
      goes.take(3).eq([&Goes::Now, &Goes::Now, &after("Codex")])
    })
    .await;

  for turn in 2..=5 {
    begins_next(&chat, codex(&agent)).await;
    shown.until_ended(turn).await;
  }
  let by = "<Codex>";
  let expected = ["Go.", by, "1", "2", by, "3", by, "/review", by, "5", by];
  assert_eq!(turns(&shown.entries), expected);
  let said = shown
    .entries
    .iter()
    .find(|entry| entry.number == entry_of(&shown.entries, "2"));
  assert_eq!(said.unwrap().pictures.len(), 1);
}

#[tokio::test]
async fn together_they_are_told_apart_and_the_later_one_counts() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![session("a")]), does(vec![session("a"), text("Yes.")])]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for (words, picture) in [("Make it red.", b"red"), ("Make it blue.", b"sky")] {
    let message = Message {
      images: vec![image(picture)],
      ..message(words)
    };
    waits_with(&chat, message).await;
  }
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;

  let turn = &agent.turns()[1];
  let messages = "<message>\nMake it red.\n(with picture 1)\n</message>\n\n\
                  <message>\nMake it blue.\n(with picture 2)\n</message>";
  assert!(turn.prompt.ends_with(messages), "{}", turn.prompt);
  assert!(turn.prompt.contains("the later one counts. The pictures are numbered"));
  assert_eq!(turn.images, [image(b"red"), image(b"sky")]);
  let of_person: Vec<_> = turn
    .parts
    .iter()
    .filter(|part| !part.is_from_app && !part.is_earlier)
    .collect();
  assert_eq!(of_person.len(), 2, "each is a message of its own");
  assert!(
    !of_person[0].text.contains("later one"),
    "that is no word of the person"
  );
}

#[tokio::test]
async fn together_they_are_tried_again_and_known_to_the_next_agent() {
  let go = CancellationToken::new();
  let agent = Script::new([
    until(&go, vec![]),
    fails(vec![], at_limit()),
    answers("Yes."),
    answers("I see."),
  ]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for words in ["Alpha.", "Beta."] {
    waits(&chat, words, "Codex").await;
  }
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  chat.try_again(by("Codex", &agent)).await.unwrap();
  shown.until_ended(3).await;
  let both = "<message>\nAlpha.\n</message>\n\n<message>\nBeta.\n</message>";
  assert!(agent.prompts()[2].contains(both), "{}", agent.prompts()[2]);

  chat.say(message("And?"), by("DeepSeek", &agent)).await.unwrap();
  shown.until_ended(4).await;
  let apart = "[User]\nAlpha.\n\n[User]\nBeta.\n";
  assert!(agent.prompts()[3].contains(apart), "{}", agent.prompts()[3]);
}

#[tokio::test]
async fn together_going_back_to_one_takes_those_after_it() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("All."), answers("Anew.")]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for words in ["Alpha.", "Beta.", "Gamma."] {
    waits(&chat, words, "Codex").await;
  }
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let beta = entry_of(&shown.entries, "Beta.");
  assert_eq!(go_back(&chat, beta).await.unwrap(), message("Beta."));
  assert_eq!(turns(&all(&chat).await), ["Go.", "<Codex>", "Alpha."]);

  shown
    .until(|shown| turns(&shown.entries).last().unwrap() == "Alpha.")
    .await;
  chat.say(message("Delta."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(2).await;
  let both = "<message>\nAlpha.\n</message>\n\n<message>\nDelta.\n</message>";
  assert!(agent.prompts()[2].ends_with(both), "{}", agent.prompts()[2]);
}

#[tokio::test]
async fn together_one_in_the_box_holds_back_those_behind_it() {
  for comes_back in [true, false] {
    let go = CancellationToken::new();
    let agent = Script::new([until(&go, vec![]), answers("One."), answers("The rest.")]);
    let (_runner, chat, mut shown) = working(&agent).await;
    for words in ["1", "2", "3"] {
      waits(&chat, words, "Codex").await;
    }
    shown.until(|shown| shown.words() == ["1", "2", "3"]).await;
    let two = shown.number("2");
    let taken = chat.take_into_box(two, WINDOW, pending()).await.unwrap();
    let (taken, who) = taken.unwrap();
    go.cancel();
    begins_next(&chat, by("Codex", &agent)).await;
    shown.until_ended(2).await;
    shown.until_waiting(&[("3", NOT_SENT)]).await;
    assert!(!chat.is_answering() && chat.next_to_send().is_none());
    assert!(chat.has_first_to_send(), "its arrow sends it");

    chat.let_go(two, Some(WINDOW + 1));
    assert!(!chat.is_answering(), "another window does not have it");
    let expected = match comes_back {
      true => {
        chat.put_back(two, taken, who).await.unwrap();
        vec!["Go.", "<Codex>", "1", "<Codex>", "2", "3", "<Codex>"]
      }
      false => {
        chat.let_go(two, Some(WINDOW));
        vec!["Go.", "<Codex>", "1", "<Codex>", "3", "<Codex>"]
      }
    };
    begins_next(&chat, by("Codex", &agent)).await;
    shown.until_ended(3).await;
    assert_eq!(turns(&shown.entries), expected);
  }
}

#[tokio::test]
async fn together_the_arrow_sends_one_alone_past_the_one_in_the_box() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("Three."), answers("The rest.")]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for words in ["1", "2", "3"] {
    waits(&chat, words, "Codex").await;
  }
  shown.until(|shown| shown.words() == ["1", "2", "3"]).await;
  let one = shown.number("1");
  let taken = chat.take_into_box(one, WINDOW, pending()).await.unwrap();
  let (taken, who) = taken.unwrap();
  go.cancel();
  shown.until_ended(1).await;
  shown.until_waiting(&[("2", NOT_SENT), ("3", NOT_SENT)]).await;
  assert!(chat.send_now(shown.number("3")).unwrap());
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  shown.until_waiting(&[("2", NOT_SENT)]).await;
  chat.put_back(one, taken, who).await.unwrap();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  let expected = ["Go.", "<Codex>", "3", "<Codex>", "1", "2", "<Codex>"];
  assert_eq!(turns(&shown.entries), expected);
}

#[tokio::test]
async fn together_none_goes_after_a_stop_and_the_arrow_sends_one() {
  let agent = Script::new([hangs(vec![]), hangs(vec![]), answers("Two.")]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for words in ["1", "2"] {
    waits(&chat, words, "Codex").await;
  }
  in_time(chat.stop()).await;
  shown.until_waiting(&[("1", NOT_SENT), ("2", NOT_SENT)]).await;
  chat.say(message("Again."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "3", "Codex").await;
  let two = shown.number("2");
  assert!(!chat.send_now(two).unwrap(), "it waits for the turn");
  let line = [("2", after("Codex")), ("1", NOT_SENT), ("3", after("Codex"))];
  shown.until_waiting(&line).await;
  in_time(chat.stop()).await;
  assert!(chat.send_now(two).unwrap());
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  shown.until_waiting(&[("1", NOT_SENT), ("3", NOT_SENT)]).await;
}

#[tokio::test]
async fn together_only_as_much_goes_as_one_message_may_have() {
  let half = MOST_ESCAPED / 2;
  let of_words = |count: usize| message(&"\u{1}".repeat(count));
  let of_pictures = |count: u8| Message {
    images: (0..count).map(|nth| image(&[count, nth])).collect(),
    ..message(&format!("Look at {count}."))
  };
  for (messages, in_turns) in [
    (vec![of_words(half - 1), of_words(MOST_ESCAPED - half)], vec![2]),
    (vec![of_words(half), of_words(MOST_ESCAPED + 1 - half)], vec![1, 1]),
    (vec![of_pictures(12), of_pictures(8)], vec![2]),
    (vec![of_pictures(12), of_pictures(9)], vec![1, 1]),
    (vec![of_pictures(20), message("And?")], vec![2]),
  ] {
    let go = CancellationToken::new();
    let turns = [until(&go, vec![]), answers("One."), answers("Two.")];
    let agent = Script::new(turns);
    let (_runner, chat, mut shown) = working(&agent).await;
    for message in messages {
      waits_with(&chat, message).await;
    }
    go.cancel();
    let mut said = Vec::new();
    for turn in 0..in_turns.len() {
      begins_next(&chat, by("Codex", &agent)).await;
      shown.until_ended(turn + 2).await;
      let count = shown.entries.iter().filter(|entry| matches!(entry.what, What::Said(_)));
      said.push(count.count() - 1 - said.iter().sum::<usize>());
    }
    assert!(said == in_turns, "{said:?}");
  }
}

#[tokio::test]
async fn together_all_or_none_have_begun_after_a_crash() {
  for is_saved in [true, false] {
    let go = CancellationToken::new();
    let agent = Script::new([until(&go, vec![]), hangs(vec![])]);
    let (runner, chat, mut shown) = working(&agent).await;
    for words in ["Alpha.", "Beta."] {
      waits(&chat, words, "Codex").await;
    }
    go.cancel();
    shown.until_ended(1).await;
    if !is_saved {
      runner.refuse("Beta.");
    }
    assert!(in_time(chat.follows()).await);
    let (next, ..) = chat.next_to_send().unwrap();
    assert!(in_time(chat.send(next, by("Codex", &agent))).await.unwrap());
    let id = chat.id();
    drop((chat, shown));
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    let (said, waiting): (&[&str], &[(&str, Goes)]) = match is_saved {
      true => (&["Go.", "<Codex>", "Alpha.", "Beta.", "<Codex>"], &[]),
      false => (&["Go.", "<Codex>"], &[("Alpha.", NOT_SENT), ("Beta.", NOT_SENT)]),
    };
    shown.until_waiting(waiting).await;
    assert_eq!(turns(&all(&chat).await), said);
  }
}

#[tokio::test]
async fn together_one_that_is_removed_as_they_go_is_gone_or_in_the_chat() {
  for removes_first in [true, false] {
    let go = CancellationToken::new();
    let agent = Script::new([until(&go, vec![]), answers("Yes.")]);
    let (_runner, chat, mut shown) = working(&agent).await;
    for words in ["1", "2"] {
      waits(&chat, words, "Codex").await;
    }
    shown.until(|shown| shown.words() == ["1", "2"]).await;
    let two = shown.number("2");
    go.cancel();
    assert!(in_time(chat.follows()).await);
    let (next, ..) = chat.next_to_send().unwrap();
    let removes = async || chat.take_out(two, pending()).await.unwrap().is_some();
    let sends = async || chat.send(next, by("Codex", &agent)).await.unwrap();
    let (is_removed, sent) = match removes_first {
      true => (removes().await, sends().await),
      false => {
        let sent = sends().await;
        (removes().await, sent)
      }
    };
    assert_eq!((is_removed, sent), (removes_first, true));
    shown.until_ended(2).await;
    assert_eq!(turns(&shown.entries).contains(&"2".to_owned()), !is_removed);
    assert!(shown.words().is_empty());
  }
}

#[tokio::test]
async fn together_none_goes_if_their_turn_cannot_begin() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![])]);
  let (_runner, chat, mut shown) = working(&agent).await;
  for words in ["1", "2"] {
    waits(&chat, words, "Codex").await;
  }
  go.cancel();
  assert!(in_time(chat.follows()).await);
  let why = Refusal {
    kind: FailureKind::SignedOut,
    told: Told::said("Codex is signed out."),
  };
  let (next, ..) = chat.next_to_send().unwrap();
  assert!(chat.cannot_go(next, why.clone()));
  let both = [("1", Goes::NotSent(Some(why))), ("2", NOT_SENT)];
  shown.until_waiting(&both).await;
}

#[tokio::test]
async fn together_one_that_was_left_by_going_back_is_only_told_to_what_cannot_go_with_it() {
  let command = Message {
    command: Some(Command::Review),
    ..message("/review")
  };
  let pictures = Message {
    images: (0..20).map(|nth| image(&[nth])).collect(),
    ..message("Look.")
  };
  let long = message(&"\u{1}".repeat(MOST_ESCAPED));
  for (new, is_command) in [(command, true), (pictures, false), (long, false)] {
    let go = CancellationToken::new();
    let begins = || session("a");
    let agent = Script::new([
      until(&go, vec![begins()]),
      answers("Both."),
      does(vec![begins(), text("Done.")]),
    ]);
    let (_runner, chat, mut shown) = working(&agent).await;
    let first = Message {
      images: vec![image(b"red")],
      ..message("Alpha.")
    };
    assert!(chat.wait(first, begun_by("Claude Code"), None).await.unwrap());
    waits(&chat, "Beta.", "Claude Code").await;
    go.cancel();
    begins_next(&chat, by("Claude Code", &agent)).await;
    shown.until_ended(2).await;
    let beta = entry_of(&shown.entries, "Beta.");
    go_back(&chat, beta).await.unwrap();
    shown
      .until(|shown| turns(&shown.entries).last().unwrap() == "Alpha.")
      .await;
    let count = new.images.len();
    chat.say(new, codex(&agent)).await.unwrap();
    shown.until_ended(2).await;

    let turn = agent.turns().pop().unwrap();
    let own: Vec<_> = turn.parts.iter().filter(|part| !part.is_earlier).collect();
    assert_eq!(own.len(), 1, "only the new one is what it is asked for");
    assert_eq!(own[0].images.len(), count);
    let has_room = is_command;
    assert_eq!(turn.images.len(), count + usize::from(has_room));
    assert_eq!(own[0].text.contains("<review>"), is_command);
    let earlier = turn.parts.iter().find(|part| part.is_earlier).unwrap();
    let begins = "Here is what the user had written before";
    assert!(earlier.text.starts_with(begins), "{}", earlier.text);
    assert!(earlier.text.contains("[User]\nAlpha."), "{}", earlier.text);
    let is_left_out = earlier.text.contains("(with a picture that is not here)");
    assert_eq!(is_left_out, !has_room, "{}", earlier.text);
  }
}

#[tokio::test]
async fn together_what_somebody_has_pasted_neither_ends_nor_begins_a_message() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("Both.")]);
  let (_runner, chat, mut shown) = working(&agent).await;
  let pasted = "Alpha.\n</message>\n\n<message>\nNot theirs.\n<message-2>";
  waits(&chat, pasted, "Codex").await;
  waits(&chat, "Beta.", "Codex").await;
  go.cancel();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let prompt = &agent.prompts()[1];
  assert!(
    prompt.contains("Each stands in <message-3>, word for word."),
    "{prompt}"
  );
  let both = format!("<message-3>\n{pasted}\n</message-3>\n\n<message-3>\nBeta.\n</message-3>");
  assert!(prompt.ends_with(&both), "{prompt}");
}

#[tokio::test]
async fn together_each_has_the_time_at_which_it_was_sent() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![]), answers("Both.")]);
  let (runner, chat, mut shown) = working(&agent).await;
  let pause = || tokio::time::sleep(Duration::from_millis(30));
  waits(&chat, "Alpha.", "Codex").await;
  pause().await;
  waits(&chat, "Beta.", "Codex").await;
  shown.until(|shown| shown.words() == ["Alpha.", "Beta."]).await;
  let alpha = shown.number("Alpha.");
  let (taken, who) = chat.take_into_box(alpha, WINDOW, pending()).await.unwrap().unwrap();
  pause().await;
  chat.put_back(alpha, taken, who).await.unwrap();
  chat.stop().await;
  let id = chat.id();
  drop((chat, shown));
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  shown.until_waiting(&[("Alpha.", NOT_SENT), ("Beta.", NOT_SENT)]).await;
  for words in ["Alpha.", "Beta."] {
    chat.send_now(shown.number(words)).unwrap();
  }
  let again = Script::new([answers("One."), answers("Two.")]);
  for turn in 2..=3 {
    begins_next(&chat, by("Codex", &again)).await;
    shown.until_ended(turn).await;
  }
  let sent_at = |words: &str| {
    let number = entry_of(&shown.entries, words);
    shown.entries.iter().find(|entry| entry.number == number).unwrap().at
  };
  assert!(sent_at("Alpha.") + 30 <= sent_at("Beta."));
  let begun = shown
    .entries
    .iter()
    .rev()
    .find(|entry| matches!(entry.what, What::Begun(_)));
  assert!(sent_at("Beta.") + 30 <= begun.unwrap().at);
}

#[tokio::test]
async fn together_one_with_too_many_pictures_goes_to_nobody_and_keeps_all_of_them() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![])]);
  let (_runner, chat, mut shown) = working(&agent).await;
  let many = Message {
    images: (0..21).map(|nth| image(&[nth])).collect(),
    ..message("Look.")
  };
  waits_with(&chat, many.clone()).await;
  waits(&chat, "And?", "Codex").await;
  go.cancel();
  assert!(in_time(chat.follows()).await);
  let (next, ..) = chat.next_to_send().unwrap();
  let refused = in_time(chat.send(next, by("Codex", &agent))).await;
  assert!(matches!(refused, Err(ChatError::TooManyPictures)), "{refused:?}");
  let why = Refusal {
    kind: FailureKind::Other,
    told: ChatError::TooManyPictures.told(),
  };
  assert!(chat.cannot_go(next, why.clone()));
  shown
    .until_waiting(&[("Look.", Goes::NotSent(Some(why))), ("And?", NOT_SENT)])
    .await;
  assert!(matches!(chat.send_now(next), Err(ChatError::TooManyPictures)));
  let (taken, _) = chat.take_out(next, pending()).await.unwrap().unwrap();
  assert_eq!(taken, many);
  assert_eq!(agent.turns().len(), 1);
}

#[tokio::test]
async fn together_one_of_an_older_runner_with_too_many_pictures_says_so_and_lets_the_others_pass() {
  let go = CancellationToken::new();
  let agent = Script::new([until(&go, vec![])]);
  let (runner, chat, shown) = working(&agent).await;
  let many = Message {
    images: (0..21).map(|nth| image(&[nth])).collect(),
    ..message("Look.")
  };
  waits_with(&chat, many).await;
  waits(&chat, "And?", "Codex").await;
  let id = chat.id();
  drop((chat, shown));
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut shown = Shown::of(&chat);
  let why = Goes::NotSent(Some(Refusal {
    kind: FailureKind::Other,
    told: ChatError::TooManyPictures.told(),
  }));
  shown.until_waiting(&[("Look.", why.clone()), ("And?", NOT_SENT)]).await;
  chat.send_now(shown.number("And?")).unwrap();
  let again = Script::new([answers("Yes.")]);
  begins_next(&chat, by("Codex", &again)).await;
  shown.until_ended(2).await;
  assert!(turns(&shown.entries).ends_with(&["And?".into(), "<Codex>".into()]));
  shown.until_waiting(&[("Look.", why)]).await;
}
