use std::time::{Duration, Instant};

use simpleharness_core::agent::start_with_mail;

use super::going_on::{self, picture, split, until};
use super::played::Played;
use super::*;
use crate::server::read;
use crate::support::letters::{Hold, Letterbox, NoRoom, TenMinutes, Told, is_full, says_that_it_goes_on, to_the_end};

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
  runs(codex, hold).await;
  codex.has_answer(item).await;
}

async fn does_one_in_a_script(codex: &mut Played, hold: &Hold, item: &str) {
  codex.tells_of_one_in_a_script(item).await;
  runs(codex, hold).await;
  codex.writes_down_what_came_of(item);
  codex.tells_what_came_of(item).await;
}

async fn runs(codex: &Played, hold: &Hold) {
  let answer = codex.makes().await;
  hold.has_come().await;
  hold.let_go();
  read(answer).await;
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

#[tokio::test]
async fn codex_is_told_in_every_turn_that_a_call_which_was_cut_off_has_not_failed() {
  let mut told = Vec::new();
  for session in [None, Some(CONVERSATION.to_owned())] {
    let mut codex = Played::new().await;
    let (letters, stop) = (Letterbox::default(), CancellationToken::new());
    let turn = Turn {
      instructions: "Our rules: be kind.".into(),
      tools: Hold::new(),
      session,
      ..turn(codex.folder())
    };
    let mut events = start_with_mail(Arc::new(codex.agent()), turn, letters.mail(), stop.clone());
    codex.begins().await;
    told.push(codex.instructions());
    codex.takes("Fix the numbers.");
    letters.put(7, "Also the tests.", Vec::new());
    is_cut_off(&mut codex, "item_0").await;
    codex.begins().await;
    told.push(codex.instructions());
    stop.cancel();
    assert!(matches!(to_the_end(&mut events).await.1, End::Stopped));
  }
  assert!(told.iter().all(|other| *other == told[0]), "{told:?}");
  let told = told.remove(0);
  let ours = told.find("Our rules: be kind.").unwrap();
  let cut_off = told.find("answer of a call is `aborted`").expect(&told);
  assert!(ours < cut_off, "{told}");
  for said in [
    "not a failure and not a refusal",
    "call it again before you answer",
    "look first whether that is done already",
    "If the user said no to a call, its answer says so.",
  ] {
    assert!(told[cut_off..].contains(said), "{told}");
  }
  let script = told
    .find("- A script that you gave to `exec` is different.")
    .expect(&told);
  let said_no = told.find("its answer says so").unwrap();
  assert!(cut_off < said_no && said_no < script, "{told}");
  for said in [
    "You do not hear what the calls in it have brought.",
    "the user may have said no to one",
    "If it only read what you can read without asking the user, run it again before you answer.",
    "If it did more, do not run it again as it was",
    "ask the user before you repeat a call that they may have said no to",
    "still running when the last message came",
  ] {
    assert!(told[script..].contains(said), "{told}");
  }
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
async fn codex_is_not_cut_off_before_a_script_is_over_that_its_model_has_left_running() {
  let status = |status: &str| format!("{status}\nWall time 30.0 seconds\nOutput:\n");
  let runs_on = status("Script running with cell ID 1");
  let over = json!([{"type": "input_text", "text": status("Script completed")}, {"type": "input_text", "text": "end"}]);
  for how in ["waits", "waits again", "hears of it", "calls"] {
    let mut codex = Played::new().await;
    let (tools, letters) = (Hold::new(), Letterbox::default());
    let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
    codex.begins().await;
    codex.takes("Fix the numbers.");
    codex.begins_a_script();
    does_one_in_a_script(&mut codex, &tools, "item_0").await;
    codex.answers("script", runs_on.clone().into());
    letters.put(7, "Also the tests.", Vec::new());
    match how {
      "waits again" => {
        codex.waits_for_the_script("wait");
        let half = json!([{"type": "input_text", "text": runs_on}, {"type": "input_text", "text": "half"}]);
        codex.answers("wait", half);
      }
      // As when it calls `notify`.
      "hears of it" => codex.answers("script", "half".into()),
      "calls" => does_a_step(&mut codex, &tools, "item_1").await,
      _ => {}
    }
    codex.waits_for_the_script("last wait");
    does_one_in_a_script(&mut codex, &tools, "item_2").await;
    codex.answers("last wait", over.clone());
    is_cut_off(&mut codex, "item_3").await;

    assert_eq!(codex.begins().await, "Also the tests.", "{how}");
    codex.takes("Also the tests.");
    codex.says_text("Both.").await;
    codex.is_done().await;
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Done), "{how}: {end:?}");
    let before = told.iter().take_while(|told| **told != Told::Took(7));
    let results = before.filter(|told| matches!(told, Told::Step(Step::ToolResult { .. })));
    assert_eq!(results.count(), tools.calls().len(), "{how}: {told:?}");
    assert_eq!(tools.calls().last().unwrap(), "item_2", "{how}");
  }
}

/// Codex writes down what the call said while the script is at work already.
#[tokio::test]
async fn codex_is_not_cut_off_in_a_script_that_came_together_with_a_call() {
  let mut codex = Played::new().await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  codex.begins_a_script();
  codex.tells_of("item_0").await;
  runs(&codex, &tools).await;
  codex.writes_down_what_came_of("item_0");
  codex.tells_what_came_of("item_0").await;
  does_one_in_a_script(&mut codex, &tools, "item_1").await;
  codex.answers("item_0", "held".into());
  letters.put(7, "Also the tests.", Vec::new());
  does_one_in_a_script(&mut codex, &tools, "item_2").await;
  codex.answers("script", "Script completed\nWall time 0.1 seconds\nOutput:\n".into());
  is_cut_off(&mut codex, "item_3").await;
  codex.begins().await;
  codex.takes("Also the tests.");
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(told.contains(&Told::Took(7)), "{told:?}");
  assert_eq!(tools.calls(), ["item_0", "item_1", "item_2"]);
}

#[tokio::test]
async fn codex_is_not_cut_off_before_it_has_written_down_what_a_call_said() {
  let mut codex = Played::new().await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin(&codex, &tools, &letters, &CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  codex.tells_of("item_0").await;
  runs(&codex, &tools).await;
  codex.tells_what_came_of("item_0").await;
  letters.put(7, "Also the tests.", Vec::new());
  codex.tells_of("item_1").await;
  runs(&codex, &tools).await;
  for item in ["item_0", "item_1"] {
    codex.writes_down_what_came_of(item);
    codex.answers(item, "held".into());
  }
  codex.tells_what_came_of("item_1").await;
  is_cut_off(&mut codex, "item_2").await;
  codex.begins().await;
  codex.takes("Also the tests.");
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(told.contains(&Told::Took(7)), "{told:?}");
  assert_eq!(tools.calls(), ["item_0", "item_1"]);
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
async fn codex_goes_on_as_it_was_if_no_room_could_be_made() {
  let mut codex = Played::new().await;
  let (tools, crowded) = (Hold::new(), NoRoom::after(1));
  let mut turn = turn(codex.folder());
  turn.tools = tools.clone();
  let mail = crowded.mail();
  let mut events = start_with_mail(Arc::new(codex.agent()), turn, mail, CancellationToken::new());
  codex.begins().await;
  codex.takes("Fix the numbers.");
  does_a_step(&mut codex, &tools, "item_0").await;
  crowded.letters.put(7, "Also the tests.", Vec::new());
  is_cut_off(&mut codex, "item_1").await;
  assert_eq!(crowded.tried(), 1);

  let prompt = codex.begins().await;
  assert!(
    prompt.contains("the turn goes on") && prompt.ends_with("Also the tests."),
    "{prompt}"
  );
  let arguments = codex.arguments();
  assert!(
    arguments.trim_end().ends_with(&format!(" resume {CONVERSATION} -")),
    "{arguments}"
  );
  codex.takes(&prompt);
  does_a_step(&mut codex, &tools, "item_0").await;
  codex.says_text("Both.").await;
  codex.is_done().await;
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = [
    vec![Told::Step(session())],
    hold("item_0").into(),
    vec![Told::Took(7)],
    hold("item_0.1").into(),
    vec![Told::Step(text("Both.")), Told::Step(usage(4))],
  ];
  assert_eq!(
    without_context(told),
    expected.into_iter().flatten().collect::<Vec<_>>()
  );
  assert_eq!(tools.calls(), ["item_0", "item_0.1"], "nothing is done twice");
}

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

fn begin_live(live: &Live, hold: &Arc<Hold>, letters: &Letterbox) -> mpsc::Receiver<Event> {
  let agent = Codex::new(Some(live.home()), live.folder.path()).with_endpoint(Endpoint {
    url: live.model.url.clone(),
    key: Secret::new("made-up"),
  });
  let mut turn = turn(&live.project());
  turn.instructions = "Our rules: be kind.".into();
  turn.tools = hold.clone();
  start_with_mail(Arc::new(agent), turn, letters.mail(), CancellationToken::new())
}

async fn goes_on_with_a_message(script: [Say; 4]) {
  let live = Live::new(script, []).await;
  let (tools, letters) = (Hold::new(), Letterbox::default());
  let mut events = begin_live(&live, &tools, &letters);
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
    // All that the model hears of the call that did not run. What this means stands in its instructions.
    assert_eq!(said.matches(r#""output":"aborted""#).count(), count, "{said}");
    let (ahead, _) = split(request);
    assert_eq!(going_on::count(&ahead, "is `aborted`"), 1, "{ahead:?}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_goes_on_with_a_message_only_when_a_script_is_over() {
  let call = Say::call("mcp__harness__hold", json!({}));
  let twice = "await tools.mcp__harness__hold({}); await tools.mcp__harness__hold({});";
  let left_running = vec![
    Say::Code(format!("// @exec: {{\"yield_time_ms\": 100}}\n{twice}")),
    Say::call("wait", json!({"cell_id": "1"})),
  ];
  let with_a_call = vec![Say::AtOnce(vec![call.clone(), Say::Code(twice.into())])];
  for (says, calls_before, asked_before) in [(left_running, 0, 2), (with_a_call, 1, 1)] {
    println!("{says:?}");
    let script = says.into_iter().chain([call.clone(), Say::text("Both.")]);
    let live = Live::new(script, []).await;
    let (tools, letters) = (Hold::new(), Letterbox::default());
    let mut events = begin_live(&live, &tools, &letters);
    for _ in 0..calls_before {
      tools.has_come().await;
      tools.let_go();
    }
    tools.has_come().await;
    until(|| live.model.asked().len() == asked_before).await;
    letters.put(7, "Also the tests.", Vec::new());
    tools.let_go();
    tools.let_go();
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let calls = tools.calls();
    assert_eq!(calls.len(), calls_before + 2, "{told:?}");
    let told = without_context(told);
    let [Told::Step(Step::Session(_)), told @ .., Told::Step(Step::Usage(spent))] = &told[..] else {
      panic!("{told:?}")
    };
    let behind = [Told::Took(7), Told::Step(text("Both."))];
    let expected: Vec<_> = calls.iter().flat_map(|call| hold(call)).chain(behind).collect();
    assert_eq!(told, expected);

    let asked = live.model.asked();
    let requests = asked.len() as u64;
    assert_eq!((spent.input, spent.output), (10 * requests, 5 * requests));
    let (last, before) = asked.split_last().unwrap();
    let says = |asked: &Asked, words: &str| asked.body["input"].to_string().contains(words);
    assert!(says(last, "Script completed") && says(last, "Also the tests."));
    assert!(!before.iter().any(|asked| says(asked, "Also the tests.")));
  }
}

#[tokio::test]
async fn codex_has_a_steered_message_within_a_second_while_its_command_takes_ten_minutes() {
  for is_in_a_script in [false, true] {
    let mut codex = Played::new().await;
    let letters = Letterbox::default();
    let tools = TenMinutes::of(&letters);
    let mut turn = turn(codex.folder());
    turn.tools = tools.clone();
    let mut events = start_with_mail(Arc::new(codex.agent()), turn, letters.mail(), CancellationToken::new());
    codex.begins().await;
    codex.takes("Fix the numbers.");
    if is_in_a_script {
      codex.begins_a_script();
      codex.tells_of_one_in_a_script("item_0").await;
    } else {
      codex.tells_of("item_0").await;
    }
    let answer = codex.makes().await;
    tools.has_begun().await;
    let since = Instant::now();
    letters.steer(7, "Also the tests.");
    let answer = read(answer).await;
    says_that_it_goes_on(answer["result"]["content"][0]["text"].as_str().unwrap());
    if is_in_a_script {
      codex.writes_down_what_came_of("item_0");
      codex.tells_what_came_of("item_0").await;
      codex.answers("script", "Script completed\nWall time 0.1 seconds\nOutput:\n".into());
    } else {
      codex.has_answer("item_0").await;
    }

    // It has called nothing more, and would think on without the message.
    codex.is_over().await;
    let prompt = codex.begins().await;
    assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
    assert_eq!(prompt, "Also the tests.", "the first request that goes on has it");
    let arguments = codex.arguments();
    assert!(
      arguments.trim_end().ends_with(&format!(" resume {CONVERSATION} -")),
      "{arguments}"
    );
    codex.takes("Also the tests.");
    codex.says_text("Both.").await;
    codex.is_done().await;
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let at = |wanted: &Told| told.iter().position(|told| told == wanted).unwrap();
    assert!(at(&Told::Took(7)) < at(&Told::Step(text("Both."))), "{told:?}");
    assert!(tools.goes_on());
  }
}
