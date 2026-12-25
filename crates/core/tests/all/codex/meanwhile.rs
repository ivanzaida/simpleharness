use simpleharness_core::agent::start_with_mail;

use super::going_on::picture;
use super::played::Played;
use super::*;
use crate::server::read;
use crate::support::letters::{Hold, Letterbox, Told, is_full, to_the_end};

fn begin(codex: &Played, hold: &Arc<Hold>, letters: &Letterbox, stop: &CancellationToken) -> mpsc::Receiver<Event> {
  let mut turn = turn(codex.folder());
  turn.tools = hold.clone();
  start_with_mail(Arc::new(codex.agent()), turn, letters.mail(), stop.clone())
}

fn without_context(told: Vec<Told>) -> Vec<Told> {
  let is_other = |told: &Told| !matches!(told, Told::Step(Step::Context(_)));
  told.into_iter().filter(is_other).collect()
}

fn hold(id: &str) -> [Told; 2] {
  [
    Told::Step(call(id, "hold", json!({}))),
    Told::Step(result(id, ToolAnswer::ok("held"))),
  ]
}

async fn does_a_step(codex: &mut Played, hold: &Hold, item: &str) {
  codex.tells_of(item).await;
  let answer = codex.makes().await;
  hold.has_come().await;
  hold.let_go();
  read(answer).await;
  codex.has_answer(item).await;
}

async fn is_cut_off(codex: &mut Played, item: &str) {
  codex.tells_of(item).await;
  let answer = codex.makes().await;
  codex.is_over().await;
  assert_eq!(read(answer).await["result"]["isError"], true);
}

#[tokio::test]
async fn codex_goes_on_with_a_message_where_its_next_call_comes() {
  let mut codex = Played::new().await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
  assert_eq!(codex.begins().await, "Fix the numbers.");
  codex.takes("Fix the numbers.");
  does_a_step(&mut codex, &tools, "item_0").await;
  letters.put(7, "Also the tests.", vec![picture("image/png", b"red")]);
  letters.put(8, "And be quick.", Vec::new());
  is_cut_off(&mut codex, "item_1").await;

  assert_eq!(codex.begins().await, "Also the tests.\n\nAnd be quick.");
  let arguments = codex.arguments();
  assert_eq!(arguments.matches(" -i ").count(), 1, "{arguments}");
  assert!(
    arguments.trim_end().ends_with(&format!(" resume {CONVERSATION} -")),
    "{arguments}"
  );
  codex.takes("Also the tests.\n\nAnd be quick.");
  // Its numbers begin anew with the program.
  does_a_step(&mut codex, &tools, "item_0").await;
  codex.says_text("Both.").await;
  codex.is_done().await;

  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = [
    vec![Told::Step(session())],
    hold("item_0").into(),
    vec![Told::Took(7), Told::Took(8)],
    hold("item_0.1").into(),
    vec![Told::Step(text("Both.")), Told::Step(usage(4))],
  ];
  assert_eq!(
    without_context(told),
    expected.into_iter().flatten().collect::<Vec<_>>()
  );
  assert_eq!(tools.calls(), ["item_0", "item_0.1"]);
}

/// Codex leaves these requests out of its own numbers, and also the last one of a turn that was stopped.
#[tokio::test]
async fn codex_is_cut_off_twice_and_each_request_of_the_turn_is_counted_once() {
  let mut codex = Played::new().await;
  codex.has_asked();
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut turn = turn(codex.folder());
  (turn.tools, turn.session) = (tools.clone(), Some(CONVERSATION.into()));
  let agent = Arc::new(codex.agent());
  let mut events = start_with_mail(agent, turn, letters.mail(), CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  for (number, text) in [(7, "Also the tests."), (8, "And be quick.")] {
    letters.put(number, text, Vec::new());
    is_cut_off(&mut codex, "item_0").await;
    assert_eq!(codex.begins().await, text);
    codex.takes(text);
  }
  codex.says_text("Both.").await;
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = [
    Told::Step(session()),
    Told::Took(7),
    Told::Took(8),
    Told::Step(text("Both.")),
    Told::Step(usage(3)),
  ];
  assert_eq!(without_context(told), expected);
  assert!(tools.calls().is_empty());
}

/// What the calls before it have said, the model hears only once all of them are done.
#[tokio::test]
async fn codex_is_not_cut_off_in_the_middle_of_a_step() {
  let mut codex = Played::new().await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  does_a_step(&mut codex, &tools, "item_0").await;
  codex.tells_of("item_1").await;
  let first = codex.makes().await;
  tools.has_come().await;
  letters.put(7, "Also the tests.", Vec::new());
  codex.tells_of("item_2").await;
  let second = codex.makes().await;
  tools.has_come().await;
  for (item, answer) in [("item_1", first), ("item_2", second)] {
    tools.let_go();
    read(answer).await;
    codex.has_answer(item).await;
  }
  codex.says_text("Done.").await;
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(!told.contains(&Told::Took(7)));
  assert_eq!(tools.calls(), ["item_0", "item_1", "item_2"]);
}

#[tokio::test]
async fn codex_goes_on_with_a_picture_alone_but_not_with_one_that_it_does_not_take() {
  for (kind, is_taken) in [("image/png", true), ("image/tiff", false)] {
    let mut codex = Played::new().await;
    let (tools, letters) = (Hold::new(), Letterbox::default());
    let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
    codex.begins().await;
    codex.takes("Fix the numbers.");
    letters.put(7, "", vec![picture(kind, b"red")]);
    if is_taken {
      is_cut_off(&mut codex, "item_0").await;
      assert_eq!(codex.begins().await, "See the attached.");
      codex.takes("See the attached.");
    } else {
      does_a_step(&mut codex, &tools, "item_0").await;
    }
    codex.says_text("I see.").await;
    codex.is_done().await;
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(told.contains(&Told::Took(7)), is_taken, "{kind}: {told:?}");
  }
}

/// Codex gives a call up after a time, and what it has begun can go on.
#[tokio::test]
async fn codex_is_not_cut_off_while_a_call_that_it_gave_up_still_runs() {
  let mut codex = Played::new().await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  codex.tells_of("item_0").await;
  let given_up = codex.makes().await;
  tools.has_come().await;
  codex.has_answer("item_0").await;
  letters.put(7, "Also the tests.", Vec::new());
  codex.tells_of("item_1").await;
  let second = codex.makes().await;
  tools.has_come().await;
  for answer in [given_up, second] {
    tools.let_go();
    read(answer).await;
  }
  codex.has_answer("item_1").await;
  codex.says_text("Done.").await;
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(!told.contains(&Told::Took(7)), "{told:?}");
}

#[tokio::test]
async fn codex_has_no_message_that_it_cannot_go_on_with() {
  for how in ["lost", "dies", "stopped"] {
    let mut codex = Played::new().await;
    let (tools, letters) = (Hold::new(), Letterbox::default());
    let stop = CancellationToken::new();
    let mut events = begin(&codex, &tools, &letters, &stop);
    codex.begins().await;
    codex.takes("Fix the numbers.");
    does_a_step(&mut codex, &tools, "item_0").await;
    letters.put(7, "Also the tests.", Vec::new());
    if how == "lost" {
      codex.is_lost();
    }
    is_cut_off(&mut codex, "item_1").await;
    match how {
      "dies" => {
        codex.begins().await;
        codex.dies();
      }
      "stopped" => {
        codex.begins().await;
        stop.cancel();
      }
      _ => {}
    }
    let (told, end) = to_the_end(&mut events).await;
    match how {
      "stopped" => assert!(matches!(end, End::Stopped), "{end:?}"),
      _ => assert!(matches!(end, End::Failed(_)), "{how}: {end:?}"),
    }
    let expected = [vec![Told::Step(session())], hold("item_0").into()].concat();
    let told: Vec<_> = without_context(told).into_iter().take(expected.len() + 1).collect();
    assert_eq!(told[..expected.len()], expected, "{how}");
    assert!(!told.contains(&Told::Took(7)), "{how}");
    assert_eq!(tools.calls(), ["item_0"], "{how}");
  }
}

#[tokio::test]
async fn codex_has_each_message_that_it_wrote_down_before_its_turn_ended() {
  // With 100 it is stopped while the chat is told of them.
  for (how, count) in [("stopped", 1), ("fails", 1), ("stopped", 100)] {
    let mut codex = Played::new().await;
    let (tools, letters) = (Hold::new(), Letterbox::default());
    let stop = CancellationToken::new();
    let mut events = begin(&codex, &tools, &letters, &stop);
    codex.begins().await;
    codex.takes("Fix the numbers.");
    does_a_step(&mut codex, &tools, "item_0").await;
    for number in 1..=count {
      letters.put(number, "Also the tests.", Vec::new());
    }
    is_cut_off(&mut codex, "item_1").await;
    let message = codex.begins().await;
    codex.takes(&message);
    if count > 1 {
      is_full(&events).await;
    }
    match how {
      "fails" => codex.runs_a_command().await,
      _ => stop.cancel(),
    }
    let (told, end) = to_the_end(&mut events).await;
    match how {
      "fails" => assert!(matches!(end, End::Failed(_)), "{end:?}"),
      _ => assert!(matches!(end, End::Stopped), "{end:?}"),
    }
    let taken = told.iter().filter_map(|told| match told {
      Told::Took(message) => Some(*message),
      Told::Step(_) => None,
    });
    assert!(taken.eq(1..=count), "{how}, {count}: {told:?}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_goes_on_with_a_message_in_the_same_conversation() {
  let call = Say::call("mcp__harness__hold", json!({}));
  let script = Say::Code("await tools.mcp__harness__hold({})".into());
  for calls in [call, script] {
    println!("{calls:?}");
    goes_on_with_a_message([calls.clone(), calls.clone(), calls, Say::text("Both.")]).await;
  }
}

async fn goes_on_with_a_message(script: [Say; 4]) {
  let live = Live::new(script, []).await;
  let agent = Codex::new(Some(live.home()), live.folder.path()).with_endpoint(Endpoint {
    url: live.model.url.clone(),
    key: Secret::new("made-up"),
  });
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut turn = turn(&live.project());
  turn.tools = tools.clone();
  let mut events = start_with_mail(Arc::new(agent), turn, letters.mail(), CancellationToken::new());
  tools.has_come().await;
  letters.put(7, "Also the tests.", Vec::new());
  tools.let_go();
  tools.let_go();
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let calls = tools.calls();
  assert_eq!(calls.len(), 2, "{told:?}");
  let told = without_context(told);
  let [
    Told::Step(Step::Session(_)),
    first @ ..,
    Told::Took(7),
    Told::Step(Step::ToolCall(_)),
    Told::Step(Step::ToolResult { .. }),
    Told::Step(last),
    Told::Step(Step::Usage(spent)),
  ] = &told[..]
  else {
    panic!("{told:?}")
  };
  assert_eq!(first, hold(&calls[0]));
  assert_eq!(last, &text("Both."));
  assert_eq!((spent.input, spent.output), (40, 20));

  let asked = live.model.asked();
  assert_eq!(asked.len(), 4);
  for (request, count) in asked.iter().zip([0, 0, 1, 1]) {
    let said = request.body["input"].to_string();
    assert_eq!(said.matches("Also the tests.").count(), count, "{said}");
  }
}
