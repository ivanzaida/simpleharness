use std::future::{pending, poll_fn};
use std::pin::pin;
use std::task::Poll;

use futures_util::poll;
use simpleharness_core::agent::Meanwhile;
use simpleharness_link::chat::Goes;
use simpleharness_link::commands::Command;
use simpleharness_link::messages::Until;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::back::{all, answers, go_back, number, pictures, said};
use super::waiting::{Shown, after, begins_next, begun_by, waits};
use super::*;

const NOT_SENT: Goes = Goes::NotSent(None);

/// When it is dropped, the turn is done.
pub(super) struct Played {
  steps: mpsc::Receiver<Steps>,
  now: Option<Steps>,
}

impl Played {
  pub fn new() -> (Part, Self) {
    let (played, steps) = mpsc::channel(1);
    let over = part(async move |steps: Steps| {
      played.send(steps).await.ok().unwrap();
      played.closed().await;
      Ok(())
    });
    (over, Self { steps, now: None })
  }

  pub async fn sends(&mut self, all: Vec<Step>) {
    for step in all {
      self.steps().await.send(step).await;
    }
  }

  async fn steps(&mut self) -> &Steps {
    if self.now.is_none() {
      self.now = in_time(self.steps.recv()).await;
    }
    self.now.as_ref().unwrap()
  }

  pub async fn looks(&mut self) -> Vec<Meanwhile> {
    in_time(self.steps().await.mail().waiting()).await
  }

  pub async fn has(&mut self, message: &Meanwhile) {
    self.steps().await.took(message.number).await;
  }

  pub async fn takes(&mut self) -> Vec<Meanwhile> {
    let all = self.looks().await;
    for message in &all {
      self.has(message).await;
    }
    all
  }
}

fn words(all: &[Meanwhile]) -> Vec<&str> {
  all.iter().map(|message| &*message.text).collect()
}

pub(super) fn read(id: &str) -> Vec<Step> {
  vec![call(id, "read_file", "a.rs"), result(id, ToolAnswer::ok("a"))]
}

fn with_picture(words: &str, bytes: &[u8]) -> Message {
  Message {
    text: words.into(),
    images: vec![image(bytes)],
    command: None,
  }
}

pub(super) async fn steers(chat: &Chat, words: &str, agent: &str) {
  assert!(
    chat
      .wait_for_turn(message(words), begun_by(agent), None, true)
      .await
      .unwrap()
  );
}

fn meanwhile(words: &str) -> What {
  What::SaidMeanwhile(words.into())
}

#[tokio::test]
async fn conversation_message_with_a_command_never_comes_into_the_middle_of_a_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (codex, mut plays) = Played::new();
  let agent = Script::taking([codex]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let review = || Message {
    command: Some(Command::Review),
    ..message("/review")
  };
  steers(&chat, "1", "Codex").await;
  assert!(
    chat
      .wait_for_turn(review(), begun_by("Codex"), None, true)
      .await
      .unwrap()
  );
  waits(&chat, "2", "Codex").await;
  let rows = [("1", Goes::Unread), ("/review", after("Codex")), ("2", after("Codex"))];
  shown.until_waiting(&rows).await;
  plays.sends(read("a")).await;
  assert_eq!(
    words(&plays.takes().await),
    ["1"],
    "what stands behind it does not overtake it"
  );
  shown.until_waiting(&rows[1..]).await;

  // Sent now, it is still for the next turn, and one without a command goes into this one again.
  waits(&chat, "3", "Codex").await;
  shown.until(|shown| shown.words() == ["/review", "2", "3"]).await;
  chat.send_now(shown.number("3")).unwrap();
  shown
    .until_waiting(&[("3", Goes::Unread), rows[1].clone(), rows[2].clone()])
    .await;
  let (message, by) = in_time(chat.take_out(shown.number("/review"), pending()))
    .await
    .unwrap()
    .unwrap();
  assert_eq!(message, review());
  chat.put_back(shown.number("3") - 2, message, by).await.unwrap();
  drop(plays);
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn conversation_message_reaches_the_agent_after_its_step() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (codex, mut plays) = Played::new();
  let agent = Script::taking([codex, answers("Two."), answers("Three.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  assert!(plays.looks().await.is_empty());
  let first = with_picture("1", b"red");
  assert!(chat.wait_for_turn(first, begun_by("Codex"), None, true).await.unwrap());
  steers(&chat, "2", "Codex").await;
  steers(&chat, "3", "Claude Code").await;
  waits(&chat, "4", "Codex").await;
  let rows = [
    ("1", Goes::Unread),
    ("2", Goes::Unread),
    ("3", after("Codex")),
    ("4", after("Claude Code")),
  ];
  shown.until_waiting(&rows).await;

  plays
    .sends([vec![session("a"), text("I read.")], read("a")].concat())
    .await;
  let got = plays.takes().await;
  assert_eq!(words(&got), ["1", "2"]);
  assert_eq!(got[0].images, [image(b"red")]);
  plays.sends(vec![text("Both.")]).await;
  shown.until_waiting(&rows[2..]).await;
  assert!(plays.looks().await.is_empty());
  drop(plays);
  shown.until_ended(1).await;
  let expected = [
    vec![What::Said("Go.".into()), begun("Codex"), What::Step(session("a"))],
    vec![What::Step(text("I read."))],
    read("a").into_iter().map(What::Step).collect(),
    vec![meanwhile("1"), meanwhile("2")],
    vec![What::Step(text("Both.")), What::Ended(Ended::Done)],
  ];
  assert_eq!(story(&shown.entries), expected.concat());
  let of_first = shown.entries.iter().find(|entry| entry.what == meanwhile("1"));
  assert_eq!(of_first.unwrap().pictures.len(), 1);
  assert_eq!(pictures(&runner), [b"red"]);

  begins_next(&chat, by("Claude Code", &agent)).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  shown.until_waiting(&[]).await;
  // One that joins later reads it there, and its picture comes with it.
  let joined = &agent.turns()[1];
  let retold = "[Codex]\nI read.\n- read_file: a.rs\n\n[User]\n1\n(with picture 1)\n2\n\n[Codex]\nBoth.\n";
  assert!(joined.prompt.contains(retold), "{}", joined.prompt);
  assert_eq!(joined.images, [image(b"red")]);
  // The one that got it has it.
  assert!(!agent.prompts()[2].contains("[User]\n1"), "{}", agent.prompts()[2]);
}

#[tokio::test]
async fn conversation_message_that_was_given_belongs_to_the_agent_until_its_turn_is_over() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first, answers("Two.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["1", "2"] {
    steers(&chat, words, "Codex").await;
  }
  let rows = |all: &[&'static str]| -> Vec<_> { all.iter().map(|words| (*words, Goes::Unread)).collect() };
  shown.until_waiting(&rows(&["1", "2"])).await;
  plays.sends(vec![session("a"), text("I work.")]).await;
  let given = plays.looks().await;
  assert_eq!(words(&given), ["1", "2"]);
  // Whoever wants one back hears it only when it is sure who has it.
  let numbers = ["1", "2"].map(|words| shown.number(words));
  let mut first = pin!(chat.take_out(numbers[0], pending()));
  let mut second = pin!(chat.take_out(numbers[1], pending()));
  assert!(poll!(&mut first).is_pending() && poll!(&mut second).is_pending());
  let gone = CancellationToken::new();
  let mut of_nobody = pin!(chat.take_out(numbers[1], gone.cancelled()));
  assert!(poll!(&mut of_nobody).is_pending());
  gone.cancel();
  assert_eq!(in_time(of_nobody).await.unwrap(), None);
  assert!(!chat.send_now(numbers[1]).unwrap());
  steers(&chat, "3", "Codex").await;
  assert!(!chat.send_now(numbers[1]).unwrap());
  shown.until_waiting(&rows(&["1", "2", "3"])).await;
  assert_eq!(words(&plays.looks().await), ["3"]);
  plays.has(&given[0]).await;
  plays.has(&given[0]).await;
  shown.until_waiting(&rows(&["2", "3"])).await;
  assert_eq!(in_time(first).await.unwrap(), None);

  // The turn ends before it says that it has the others. So it has not: one goes back, and the other goes now.
  drop(plays);
  assert_eq!(in_time(second).await.unwrap(), Some((message("2"), begun_by("Codex"))));
  shown.until_waiting(&[("3", Goes::Unread)]).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  assert_eq!(agent.prompts(), ["Go.", "3"]);
}

/// The agent then begins anew, and nobody has the message any more.
#[tokio::test]
async fn conversation_message_is_given_again_when_the_agent_has_lost_its_conversation() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let gives_up = part(async move |steps: Steps| {
    drop(first(steps).await);
    Err(AgentError::SessionLost { agent: "Codex".into() })
  });
  let (anew, mut plays_anew) = Played::new();
  let agent = Script::taking([does(vec![session("a"), text("Yes.")]), gives_up, anew]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  chat.say(message("And b."), by("Codex", &agent)).await.unwrap();
  steers(&chat, "1", "Codex").await;
  assert_eq!(words(&plays.looks().await), ["1"]);
  drop(plays);
  plays_anew.sends([vec![session("b")], read("b")].concat()).await;
  assert_eq!(words(&plays_anew.takes().await), ["1"]);
  drop(plays_anew);
  shown.until_ended(2).await;
  shown.until_waiting(&[]).await;
  let story = story(&shown.entries);
  assert_eq!(
    story.iter().filter(|what| **what == meanwhile("1")).count(),
    1,
    "{story:?}"
  );
}

#[tokio::test]
async fn conversation_message_stays_where_it_waits_if_whoever_takes_it_out_is_gone() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::taking([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["1", "2"] {
    steers(&chat, words, "Codex").await;
  }
  let both = [("1", Goes::Unread), ("2", Goes::Unread)];
  shown.until_waiting(&both).await;
  let mut looks = 0;
  let goes_meanwhile = poll_fn(|_| {
    looks += 1;
    if looks > 1 { Poll::Ready(()) } else { Poll::Pending }
  });
  let first = shown.number("1");
  assert_eq!(in_time(chat.take_out(first, goes_meanwhile)).await.unwrap(), None);
  let mut shown = Shown::of(&chat);
  shown.until_waiting(&both).await;
  assert_eq!(shown.number("1"), first);
}

#[tokio::test]
async fn conversation_message_goes_to_the_agent_or_back_to_the_person() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (part, mut plays) = Played::new();
  let agent = Script::taking([part]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  plays.steps().await;
  for round in 0..40 {
    let words = format!("message {round}");
    steers(&chat, &words, "Codex").await;
    let mut shown = Shown::of(&chat);
    shown.until(|shown| shown.words() == [&*words]).await;
    let number = shown.number(&words);
    let (got, taken_out) = match round % 2 {
      0 => tokio::join!(plays.takes(), in_time(chat.take_out(number, pending()))),
      _ => {
        let (taken_out, got) = tokio::join!(in_time(chat.take_out(number, pending())), plays.takes());
        (got, taken_out)
      }
    };
    assert_ne!(got.len() == 1, taken_out.unwrap().is_some(), "{words}");
    shown.until_waiting(&[]).await;
  }
}

#[tokio::test]
async fn conversation_message_that_the_agent_has_when_it_is_stopped_is_said() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first, answers("Yes.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["1", "2"] {
    steers(&chat, words, "Codex").await;
  }
  plays.sends([vec![session("a")], read("a")].concat()).await;
  let given = plays.looks().await;
  plays.has(&given[0]).await;
  in_time(chat.stop()).await;
  shown.until_waiting(&[("2", NOT_SENT)]).await;
  let expected = [
    vec![What::Said("Go.".into()), begun("Codex"), What::Step(session("a"))],
    read("a").into_iter().map(What::Step).collect(),
    vec![meanwhile("1"), What::Ended(Ended::Stopped)],
  ];
  assert_eq!(story(&shown.entries), expected.concat());
  assert_eq!(
    in_time(chat.take_out(given[1].number, pending())).await.unwrap(),
    Some((message("2"), begun_by("Codex")))
  );
  chat.try_again(by("Codex", &agent)).await.unwrap();
  shown.until_ended(2).await;
  assert_eq!(
    agent.prompts()[1],
    "Your last answer was cut off before it was finished. Here is the last of it, with what the user has written to you \
     meanwhile, in case it is missing in your own conversation.\n\n<cut-off>\n[User]\n1\n</cut-off>\n\nGo on where you \
     stopped."
  );
}

/// Whether the agent got it can then be known to nobody.
#[tokio::test]
async fn conversation_message_that_was_given_when_the_runner_ended_is_told_again() {
  for has_it in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let (first, mut plays) = Played::new();
    let agent = Script::taking([first, answers("Yes."), answers("No.")]);
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    assert!(
      chat
        .wait_for_turn(with_picture("1", b"red"), begun_by("Codex"), None, true)
        .await
        .unwrap()
    );
    steers(&chat, "2", "Claude Code").await;
    plays
      .sends([vec![session("a"), text("I read.")], read("a")].concat())
      .await;
    let given = plays.looks().await;
    if has_it {
      plays.has(&given[0]).await;
      runner.has_saved("said_meanwhile").await;
    } else {
      runner.has_saved("tool_result").await;
    }
    let id = chat.id();
    drop(chat);
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_waiting(&[("2", NOT_SENT)]).await;
    let expected = [
      vec![What::Said("Go.".into()), begun("Codex"), What::Step(session("a"))],
      vec![What::Step(text("I read."))],
      read("a").into_iter().map(What::Step).collect(),
      vec![meanwhile("1"), What::Ended(Ended::Interrupted)],
    ];
    assert_eq!(story(&shown.entries), expected.concat(), "{has_it}");
    assert_eq!(pictures(&runner), [b"red"]);

    chat.try_again(by("Codex", &agent)).await.unwrap();
    shown.until_ended(2).await;
    let told = agent.turns().pop().unwrap();
    assert_eq!(
      told.prompt,
      "Your last answer was cut off before it was finished. Here is the last of it, with what the user has written to \
       you meanwhile, in case it is missing in your own conversation. The pictures are numbered in the order in which \
       you get them with this.\n\n<cut-off>\n[User]\n1\n(with picture 1)\n</cut-off>\n\nGo on where you stopped."
    );
    assert_eq!(told.images, [image(b"red")]);
    // Now it has it for sure.
    chat.say(message("And?"), by("Codex", &agent)).await.unwrap();
    shown.until_ended(3).await;
    assert_eq!(agent.prompts().pop().unwrap(), "And?");
  }
}

/// Such an agent has a message only once it has begun the next one of its own.
#[tokio::test]
async fn conversation_message_is_told_again_to_an_agent_that_may_have_lost_it() {
  for goes_on in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let (first, mut plays) = Played::new();
    let agent = Script::with([first, answers("Yes.")], true, true);
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    steers(&chat, "Also b.", "Codex").await;
    let begins = vec![session("a"), Step::Context(1)];
    plays.sends([begins, read("a")].concat()).await;
    plays.takes().await;
    if goes_on {
      plays.sends(vec![Step::Context(2), text("I read b.")]).await;
    }
    in_time(chat.stop()).await;
    chat.say(message("Go on."), by("Codex", &agent)).await.unwrap();
    shown.until_ended(2).await;
    let told = agent.prompts().pop().unwrap();
    let cut_off = match goes_on {
      false => "<cut-off>\n[Codex]\n- read_file: a.rs\n\n[User]\nAlso b.\n</cut-off>",
      true => "<cut-off>\n[Codex]\nI read b.\n</cut-off>",
    };
    assert!(told.contains(cut_off), "{told}");
    assert!(
      told.ends_with("This is the user's new message to you:\n\nGo on."),
      "{told}"
    );
  }
}

#[tokio::test]
async fn conversation_goes_back_only_around_a_message_within_a_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first, answers("Two."), answers("Anew.")]);
  chat.say(message("One?"), by("Codex", &agent)).await.unwrap();
  steers(&chat, "Meanwhile", "Codex").await;
  plays.sends(read("a")).await;
  plays.takes().await;
  drop(plays);
  let mut window = Window::new(chat.clone(), 0);
  window.see().await;
  let two = window.ask("Two?", by("Codex", &agent)).await;
  runner.is_quiet().await;
  let entries = all(&chat).await;
  let middle = number(&entries, |what| *what == meanwhile("Meanwhile"));

  let sentence = "An agent got this message in the middle of its answer, and that cannot be taken apart. Take the \
                  message that the answer is for, or one behind it.";
  let instead = chat.say_instead(middle, message("Else"), by("Codex", &agent), None, |_| ());
  let copy = runner.chats.begin_from(chat.id(), Until::BeforeMessage(middle));
  for refused in [
    go_back(&chat, middle).await.map(drop),
    in_time(instead).await,
    copy.await.map(drop),
  ] {
    assert_eq!(refused.unwrap_err().told().whole().sentence, sentence);
  }
  assert_eq!(all(&chat).await, entries);

  let copy = runner
    .chats
    .begin_from(chat.id(), Until::ThroughReply(middle))
    .await
    .unwrap();
  let copied = all(&runner.chats.chat(copy.chat.id).await.unwrap()).await;
  let copied = story(&copied);
  assert!(copied.contains(&meanwhile("Meanwhile")) && !copied.contains(&What::Said("Two?".into())));

  go_back(&chat, said(&two)).await.unwrap();
  assert!(all(&chat).await.iter().any(|entry| entry.number == middle));
  let brought = go_back(&chat, said(&entries)).await.unwrap();
  assert_eq!(brought.text, "One?");
  assert!(all(&chat).await.is_empty());
}

#[tokio::test]
async fn conversation_steering_precedes_the_queue_even_if_the_step_was_the_last() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first, answers("Yes."), answers("Done.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Queued", "Codex").await;
  waits(&chat, "Promote", "Codex").await;
  steers(&chat, "First", "Codex").await;
  shown.until(|s| s.words() == ["First", "Queued", "Promote"]).await;
  chat.send_now(shown.number("Promote")).unwrap();
  let rows = [
    ("First", Goes::Unread),
    ("Promote", Goes::Unread),
    ("Queued", after("Codex")),
  ];
  shown.until_waiting(&rows).await;
  let number = shown.number("First");
  chat.send_now(number).unwrap();
  let (taken, who) = chat.take_out(number, pending()).await.unwrap().unwrap();
  shown.until_waiting(&rows[1..]).await;
  chat.put_back(number, taken, who).await.unwrap();
  shown.until_waiting(&rows).await;
  let given = plays.looks().await;
  assert_eq!(words(&given), ["First", "Promote"]);
  plays.has(&given[0]).await;
  drop(plays);
  shown.until_ended(1).await;
  shown.until_waiting(&rows[1..]).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(3).await;
  let prompts = agent.prompts();
  assert_eq!(prompts.len(), 3);
  assert!(prompts[1].ends_with("Promote") && !prompts[1].contains("Queued"));
  assert!(prompts[2].ends_with("Queued"));
}

#[tokio::test]
async fn conversation_presses_steer_with_one_after_the_other_that_the_agent_can_take() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (codex, mut plays) = Played::new();
  let agent = Script::taking([codex]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Other", "Claude Code").await;
  let review = Message {
    command: Some(Command::Review),
    ..message("/review")
  };
  assert!(chat.wait(review, begun_by("Codex"), None).await.unwrap());
  for words in ["1", "2", "3"] {
    waits(&chat, words, "Codex").await;
  }
  shown.until(|shown| shown.words().len() == 5).await;
  let third = shown.number("3");
  chat.take_out(third, pending()).await.unwrap().unwrap();
  for _ in 0..2 {
    assert_eq!(chat.send_first().unwrap(), Some(false));
  }
  shown
    .until(|shown| shown.words() == ["1", "2", "Other", "/review"])
    .await;
  let goes: Vec<_> = shown.waiting.iter().flatten().map(|row| row.goes.clone()).collect();
  assert_eq!(goes[..2], [Goes::Unread, Goes::Unread]);

  plays.sends(read("a")).await;
  let given = plays.looks().await;
  assert_eq!(words(&given), ["1", "2"]);
  assert!(!chat.has_first_to_send() && chat.send_first().unwrap().is_none());
  for message in &given {
    plays.has(message).await;
  }
  shown.until(|shown| shown.words() == ["Other", "/review"]).await;
  drop(plays);
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn conversation_presses_keep_their_order_where_only_the_second_could_steer() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let first = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &first)).await.unwrap();
  waits(&chat, "1", "Claude Code").await;
  waits(&chat, "2", "Codex").await;
  in_time(chat.stop()).await;
  let (work, plays) = Played::new();
  let second = Script::taking([work, answers("One."), answers("Two.")]);
  chat.say(message("Go on."), by("Codex", &second)).await.unwrap();
  shown.until_waiting(&[("1", NOT_SENT), ("2", NOT_SENT)]).await;

  for _ in 0..2 {
    assert_eq!(chat.send_first().unwrap(), Some(false));
  }
  let rows = [("1", after("Codex")), ("2", after("Claude Code"))];
  shown.until_waiting(&rows).await;
  assert!(shown.waiting.iter().flatten().last().unwrap().is_passed_over);
  assert!(
    !chat.has_first_to_send(),
    "a third press does not take the second one past the first"
  );

  waits(&chat, "3", "Codex").await;
  assert_eq!(chat.send_first().unwrap(), Some(false));
  let three = [rows[0].clone(), rows[1].clone(), ("3", after("Claude Code"))];
  shown
    .until(|shown| shown.waiting.iter().flatten().filter(|row| row.is_passed_over).count() == 2)
    .await;
  shown.until_waiting(&three).await;
  assert!(!chat.has_first_to_send());
  chat.send_now(shown.number("3")).unwrap();
  let steered = [("3", Goes::Unread), rows[0].clone(), rows[1].clone()];
  shown.until_waiting(&steered).await;
  drop(plays);
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn conversation_presses_take_a_queued_message_behind_the_one_before_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let first = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &first)).await.unwrap();
  waits(&chat, "1", "Claude Code").await;
  in_time(chat.stop()).await;
  let (work, plays) = Played::new();
  let second = Script::taking([work, answers("One."), answers("Two.")]);
  chat.say(message("Go on."), by("Codex", &second)).await.unwrap();
  waits(&chat, "2", "Codex").await;
  shown.until_waiting(&[("1", NOT_SENT), ("2", after("Codex"))]).await;

  for _ in 0..2 {
    assert_eq!(chat.send_first().unwrap(), Some(false));
  }
  assert_eq!(chat.send_first().unwrap(), None);
  shown
    .until_waiting(&[("1", after("Codex")), ("2", after("Claude Code"))])
    .await;
  let numbers = ["1", "2"].map(|words| shown.number(words));
  drop(plays);
  assert_eq!(begins_next(&chat, by("Claude Code", &second)).await, numbers[0]);
  assert_eq!(begins_next(&chat, by("Codex", &second)).await, numbers[1]);
  shown.until_ended(4).await;
}

#[tokio::test]
async fn conversation_message_that_was_taken_out_holds_up_no_later_press() {
  // How many were pressed before the first one is taken out.
  for pressed in [1, 2, 3] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let first = Script::new([hangs(vec![])]);
    chat.say(message("Go."), by("Codex", &first)).await.unwrap();
    for (words, agent) in [("1", "Claude Code"), ("2", "Codex"), ("3", "Codex")] {
      waits(&chat, words, agent).await;
    }
    in_time(chat.stop()).await;
    let (work, mut plays) = Played::new();
    let second = Script::taking([work]);
    chat.say(message("Go on."), by("Codex", &second)).await.unwrap();
    for _ in 0..pressed {
      assert_eq!(chat.send_first().unwrap(), Some(false));
    }
    shown.until(|shown| shown.words() == ["1", "2", "3"]).await;
    chat.take_out(shown.number("1"), pending()).await.unwrap().unwrap();

    assert_eq!(chat.send_first().unwrap(), Some(false));
    shown.until(|shown| shown.words() == ["2", "3"]).await;
    shown
      .until(|shown| {
        let goes = shown.waiting.iter().flatten().map(|row| row.goes == Goes::Unread);
        goes.eq([true, false])
      })
      .await;
    assert_eq!(chat.send_first().unwrap(), Some(false));
    shown.until_waiting(&[("2", Goes::Unread), ("3", Goes::Unread)]).await;
    plays.sends(read("a")).await;
    assert_eq!(words(&plays.takes().await), ["2", "3"], "{pressed}");
    drop(plays);
    in_time(chat.stop()).await;
  }
}

#[tokio::test]
async fn conversation_steering_keeps_its_place_across_an_agent_switch_during_an_edit() {
  for edit in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let (first, claude) = Played::new();
    let (second, mut codex) = Played::new();
    let agent = Script::taking([first, second, answers("Back."), answers("Done.")]);
    chat.say(message("Go."), by("Claude Code", &agent)).await.unwrap();
    waits(&chat, "Switch", "Codex").await;
    waits(&chat, "Later", "Claude Code").await;
    steers(&chat, "First", "Claude Code").await;
    shown.until(|s| s.words() == ["First", "Switch", "Later"]).await;
    let place = shown.number("First");
    let (original, who) = chat.take_out(place, pending()).await.unwrap().unwrap();
    drop(claude);
    begins_next(&chat, by("Codex", &agent)).await;
    let first = if edit {
      assert!(chat.wait(message("Edited"), who, Some(place)).await.unwrap());
      "Edited"
    } else {
      chat.put_back(place, original, who).await.unwrap();
      "First"
    };
    steers(&chat, "A", "Codex").await;
    steers(&chat, "B", "Codex").await;
    assert!(!codex.steps().await.mail().is_empty());
    assert_eq!(words(&codex.takes().await), ["A", "B"]);
    shown.until(|s| s.words() == [first, "Later"]).await;
    assert_eq!(shown.waiting.as_ref().unwrap()[0].goes, Goes::Unread);
    drop(codex);
    assert_eq!(begins_next(&chat, by("Claude Code", &agent)).await, shown.number(first));
    assert_eq!(
      begins_next(&chat, by("Claude Code", &agent)).await,
      shown.number("Later")
    );
    shown.until_ended(4).await;
  }
}
