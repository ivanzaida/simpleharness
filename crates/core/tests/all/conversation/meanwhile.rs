use std::future::{pending, poll_fn};
use std::pin::pin;
use std::task::Poll;

use futures_util::poll;
use simpleharness_core::agent::Meanwhile;
use simpleharness_link::chat::Goes;
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{Refusal, Until};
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
      if played.send(steps).await.is_ok() {
        played.closed().await;
      }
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
    device: None,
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
async fn conversation_played_turn_is_done_even_if_its_player_was_dropped_before_it_began() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, plays) = Played::new();
  drop(plays);
  let agent = Script::taking([first]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  let expected = [What::Said("Go.".into()), begun("Codex"), What::Ended(Ended::Done)];
  assert_eq!(story(&shown.entries), expected);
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
async fn conversation_message_that_comes_back_changed_keeps_its_place_and_steers_only_its_own_agent() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (codex, _plays) = Played::new();
  let agent = Script::taking([codex]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "Queued", "Codex").await;
  steers(&chat, "First", "Codex").await;
  steers(&chat, "Second", "Codex").await;
  shown
    .until(|shown| shown.words() == ["First", "Second", "Queued"])
    .await;
  let first = shown.number("First");
  chat.take_out(first, pending()).await.unwrap().unwrap();
  chat
    .put_back(first, message("First, but"), begun_by("Codex"))
    .await
    .unwrap();
  let rows = [
    ("First, but", Goes::Unread),
    ("Second", Goes::Unread),
    ("Queued", after("Codex")),
  ];
  shown.until_waiting(&rows).await;
  assert_eq!(shown.number("First, but"), first);

  chat.take_out(first, pending()).await.unwrap().unwrap();
  chat
    .put_back(first, message("For another"), begun_by("Claude Code"))
    .await
    .unwrap();
  let rows = [
    ("Second", Goes::Unread),
    ("Queued", after("Codex")),
    ("For another", after("Codex")),
  ];
  shown.until_waiting(&rows).await;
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
async fn conversation_steering_keeps_its_place_across_an_agent_switch_during_an_edit() {
  for edit in [false, true] {
    let runner = Runner::new().await;
    let chat = runner.chat().await;
    let mut shown = Shown::of(&chat);
    let (first, claude) = Played::new();
    let (second, mut codex) = Played::new();
    let agent = Script::taking([first, second, answers("Back.")]);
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
    shown.until_ended(3).await;
    let prompts = agent.prompts();
    let both = format!("<message>\n{first}\n</message>\n\n<message>\nLater\n</message>");
    assert!(prompts[2].contains(&both), "{}", prompts[2]);
  }
}

#[tokio::test]
async fn conversation_steering_gives_nothing_that_stands_behind_one_in_a_box() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["Before", "Changed", "Behind"] {
    steers(&chat, words, "Codex").await;
  }
  shown
    .until(|shown| shown.words() == ["Before", "Changed", "Behind"])
    .await;
  let changed = shown.number("Changed");
  let (taken, who) = chat.take_into_box(changed, 7, pending()).await.unwrap().unwrap();
  let given = plays.looks().await;
  assert_eq!(words(&given), ["Before"]);
  plays.has(&given[0]).await;
  assert!(plays.looks().await.is_empty());
  chat.put_back(changed, taken, who).await.unwrap();
  assert_eq!(words(&plays.looks().await), ["Changed", "Behind"]);
}

#[tokio::test]
async fn conversation_first_that_was_sent_goes_alone_if_the_agent_is_done_before_it_reads_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, plays) = Played::new();
  let agent = Script::taking([first, answers("One."), answers("The rest.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  for words in ["1", "2", "3"] {
    waits(&chat, words, "Codex").await;
  }
  assert_eq!(chat.send_first().unwrap(), Some(false));
  drop(plays);
  for turn in 2..=3 {
    begins_next(&chat, by("Codex", &agent)).await;
    shown.until_ended(turn).await;
  }
  let prompts = agent.prompts();
  assert!(prompts[1].ends_with("\n\n1"), "{}", prompts[1]);
  assert!(prompts[2].ends_with("<message>\n2\n</message>\n\n<message>\n3\n</message>"));
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reached {
  Queue,
  Given,
  Read,
}

/// The connection can break off at any moment after the first answer, and also because the runner has ended.
#[tokio::test]
async fn conversation_change_that_comes_once_more_gets_the_same_answer_and_puts_nothing_back_again() {
  let too_many = Refusal {
    kind: FailureKind::Other,
    told: Told::said("Too many pictures."),
  };
  for is_refused in [false, true] {
    for reached in [Reached::Queue, Reached::Given, Reached::Read] {
      for crashes in [false, true] {
        let case = format!("{is_refused} {reached:?} {crashes}");
        let runner = Runner::new().await;
        let chat = runner.chat().await;
        let mut shown = Shown::of(&chat);
        let (codex, mut plays) = Played::new();
        let agent = Script::taking([codex]);
        chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
        steers(&chat, "1", "Codex").await;
        shown.until(|shown| shown.words() == ["1"]).await;
        let number = shown.number("1");
        let (original, who) = chat.take_into_box(number, 7, pending()).await.unwrap().unwrap();
        assert_eq!(chat.went_back(Some(1)).await, None, "{case}");

        let changed = || Ok((message("1, but"), begun_by("Codex")));
        let refused = || Err(too_many.clone());
        let (first, again, answer, words) = match is_refused {
          true => (refused(), changed(), refused().map(|_: (Message, Begun)| ()), "1"),
          false => (changed(), refused(), Ok(()), "1, but"),
        };
        assert_eq!(
          chat.put_back_changed(number, Some(1), 7, first).await.unwrap(),
          answer,
          "{case}"
        );
        if reached != Reached::Queue {
          plays.sends(read("a")).await;
          let given = plays.looks().await;
          assert_eq!(self::words(&given), [words], "{case}");
          if reached == Reached::Read {
            plays.has(&given[0]).await;
            runner.has_saved("said_meanwhile").await;
          }
        }

        let id = chat.id();
        drop((chat, shown));
        let runner = match crashes {
          true => runner.crash().await,
          false => runner,
        };
        let chat = runner.chats.chat(id).await.unwrap();
        assert_eq!(chat.went_back(Some(1)).await, Some(answer.clone()), "{case}");
        assert_eq!(
          chat.put_back_changed(number, Some(1), 8, again).await.unwrap(),
          answer,
          "{case}"
        );
        chat.put_back_once(number, Some(1), original, who).await.unwrap();

        let mut shown = Shown::of(&chat);
        let waits = reached == Reached::Queue || reached == Reached::Given && !crashes;
        let rows = match (waits, crashes) {
          (true, true) => vec![(words, NOT_SENT)],
          (true, false) => vec![(words, Goes::Unread)],
          (false, _) => Vec::new(),
        };
        shown.until_waiting(&rows).await;
        let said = |entry: &&Entry| entry.what == meanwhile(words);
        assert_eq!(
          all(&chat).await.iter().filter(said).count(),
          usize::from(!waits),
          "{case}"
        );
        let entered = shown.entered.iter().map(|(waited_as, _)| *waited_as);
        assert_eq!(entered.collect::<Vec<_>>(), vec![number; usize::from(!waits)], "{case}");
        if !crashes {
          in_time(chat.stop()).await;
        }
      }
    }
  }
}

#[tokio::test]
async fn conversation_message_whose_refused_change_was_heard_can_be_changed_again() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "1", "Codex").await;
  shown.until(|shown| shown.words() == ["1"]).await;
  let number = shown.number("1");
  let refusal = Refusal {
    kind: FailureKind::Other,
    told: Told::said("Too many pictures."),
  };
  chat.take_into_box(number, 7, pending()).await.unwrap().unwrap();
  let refused = chat
    .put_back_changed(number, Some(1), 7, Err(refusal.clone()))
    .await
    .unwrap();
  assert_eq!(refused, Err(refusal));
  chat.take_into_box(number, 7, pending()).await.unwrap().unwrap();
  let changed = Ok((message("1, but"), begun_by("Codex")));
  assert_eq!(
    chat.put_back_changed(number, Some(2), 7, changed).await.unwrap(),
    Ok(())
  );
  shown.until_waiting(&[("1, but", after("Codex"))]).await;
  in_time(chat.stop()).await;
}

/// Its history is longer than what is read at once, so the first news come without what waits.
#[tokio::test]
async fn conversation_window_that_reads_a_long_history_again_hears_which_messages_are_in_the_chat() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let long = || does(vec![text(&"x".repeat(1_200_000))]);
  let agent = Script::new([hangs(vec![]), long(), long()]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  waits(&chat, "1", "Codex").await;
  shown.until(|shown| shown.words() == ["1"]).await;
  let number = shown.number("1");
  in_time(chat.stop()).await;
  chat.send_now(number).unwrap();
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  chat.say(message("On."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(3).await;
  let [(_, entry)] = shown.entered[..] else {
    panic!("{:?}", shown.entered);
  };

  let id = chat.id();
  drop((chat, shown));
  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  // It breaks off once more after the first piece, and that has said nothing of what waited.
  let mut watch = chat.watch(entry - 1);
  let Next::Entries(first) = in_time(watch.next()).await.unwrap() else {
    panic!("the first piece has all");
  };
  assert_eq!(first[0].number, entry);
  let reached = first.last().unwrap().number;
  for mut watch in [watch, chat.watch(reached)] {
    let told = loop {
      if let Next::Waiting { entered, .. } = in_time(watch.next()).await.unwrap() {
        break entered;
      }
    };
    assert_eq!(told, [(number, entry)]);
  }
}
