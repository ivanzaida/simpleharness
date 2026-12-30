use std::pin::pin;
use std::time::{Duration, Instant};

use simpleharness_core::agent::start_with_mail;

use super::played::{Played, words};
use super::*;
use crate::support::letters::{Hold, Letterbox, NoRoom, TenMinutes, Told, is_full, says_that_it_goes_on, to_the_end};

#[tokio::test]
async fn claude_code_gets_a_message_behind_the_last_answer_of_a_step() {
  let mut claude = Played::new().await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  let mut turn = crate::support::turn("Fix the reader.", claude.folder());
  turn.tools = hold.clone();
  let stop = CancellationToken::new();
  let mut events = start_with_mail(Arc::new(claude.agent()), turn, letters.mail(), stop);
  assert_eq!(words(&claude.begins().await), "Fix the reader.");
  for call in ["toolu_1", "toolu_2"] {
    claude.tells_of(call).await;
  }
  // Without this its lines could come behind its call.
  for _ in 0..3 {
    assert!(matches!(next(&mut events).await, Some(Event::Step(_))));
  }
  letters.put(7, "Also the tests.", vec![picture()]);
  letters.put(8, "And be quick.", Vec::new());
  letters.put(9, "", vec![picture()]);

  // It makes them one after the other, and there is no step between them.
  let first = claude.makes("toolu_1").await;
  hold.let_go();
  assert_eq!(read(first).await["result"]["content"][0]["text"], "held");
  claude.has_answer("toolu_1").await;
  let mut second = pin!(read(claude.makes("toolu_2").await));
  hold.let_go();
  let mut heard = Vec::new();
  for _ in 0..3 {
    tokio::select! {
      biased;
      _ = &mut second => panic!("it has the answer before the messages"),
      message = claude.hears() => heard.push(message.unwrap()),
    }
  }
  second.await;
  assert_eq!(
    [words(&heard[0]), words(&heard[1])],
    ["Also the tests.", "And be quick."]
  );
  assert_eq!(heard[0]["message"]["content"][1]["source"]["media_type"], "image/png");
  let alone = heard[2]["message"]["content"].as_array().unwrap();
  assert!(alone.len() == 1 && alone[0]["type"] == "image", "{alone:?}");
  assert_ne!(heard[0]["uuid"], heard[1]["uuid"]);
  claude.has_answer("toolu_2").await;
  for message in &heard {
    claude.takes(message).await;
    claude.takes(message).await;
  }
  claude.says_text("Both.").await;
  claude.is_done().await;
  assert_eq!(claude.hears().await, None, "its input is still open");

  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let held = |id| Told::Step(result(id, ToolAnswer::ok("held")));
  let expected = [
    held("toolu_1"),
    held("toolu_2"),
    Told::Took(7),
    Told::Took(8),
    Told::Took(9),
    Told::Step(text("Both.")),
  ];
  assert_eq!(told, expected);
  assert_eq!(hold.calls(), ["toolu_1", "toolu_2"]);
}

#[tokio::test]
async fn claude_code_goes_on_with_its_answer_if_no_room_could_be_made() {
  let mut claude = Played::new().await;
  let (hold, crowded) = (Hold::new(), NoRoom::after(0));
  let mut turn = crate::support::turn("Fix the reader.", claude.folder());
  turn.tools = hold.clone();
  let stop = CancellationToken::new();
  let mut events = start_with_mail(Arc::new(claude.agent()), turn, crowded.mail(), stop);
  claude.begins().await;
  for call in ["toolu_1", "toolu_2"] {
    claude.tells_of(call).await;
    let answer = claude.makes(call).await;
    hold.let_go();
    assert_eq!(read(answer).await["result"]["content"][0]["text"], "held");
    assert_eq!(crowded.tried(), 1, "at the end of its first step");
    claude.has_answer(call).await;
  }
  claude.says_text("Both.").await;
  claude.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let is_result = |told: &&Told| matches!(told, Told::Step(Step::ToolResult { .. }));
  assert_eq!(told.iter().filter(is_result).count(), 2, "each is told once: {told:?}");
  assert_eq!(told.last(), Some(&Told::Step(text("Both."))));
}

/// With what it has not taken it begins another turn by itself.
#[tokio::test]
async fn claude_code_begins_no_turn_with_what_it_has_not_taken() {
  let mut claude = Played::new().await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  let mut turn = crate::support::turn("Fix the reader.", claude.folder());
  turn.tools = hold.clone();
  let stop = CancellationToken::new();
  let mut events = start_with_mail(Arc::new(claude.agent()), turn, letters.mail(), stop);
  claude.begins().await;
  letters.put(7, "Also the tests.", Vec::new());
  claude.tells_of("toolu_1").await;
  let answer = claude.makes("toolu_1").await;
  hold.let_go();
  claude.hears().await.unwrap();
  read(answer).await;
  claude.has_answer("toolu_1").await;
  claude.says_text("Done.").await;
  let began = Instant::now();
  claude.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(told.last(), Some(&Told::Step(text("Done."))));
  assert!(!told.contains(&Told::Took(7)));
  assert_eq!(claude.hears().await, None, "it still runs");
  assert!(began.elapsed() < Duration::from_secs(5), "it was waited for");
}

#[tokio::test]
async fn claude_code_has_a_message_that_it_took_before_it_was_stopped() {
  // With three other steps the channel is full right before the message, or a little earlier.
  for texts in [61, 64] {
    let mut claude = Played::new().await;
    let (hold, letters) = (Hold::new(), Letterbox::default());
    let mut turn = crate::support::turn("Fix the reader.", claude.folder());
    turn.tools = hold.clone();
    let stop = CancellationToken::new();
    let mut events = start_with_mail(Arc::new(claude.agent()), turn, letters.mail(), stop.clone());
    claude.begins().await;
    letters.put(7, "Also the tests.", Vec::new());
    claude.tells_of("toolu_1").await;
    let answer = claude.makes("toolu_1").await;
    hold.let_go();
    let message = claude.hears().await.unwrap();
    read(answer).await;
    claude.has_answer("toolu_1").await;
    for _ in 0..texts {
      claude.says_text("I go on.").await;
    }
    claude.takes(&message).await;
    claude.falls_silent().await;
    is_full(&events).await;
    stop.cancel();
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Stopped), "{end:?}");
    assert_eq!(told.last(), Some(&Told::Took(7)), "{texts}");
    assert_eq!(told.iter().filter(|told| **told == Told::Took(7)).count(), 1);
  }
}

/// Then it may be ended at once, before it begins another turn.
#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_has_saved_its_answer_once_it_says_that_it_is_done() {
  let live = Live::new([Say::text("It is red."), Say::text("As I said.")], []).await;
  let agent = || Arc::new(live.agent(live.server.access.clone()));
  let mut events = start(agent(), turn(&live.project), CancellationToken::new());
  let mut session = None;
  loop {
    match next(&mut events).await {
      Some(Event::Step(Step::Session(name))) => session = Some(name),
      Some(Event::Step(Step::Usage(_))) => break,
      Some(Event::Step(_)) => {}
      other => panic!("{other:?}"),
    }
  }
  drop(events);
  let mut second = turn(&live.project);
  (second.prompt, second.session) = ("Sure?".into(), session);
  assert!(matches!(
    run(live.agent(live.server.access.clone()), second).await.1,
    End::Done
  ));
  let asked = live.model.asked().pop().unwrap().body["messages"].to_string();
  assert_eq!(asked.matches("It is red.").count(), 1, "{asked}");
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_takes_a_message_behind_its_step() {
  let script = [
    Say::call("mcp__harness__hold", json!({})),
    Say::text("Both."),
    Say::text("As I said."),
  ];
  let live = Live::new(script, []).await;
  let agent = || {
    let agent = ClaudeCode::new(Some(live.account.path().into()), live.data.path());
    Arc::new(agent.with_endpoint(Endpoint {
      url: live.model.url.clone(),
      key: Secret::new("fake"),
    }))
  };
  let (hold, letters) = (Hold::new(), Letterbox::default());
  let mut first = turn(&live.project);
  first.tools = hold.clone();
  let mut events = start_with_mail(agent(), first, letters.mail(), CancellationToken::new());
  hold.has_come().await;
  letters.put(7, "Also the tests.", vec![picture()]);
  letters.put(8, "And be quick.", Vec::new());
  hold.let_go();
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let behind = told
    .iter()
    .skip_while(|told| !matches!(told, Told::Step(Step::ToolResult { .. })));
  let behind: Vec<_> = behind.collect();
  let taken = [Told::Took(7), Told::Took(8)];
  assert!(behind[1..3].iter().copied().eq(&taken), "{told:?}");
  assert!(behind[3..].contains(&&Told::Step(text("Both."))), "{told:?}");
  let Some(Told::Step(Step::Usage(usage))) = told.last() else {
    panic!("{told:?}")
  };
  assert_eq!((usage.input, usage.output), (20, 10));

  let session = told.iter().find_map(|told| match told {
    Told::Step(Step::Session(session)) => Some(session.clone()),
    _ => None,
  });
  let mut second = turn(&live.project);
  (second.prompt, second.session, second.tools) = ("Sure?".into(), session, hold);
  let events = &mut start_with_mail(agent(), second, letters.mail(), CancellationToken::new());
  let (_, end) = to_the_end(events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = live.model.asked();
  assert_eq!(asked.len(), 3);
  for request in &asked[1..] {
    let said = request.body["messages"].to_string();
    for words in ["Also the tests.", "And be quick."] {
      assert_eq!(said.matches(words).count(), 1, "{said}");
    }
    assert!(
      said.find("held").unwrap() < said.find("Also the tests.").unwrap(),
      "{said}"
    );
  }
}

#[tokio::test]
async fn claude_code_has_a_steered_message_within_a_second_while_its_command_takes_ten_minutes() {
  let mut claude = Played::new().await;
  let letters = Letterbox::default();
  let tools = TenMinutes::of(&letters);
  let mut turn = crate::support::turn("Fix the reader.", claude.folder());
  turn.tools = tools.clone();
  let stop = CancellationToken::new();
  let mut events = start_with_mail(Arc::new(claude.agent()), turn, letters.mail(), stop);
  claude.begins().await;
  claude.tells_of("toolu_1").await;
  let mut answer = pin!(read(claude.makes("toolu_1").await));
  tools.has_begun().await;
  let since = Instant::now();
  letters.steer(7, "Also the tests.");
  let message = tokio::select! {
    biased;
    _ = &mut answer => panic!("it has the answer before the message"),
    message = claude.hears() => message.unwrap(),
  };
  let answer = answer.await;
  assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
  assert_eq!(words(&message), "Also the tests.");
  says_that_it_goes_on(answer["result"]["content"][0]["text"].as_str().unwrap());
  claude.has_answer("toolu_1").await;
  claude.takes(&message).await;
  claude.says_text("Both.").await;
  claude.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(told.contains(&Told::Took(7)), "{told:?}");
  assert!(tools.goes_on());
}
