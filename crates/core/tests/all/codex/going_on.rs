use simpleharness_core::tools::Image;

use super::*;

const SECOND_TURN: &str = include_str!("../recordings/codex-0.164.0-second-turn.jsonl");
const SAVED: &str = include_str!("../recordings/codex-0.164.0-saved-conversation.jsonl");
const SUMMED_UP: &str = include_str!("../recordings/codex-0.164.0-summed-up.jsonl");
const OTHER_ACCOUNT: &str = include_str!("../recordings/codex-0.164.0-other-account.jsonl");
const GIF: &[u8] =
  b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

fn next_turn(workspace: &Path) -> Turn {
  Turn {
    session: Some(CONVERSATION.into()),
    ..turn(workspace)
  }
}

fn home_with(saved: &str) -> TempDir {
  let home = tempfile::tempdir().unwrap();
  save(home.path(), saved);
  home
}

fn is_lost(end: &End) -> bool {
  matches!(end, End::Failed(AgentError::SessionLost { agent }) if agent == "Codex")
}

#[tokio::test]
async fn codex_goes_on_with_a_conversation_and_counts_only_the_new_turn() {
  // Codex counts from the beginning of the conversation: 20 and 10 tokens after the second turn.
  let turn_of = |input, output| {
    Step::Usage(Usage {
      input,
      output,
      cached_input: 0,
      context_window: Some(1000),
    })
  };
  let later = SAVED.replace("\"input_tokens\":10,", "\"input_tokens\":13,");
  assert_ne!(later, SAVED);
  let cut_off = &SAVED[..SAVED.find("\"total_token_usage\"").unwrap() + 30];
  let stopped = SAVED.lines().next().unwrap();
  for (saved, spent) in [
    (SAVED.to_owned(), turn_of(10, 5)),
    (format!("{SAVED}{later}{cut_off}"), turn_of(7, 5)),
    (stopped.to_owned(), turn_of(20, 10)),
  ] {
    let home = home_with(&saved);
    let fake = Fake::new().says(&[SECOND_TURN.as_bytes()], 0);
    let (steps, end) = run(fake.agent_of(home.path()), next_turn(fake.folder.path())).await;
    assert_eq!(steps, [session(), text("Two."), spent]);
    assert!(matches!(end, End::Done), "{end:?}");
    let arguments = fake.arguments().unwrap();
    assert!(
      arguments.trim_end().ends_with(&format!(" resume {CONVERSATION} -")),
      "{arguments}"
    );
  }

  let fake = Fake::new().says(&[SECOND_TURN.as_bytes()], 0);
  let (steps, end) = run(fake.agent(), next_turn(fake.folder.path())).await;
  assert_eq!(steps, [session(), text("Two.")]);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_leaves_no_trace_only_if_it_is_told_so() {
  for (session, ends_with) in [
    (None, " -".to_owned()),
    (Some(CONVERSATION), format!(" fork {CONVERSATION} -")),
  ] {
    // The copy has another name.
    let copied = SECOND_TURN.replace(CONVERSATION, "019b4e2c-0000-7000-8000-000000000000");
    let fake = Fake::new().says(&[copied.as_bytes()], 0);
    let turn = Turn {
      session: session.map(Into::into),
      leaves_no_trace: true,
      ..turn(fake.folder.path())
    };
    let home = home_with(SAVED);
    let (steps, end) = run(fake.agent_of(home.path()), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert!(steps.contains(&text("Two.")), "{steps:?}");
    // A copy counts on from the 10 and 5 that the conversation had spent.
    let (input, output) = if session.is_some() { (10, 5) } else { (20, 10) };
    let spent = steps.iter().find_map(|step| match step {
      Step::Usage(usage) => Some((usage.input, usage.output)),
      _ => None,
    });
    assert_eq!(spent, Some((input, output)));
    let day = home.path().join("sessions/2026/12/22");
    let files = std::fs::read_dir(&day).unwrap().map(|file| file.unwrap().path());
    let texts = files.map(|file| std::fs::read_to_string(file).unwrap());
    let mut texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
    assert_eq!(texts.pop().as_deref(), Some(SAVED));
    assert!(texts.is_empty());
    let arguments = fake.arguments().unwrap();
    let arguments = arguments.trim_end();
    assert!(
      arguments.ends_with(&ends_with) && arguments.contains(" --ephemeral "),
      "{arguments}"
    );
  }
  let gone = "Error: thread/read: thread/read failed: thread not loaded: 01a2adca (code -32600)\n";
  let fake = Fake::new().with("errors.txt", gone);
  fake.script("", 1);
  let turn = Turn {
    leaves_no_trace: true,
    ..next_turn(fake.folder.path())
  };
  let (_, end) = run(fake.agent(), turn).await;
  assert!(is_lost(&end), "{end:?}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_leaves_no_trace_of_a_question_beside_its_conversation() {
  let live = Live::new([Say::text("I will."), Say::text("The plum."), Say::text("Yes.")], []).await;
  let first = Turn {
    prompt: "Remember the plum.".into(),
    ..turn(&live.project())
  };
  let (steps, _) = run(live.agent(), first.clone()).await;
  let (id, _) = comparable(steps);
  for (prompt, leaves_no_trace) in [("Sum up.", true), ("And now?", false)] {
    let turn = Turn {
      prompt: prompt.into(),
      session: Some(id.clone()),
      leaves_no_trace,
      ..first.clone()
    };
    let (_, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
  }
  let asked = live.model.asked();
  let said = |at: usize| split(&asked[at]).1;
  assert!(said(1).contains("Remember the plum.") && said(1).contains("Sum up."));
  assert!(said(2).contains("Remember the plum.") && said(2).contains("I will."));
  assert!(
    !said(2).contains("Sum up.") && !said(2).contains("The plum."),
    "{}",
    said(2)
  );

  let gone = Turn {
    session: Some("01a2adca-aa23-7563-b090-000000000000".into()),
    leaves_no_trace: true,
    ..first
  };
  let (_, end) = run(live.agent(), gone).await;
  assert!(is_lost(&end), "{end:?}");
}

fn counted(total: Value, last: Value) -> String {
  let info = json!({"total_token_usage": total, "last_token_usage": last, "model_context_window": 1000});
  let line = json!({"timestamp": "2026-12-22T17:06:37.179Z", "type": "event_msg", "payload": {"type": "token_count", "info": info}});
  format!("{line}\n")
}

fn writes_down(file: &str) -> String {
  let written = format!("rollout-2026-12-22T19-06-37-{CONVERSATION}.jsonl");
  here(
    &format!("type \"%~dp0{file}\">>\"%CODEX_HOME%\\sessions\\2026\\12\\22\\{written}\"\r\n"),
    &format!("cat \"$here/{file}\" >>\"$CODEX_HOME/sessions/2026/12/22/{written}\"\n"),
  )
  .to_owned()
}

#[tokio::test]
async fn codex_says_how_full_the_conversation_is() {
  let tokens =
    |input: u64, output: u64| json!({"input_tokens": input, "output_tokens": output, "total_tokens": input + output});
  let other = json!({"type": "event_msg", "payload": {"type": "agent_message", "message": "\"token_count\""}});
  let unknown = json!({"type": "event_msg", "payload": {"type": "token_count", "info": null}});
  for (written, expected) in [
    // Only the last request counts, for it had all of the conversation in it.
    (counted(tokens(30, 10), tokens(20, 5)), Some(25)),
    (
      counted(tokens(30, 10), tokens(20, 5)) + &counted(tokens(60, 20), tokens(30, 10)),
      Some(40),
    ),
    // Once Codex has shortened the conversation it writes only an estimate, in `total_tokens`.
    (
      counted(tokens(30, 10), json!({"input_tokens": 0, "total_tokens": 7})),
      Some(7),
    ),
    // When the conversation is too long, Codex puts the whole window in the place of the sum.
    (
      counted(
        json!({"input_tokens": 0, "total_tokens": 1000}),
        json!({"input_tokens": 0, "total_tokens": 985}),
      ),
      Some(1000),
    ),
    // `SAVED` ends at 15 tokens as well, so this is nothing new.
    (counted(tokens(30, 10), tokens(10, 5)), None),
    (format!("{other}\n{unknown}\nnot JSON \"token_count\"\n"), None),
  ] {
    let fake = Fake::new().with("more", &written).with("said", SECOND_TURN);
    for script in [
      writes_down("more") + &types("said"),
      types("said") + &writes_down("more"),
    ] {
      let home = home_with(SAVED);
      fake.script(&script, 0);
      let (steps, end) = run(fake.agent_of(home.path()), next_turn(fake.folder.path())).await;
      assert!(matches!(end, End::Done), "{end:?}");
      let numbers: Vec<_> = steps.iter().filter(|step| matches!(step, Step::Context(_))).collect();
      let expected: Vec<_> = expected.map(Step::Context).into_iter().collect();
      assert_eq!(numbers, expected.iter().collect::<Vec<_>>(), "{written}");
    }
  }
}

#[tokio::test]
async fn codex_says_that_it_has_summed_up() {
  let done = Step::SumsUp(SumsUp::Done);
  let words = saved_message("Codex writes \"compacted\" when it has summed up.");
  let both = SAVED.to_owned() + SUMMED_UP;
  for (before, written, expected) in [
    (SAVED, SUMMED_UP, vec![done.clone(), Step::Context(5782)]),
    (&both, SUMMED_UP, vec![done]),
    (&both, &words, vec![]),
  ] {
    let home = home_with(before);
    let fake = Fake::new().with("more", written).with("said", SECOND_TURN);
    fake.script(&(writes_down("more") + &types("said")), 0);
    let (steps, end) = run(fake.agent_of(home.path()), next_turn(fake.folder.path())).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let [first, said @ .., last, Step::Usage(_)] = &steps[..] else {
      panic!("{steps:?}")
    };
    assert_eq!((first, last), (&session(), &text("Two.")));
    assert_eq!(said, expected);
  }
}

#[tokio::test]
async fn codex_says_how_full_the_conversation_is_while_it_works() {
  let home = home_with(SAVED.lines().next().unwrap());
  let first = counted(json!({"input_tokens": 20}), json!({"total_tokens": 25}));
  let second = counted(json!({"input_tokens": 60}), json!({"total_tokens": 45}));
  let (half, rest) = second.split_at(second.len() - 9);
  let lines: Vec<_> = SECOND_TURN.lines().collect();
  let says =
    |text: &str| json!({"type": "item.completed", "item": {"type": "agent_message", "text": text}}).to_string();
  let fake = Fake::new()
    .with("first", &format!("\n{first}"))
    .with("half", half)
    .with("rest", rest)
    .with("begins", &format!("{}\n{}\n", lines[0], lines[1]))
    .with("one", &format!("{}\n", says("One.")))
    .with("two", &format!("{}\n", says("Two.")))
    .with("ends", &format!("{}\n", lines.last().unwrap()));
  let script = [
    types("begins"),
    writes_down("first"),
    types("one"),
    waits_for("heard-one"),
    writes_down("half"),
    types("two"),
    waits_for("heard-two"),
    writes_down("rest"),
    types("ends"),
  ];
  fake.script(&script.concat(), 0);

  let turn = turn(fake.folder.path());
  let mut events = start(Arc::new(fake.agent_of(home.path())), turn, CancellationToken::new());
  let mut said = Vec::new();
  loop {
    match next(&mut events).await {
      Event::Step(step) => {
        match &step {
          Step::Text(text) if text == "One." => fake.put("heard-one", ""),
          Step::Text(_) => fake.put("heard-two", ""),
          _ => {}
        }
        said.push(step);
      }
      Event::Took(message) => panic!("{message} was given to nobody"),
      Event::End(end) => {
        assert!(matches!(end, End::Done), "{end:?}");
        break;
      }
    }
  }
  let Some(Step::Usage(_)) = said.pop() else {
    panic!("{said:?}")
  };
  let expected = [
    session(),
    Step::Context(25),
    text("One."),
    text("\n\nTwo."),
    Step::Context(45),
  ];
  assert_eq!(said, expected);
}

pub async fn until(is_so: impl Fn() -> bool) {
  let waits = async {
    while !is_so() {
      sleep(Duration::from_millis(20)).await;
    }
  };
  timeout(Duration::from_secs(60), waits).await.expect("in time");
}

/// Codex says that a turn begins before it has written down what the person said. Whoever stops it then and goes on
/// with the conversation would have lost the message.
#[tokio::test]
async fn codex_names_a_conversation_once_the_message_is_in_it() {
  let (_, goes_on) = SECOND_TURN.split_once("\n{\"type\":\"turn.started\"}\n").unwrap();
  let begins = RECONNECTING.lines().take(3).collect::<Vec<_>>().join("\n") + "\n";
  let others = saved_message("# AGENTS.md instructions") + &saved_message("Fix the numbers, please.");
  let count = counted(json!({"input_tokens": 20}), json!({"total_tokens": 25}));
  for (before, id) in [
    (None, None),
    (
      Some(SAVED.to_owned() + &saved_message("Fix the numbers.")),
      Some(CONVERSATION),
    ),
  ] {
    let home = tempfile::tempdir().unwrap();
    if let Some(before) = before {
      save(home.path(), &before);
    }
    let fake = Fake::new().with("begins", &begins).with("goes-on", goes_on);
    let script = [types("begins"), waits_for("heard-it"), types("goes-on")];
    fake.script(&script.concat(), 0);
    let turn = Turn {
      session: id.map(Into::into),
      ..turn(fake.folder.path())
    };
    let mut events = start(Arc::new(fake.agent_of(home.path())), turn, CancellationToken::new());

    assert!(matches!(next(&mut events).await, Event::Step(Step::Retry { .. })));
    let mut is_quiet = async || timeout(Duration::from_millis(500), events.recv()).await.is_err();
    assert!(is_quiet().await, "it has said something before there was a message");
    save(home.path(), &others);
    assert!(is_quiet().await, "it has taken another message for that of the turn");
    save(home.path(), &(saved_message("Fix the numbers.\n") + &count));
    assert!(matches!(next(&mut events).await, Event::Step(step) if step == session()));
    assert!(matches!(next(&mut events).await, Event::Step(Step::Context(25))));

    fake.put("heard-it", "");
    assert!(matches!(next(&mut events).await, Event::Step(step) if step == text("Two.")));
    while matches!(next(&mut events).await, Event::Step(Step::Usage(_))) {}
  }
}

#[tokio::test]
async fn codex_begins_a_conversation_that_can_be_gone_on_with() {
  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  played(&fake).await;
  let arguments = fake.arguments().unwrap();
  assert!(
    !arguments.contains("--ephemeral") && !arguments.contains("resume"),
    "{arguments}"
  );

  let beginning = SECOND_TURN.lines().take(2).collect::<Vec<_>>().join("\n") + "\n";
  let fake = Fake::new().hangs_after(&beginning);
  let home = home_with(&saved_message("Fix the numbers."));
  let stop = CancellationToken::new();
  let agent = Arc::new(fake.agent_of(home.path()));
  let mut events = start(agent, turn(fake.folder.path()), stop.clone());
  assert!(matches!(next(&mut events).await, Event::Step(step) if step == session()));
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
}

#[tokio::test]
async fn codex_says_that_a_conversation_is_lost() {
  let resume = "WARNING: something that always comes\nError: thread/resume: thread/resume failed: ";
  for why in [
    format!("no rollout found for thread id {CONVERSATION} (code -32600)"),
    format!("session {CONVERSATION} is archived. Run `codex unarchive {CONVERSATION}` to unarchive it first."),
    "failed to read thread: thread-store internal error: failed to read session metadata C:\\a file".into(),
  ] {
    let fake = Fake::new().says(&[], 1).with("errors.txt", &format!("{resume}{why}\n"));
    let (steps, end) = run(fake.agent(), next_turn(fake.folder.path())).await;
    assert_eq!(steps, []);
    assert!(is_lost(&end), "{why}: {end:?}");
  }

  let tools = "required MCP servers failed to initialize: harness: handshaking failed";
  let busy = format!("thread {CONVERSATION} already has an active writer (code -32600)");
  for (why, expected) in [
    (tools, "could not connect to simpleharness's tools"),
    (&busy, "at work in this conversation"),
  ] {
    let fake = Fake::new().says(&[], 1).with("errors.txt", &format!("{resume}{why}\n"));
    let said = failure(run(fake.agent(), next_turn(fake.folder.path())).await.1);
    assert!(said.contains(expected), "{said}");
  }
}

/// Codex saves what the model thought in a form that only the same account can read.
#[tokio::test]
async fn codex_of_another_account_has_lost_the_conversation() {
  let fake = Fake::new().says(&[OTHER_ACCOUNT.as_bytes()], 1);
  let (_, end) = run(fake.agent(), next_turn(fake.folder.path())).await;
  assert!(is_lost(&end), "{end:?}");
  let said = failure(played(&fake).await.1);
  assert!(
    said.starts_with("Codex did not finish: The encrypted content"),
    "{said}"
  );
}

/// Codex begins a new conversation without a word when it does not take something for a number of one.
#[tokio::test]
async fn codex_does_not_begin_anew_where_it_should_go_on() {
  for id in [
    "",
    "not-a-number",
    "--last",
    "00000000-0000-0000-0000-00000000000g",
    "0-0-0-0-0",
  ] {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
    let turn = Turn {
      session: Some(id.into()),
      ..turn(fake.folder.path())
    };
    let (steps, end) = run(fake.agent(), turn).await;
    assert_eq!(steps, []);
    assert!(is_lost(&end), "{id}: {end:?}");
    assert_eq!(fake.arguments(), None, "it was started with {id}");
  }

  // It would go on for a minute if nobody stopped it.
  let other = SECOND_TURN.replace(CONVERSATION, "11111111-1111-1111-1111-111111111111");
  let fake = Fake::new().hangs_after(&other);
  let began = Instant::now();
  let (steps, end) = run(fake.agent(), next_turn(fake.folder.path())).await;
  assert_eq!(steps, []);
  assert!(is_lost(&end), "{end:?}");
  assert!(began.elapsed() < Duration::from_secs(30), "it was not stopped");
}

async fn during<T>(turn: impl FnOnce(&Path) -> Turn, look: impl FnOnce(&Fake) -> T) -> T {
  let said = "{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"a\"}}\n";
  let fake = Fake::new().hangs_after(said);
  let stop = CancellationToken::new();
  let mut events = start(Arc::new(fake.agent()), turn(fake.folder.path()), stop.clone());
  assert!(matches!(next(&mut events).await, Event::Step(Step::Text(_))));
  let seen = look(&fake);
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
  seen
}

/// Codex looks around by itself where it works.
#[tokio::test]
async fn codex_works_in_an_empty_folder_and_not_in_the_project() {
  for session in [None, Some(CONVERSATION.to_owned())] {
    let project = tempfile::tempdir().unwrap();
    let ask = |_: &Path| Turn {
      session,
      ..turn(project.path())
    };
    let look = |fake: &Fake| {
      let arguments = fake.arguments().unwrap();
      let name = project.path().file_name().unwrap().to_str().unwrap();
      assert!(!arguments.contains(name), "{arguments}");
      let (_, folder) = arguments.split_once(" -C ").unwrap();
      let folder = PathBuf::from(folder.split(" --").next().unwrap().trim_matches('"'));
      assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "{}", folder.display());
      folder
    };
    let folder = during(ask, look).await;
    assert!(!folder.exists(), "the folder is left after the turn");
  }
}

#[tokio::test]
async fn codex_gets_the_instructions_behind_those_of_the_model() {
  let told = |instructions: &'static str, model: &'static str, session: Option<String>| async move {
    let ask = |folder: &Path| Turn {
      instructions: instructions.into(),
      model: Some(model.into()),
      session,
      ..turn(folder)
    };
    let look = |fake: &Fake| {
      let file = fake.given("model_instructions_file");
      let arguments = fake.arguments().unwrap();
      assert!(!arguments.contains("Our rules"), "{arguments}");
      (std::fs::read_to_string(&file).unwrap(), file)
    };
    let (told, file) = during(ask, look).await;
    assert!(!file.exists(), "the instructions are left after the turn");
    told
  };
  assert_eq!(told("", "one", None).await, "You are one.\n");
  assert_eq!(told(" \n", "two", Some(CONVERSATION.into())).await, "You are two.\n");
  for session in [None, Some(CONVERSATION.to_owned())] {
    let told = told("Our rules: be kind.\n", "two", session).await;
    assert!(told.starts_with("You are two.\n\nOur rules: be kind.\n\n"), "{told}");
    assert!(told.contains("\n\nOnly the version"), "{told}");
  }
}

#[tokio::test]
async fn codex_does_not_begin_without_the_instructions_of_the_model() {
  let mut models = models();
  models["models"][0].as_object_mut().unwrap().remove("base_instructions");
  // Codex takes these rather than `base_instructions`.
  models["models"][1]["model_messages"] = json!({"instructions_template": "You are the newer two."});
  let fake = Fake::new()
    .says(&[TWO_CALLS.as_bytes()], 0)
    .with("models.json", &models.to_string());
  let said = failure(played(&fake).await.1);
  assert!(said.contains("what `one` is told"), "{said}");
  assert_eq!(fake.arguments(), None);
  let turn = Turn {
    model: Some("two".into()),
    ..turn(fake.folder.path())
  };
  assert!(matches!(run(fake.agent(), turn).await.1, End::Done));
}

#[tokio::test]
async fn codex_takes_an_effort_that_the_model_has() {
  let ask = |model: &str, effort: &str| {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
    let turn = Turn {
      model: Some(model.into()),
      effort: Some(effort.into()),
      ..turn(fake.folder.path())
    };
    async move { (run(fake.agent(), turn).await.1, fake.arguments()) }
  };
  let (end, arguments) = ask("one", "high").await;
  assert!(matches!(end, End::Done), "{end:?}");
  let arguments = arguments.unwrap().replace('"', "");
  assert!(arguments.contains("-c model_reasoning_effort=high "), "{arguments}");

  // Codex would send any word. `ultra` is one that it has, but it stands for sub-agents, which are turned off.
  for (model, effort, expected) in [
    (
      "one",
      "hihg",
      "Codex's model `one` has no effort `hihg`, only low, high.",
    ),
    (
      "one",
      "ultra",
      "Codex's model `one` has no effort `ultra`, only low, high.",
    ),
    (
      "two",
      "low",
      "Codex's model `two` leaves no choice of how long it thinks.",
    ),
  ] {
    let (end, arguments) = ask(model, effort).await;
    assert_eq!(failure(end), expected);
    assert_eq!(arguments, None);
  }

  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  played(&fake).await;
  let arguments = fake.arguments().unwrap();
  assert!(!arguments.contains("model_reasoning_effort"), "{arguments}");
}

pub fn picture(media_type: &str, bytes: &'static [u8]) -> Image {
  Image {
    media_type: media_type.into(),
    bytes: bytes.into(),
  }
}

#[tokio::test]
async fn codex_gets_pictures_as_files_that_go_with_the_turn() {
  let ask = |folder: &Path| Turn {
    images: vec![picture("image/png", b"first"), picture("image/jpeg", b"second")],
    ..next_turn(folder)
  };
  let look = |fake: &Fake| {
    let arguments = fake.arguments().unwrap();
    let names = arguments.split(" -i ").skip(1);
    let names = names.map(|rest| rest.split(' ').next().unwrap().to_owned());
    let names: Vec<_> = names.collect();
    assert_eq!(names.len(), 2, "{arguments}");
    // Codex tells the model this path as it stands here, and the name of the person must not be in it.
    assert!(names.iter().all(|name| name.starts_with("turn-")), "{names:?}");
    let files: Vec<_> = names.iter().map(|name| fake.file("turns").join(name)).collect();
    let bytes: Vec<_> = files.iter().map(|file| std::fs::read(file).unwrap()).collect();
    assert_eq!(bytes, [&b"first"[..], b"second"]);
    files
  };
  let files = during(ask, look).await;
  assert!(!files.iter().any(|file| file.exists()), "the pictures are left");
}

/// Codex would end with "No prompt provided via stdin."
#[tokio::test]
async fn codex_takes_a_picture_without_a_word() {
  let ask = |prompt: &str, images: Vec<Image>| {
    let fake = Fake::new().says(&[SECOND_TURN.as_bytes()], 0);
    let turn = Turn {
      prompt: prompt.into(),
      images,
      ..turn(fake.folder.path())
    };
    async move {
      let (_, end) = run(fake.agent(), turn).await;
      (end, std::fs::read_to_string(fake.file("prompt.txt")).unwrap())
    }
  };
  for prompt in ["", " \n\t"] {
    let (end, said) = ask(prompt, vec![picture("image/png", b"x")]).await;
    assert!(matches!(end, End::Done), "{prompt:?}: {end:?}");
    assert_eq!(said.trim(), "See the attached.");
  }
  let (_, said) = ask("  What is this?", vec![picture("image/png", b"x")]).await;
  assert_eq!(said.trim_end(), "  What is this?");
  let (end, _) = ask("", Vec::new()).await;
  assert!(matches!(end, End::Failed(_)), "{end:?}");
}

#[tokio::test]
async fn codex_says_that_it_cannot_look_at_a_picture() {
  for (model, kind, expected) in [
    ("one", "image/bmp", "a picture of the kind `image/bmp`"),
    ("two", "image/png", "`two` cannot look at pictures"),
  ] {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
    let turn = Turn {
      images: vec![picture(kind, b"x")],
      model: Some(model.into()),
      ..turn(fake.folder.path())
    };
    let said = failure(run(fake.agent(), turn).await.1);
    assert!(said.contains(expected), "{said}");
    assert_eq!(fake.arguments(), None);
  }
}

#[tokio::test]
async fn codex_tells_a_model_that_sees_nothing_of_earlier_pictures_in_words() {
  for (model, images, prompt, own) in [
    ("two", 0, Some("In words."), 0),
    ("two", 1, None, 1),
    ("one", 1, Some("With pictures."), 2),
  ] {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
    let turn = Turn {
      prompt: "With pictures.".into(),
      images: vec![picture("image/png", b"x"); 1 + images],
      in_words: Some(EarlierPicturesInWords {
        prompt: "In words.".into(),
        images: vec![picture("image/png", b"x"); images],
      }),
      model: Some(model.into()),
      ..turn(fake.folder.path())
    };
    let (_, end) = run(fake.agent(), turn).await;
    let Some(prompt) = prompt else {
      let said = failure(end);
      assert!(said.contains("`two` cannot look at pictures"), "{said}");
      continue;
    };
    assert!(matches!(end, End::Done), "{model}: {end:?}");
    let said = std::fs::read_to_string(fake.file("prompt.txt")).unwrap();
    assert_eq!(said.trim(), prompt);
    assert_eq!(fake.arguments().unwrap().matches(" -i ").count(), own);
  }
}

pub fn split(asked: &Asked) -> (Vec<String>, String) {
  let input = asked.body["input"].as_array().unwrap();
  let begins = input.iter().position(|item| item["role"] == "user").unwrap();
  let own = asked.body["instructions"].as_str().map(str::to_owned);
  let ahead = input[..begins].iter().map(Value::to_string);
  let conversation: String = input[begins..].iter().map(Value::to_string).collect();
  (own.into_iter().chain(ahead).collect(), conversation)
}

pub fn count(texts: &[String], words: &str) -> usize {
  texts.iter().filter(|text| text.contains(words)).count()
}

/// With every model, for what they are told reaches them in different ways.
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_goes_on_with_new_instructions() {
  for listed in listed_models() {
    let model = listed["slug"].as_str().unwrap();
    let live = Live::new([Say::text("I will."), Say::text("Sure.")], []).await;
    let first = Turn {
      prompt: "Remember the plum.".into(),
      instructions: "RULE-ONE".into(),
      model: Some(model.into()),
      effort: Some("low".into()),
      ..turn(&live.project())
    };
    let (steps, end) = run(live.agent(), first.clone()).await;
    assert!(matches!(end, End::Done), "{model}: {end:?}");
    let (id, steps) = comparable(steps);
    assert_eq!(steps, [text("I will."), without_cache(1)]);

    let second = Turn {
      prompt: "And the pear.".into(),
      instructions: "RULE-TWO".into(),
      effort: Some("high".into()),
      session: Some(id.clone()),
      ..first
    };
    let (steps, end) = run(live.agent(), second).await;
    assert!(matches!(end, End::Done), "{model}: {end:?}");
    assert_eq!(
      comparable(steps),
      (id, vec![text("Sure."), without_cache(1)]),
      "{model}"
    );

    let asked = live.model.asked();
    assert_eq!(asked.len(), 2);
    let its_own = json!(listed["base_instructions"]).to_string();
    let its_own = &its_own[1..200];
    for (asked, rule, effort) in [(&asked[0], "RULE-ONE", "low"), (&asked[1], "RULE-TWO", "high")] {
      let (ahead, conversation) = split(asked);
      let rules: Vec<_> = ahead.iter().filter(|text| text.contains("RULE-")).collect();
      assert_eq!(rules.len(), 1, "{model}: {ahead:?}");
      assert!(rules[0].contains(rule), "{model}: {rules:?}");
      assert_eq!(count(&ahead, its_own), 1, "{model}: the model's own instructions");
      assert!(!conversation.contains("RULE-"), "{model}: {conversation}");
      assert_eq!(asked.body["reasoning"]["effort"], effort, "{model}");
      assert_eq!(asked.body["model"], model);
    }
    let (_, conversation) = split(&asked[1]);
    let places = ["Remember the plum.", "I will.", "And the pear."].map(|said| conversation.find(said));
    assert!(
      places.iter().all(Option::is_some) && places.is_sorted(),
      "{model}: {conversation}"
    );
    assert_eq!(live.files(), [""; 0], "{model}");
  }
}

fn answer(number: u64, item: Value, input: u64, output: u64) -> Say {
  let usage = json!({"input_tokens": input, "output_tokens": output, "total_tokens": input + output});
  let response = format!("response_{number}");
  let events = [
    json!({"type": "response.created", "response": {"id": response}}),
    json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
    json!({"type": "response.completed", "response": {"id": response, "usage": usage}}),
  ];
  let events = events.map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()));
  Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces: vec![events.concat().into_bytes()],
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_says_how_full_the_conversation_is() {
  let call = json!({
    "type": "function_call", "id": "item_1", "call_id": "call_1", "namespace": "mcp__harness", "name": "read_file",
    "arguments": "{\"path\":\"a.txt\"}", "status": "completed",
  });
  let says = |text: &str| {
    json!({
      "type": "message", "id": "item_2", "role": "assistant", "status": "completed",
      "content": [{"type": "output_text", "text": text, "annotations": []}],
    })
  };
  let script = [
    answer(1, call, 900, 100),
    answer(2, says("One."), 1500, 20),
    answer(3, says("Two."), 2000, 30),
  ];
  let live = Live::new(script, [ToolAnswer::ok("read")]).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let place = |wanted: &Step| steps.iter().position(|step| step == wanted);
  let one = place(&text("One.")).unwrap();
  assert!(
    place(&Step::Context(1000)).is_some_and(|place| place < one),
    "{steps:?}"
  );
  assert!(place(&Step::Context(1520)).is_some(), "{steps:?}");

  let turn = Turn {
    session: Some(comparable(steps).0),
    ..turn(&live.project())
  };
  let (steps, end) = run(live.agent(), turn).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let numbers: Vec<_> = steps.iter().filter(|step| matches!(step, Step::Context(_))).collect();
  assert_eq!(numbers, [&Step::Context(2030)], "{steps:?}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_says_that_it_sums_up() {
  let call = json!({
    "type": "function_call", "id": "item_1", "call_id": "call_1", "namespace": "mcp__harness", "name": "read_file",
    "arguments": "{\"path\":\"a.txt\"}", "status": "completed",
  });
  let says = |text: &str| {
    json!({
      "type": "message", "id": "item_2", "role": "assistant", "status": "completed",
      "content": [{"type": "output_text", "text": text, "annotations": []}],
    })
  };
  let script = [
    answer(1, call, 5_000_000, 100),
    answer(2, says("All is well."), 1500, 20),
    answer(3, says("Done."), 2000, 30),
  ];
  let live = Live::new(script, [ToolAnswer::ok("read")]).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let place = |wanted: &Step| steps.iter().position(|step| step == wanted);
  let summed_up = place(&Step::SumsUp(SumsUp::Done)).unwrap();
  let answered = steps.iter().position(|step| matches!(step, Step::ToolResult { .. }));
  assert!(answered.unwrap() < summed_up, "{steps:?}");
  assert!(summed_up < place(&text("Done.")).unwrap(), "{steps:?}");
  let last = live.model.asked().pop().unwrap();
  assert!(split(&last).1.contains("All is well."));
}

/// Codex repeats the new model's instructions in the conversation, which nothing turns off. Those of the turn still
/// stand at the beginning, and they say that they count.
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_goes_on_with_another_model() {
  let listed = listed_models();
  let shown = listed.iter().filter(|model| model["visibility"] == "list");
  let mut shown = shown.map(|model| model["slug"].as_str().unwrap().to_owned());
  let models = [shown.next().unwrap(), shown.next().unwrap()];
  let live = Live::new([Say::text("I will."), Say::text("Sure."), Say::text("Yes.")], []).await;
  let mut session = None;
  for (model, rule) in [
    (&models[0], "RULE-ONE"),
    (&models[1], "RULE-TWO"),
    (&models[1], "RULE-THREE"),
  ] {
    let turn = Turn {
      instructions: rule.into(),
      model: Some(model.clone()),
      session: session.take(),
      ..turn(&live.project())
    };
    let (steps, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    session = Some(comparable(steps).0);
    let asked = live.model.asked();
    let asked = asked.last().unwrap();
    assert_eq!(asked.body["model"], **model);
    let (ahead, conversation) = split(asked);
    assert_eq!(count(&ahead, rule), 1, "{ahead:?}");
    assert_eq!(count(&ahead, "RULE-"), 1, "{ahead:?}");
    assert_eq!(count(&ahead, "Only the version of these instructions"), 1);
    assert!(!conversation.contains("RULE-ONE"), "{conversation}");
    assert!(!conversation.contains("RULE-THREE"), "{conversation}");
  }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_does_not_look_where_the_project_leads() {
  for lead in LEADS {
    let (file, _) = lead;
    let mut share = Share::open().await;
    let live = Live::new([Say::text("Hello."), Say::text("Hello again.")], []).await;
    share.lure(&live.project(), lead);
    let (steps, end) = run(live.agent(), turn(&live.project())).await;
    assert!(matches!(end, End::Done), "{file}: {end:?}");
    assert_eq!(share.came(), [""; 0], "{file}, in a new conversation");

    let (id, _) = comparable(steps);
    let next = Turn {
      session: Some(id.clone()),
      ..turn(&live.project())
    };
    let (steps, end) = run(live.agent(), next).await;
    assert!(matches!(end, End::Done), "{file}: {end:?}");
    let expected = vec![text("Hello again."), without_cache(1)];
    assert_eq!(comparable(steps), (id, expected));
    assert_eq!(share.came(), [""; 0], "{file}, in one that goes on");

    let asked = live.model.asked();
    assert!(split(&asked[1]).1.contains("Hello."), "it has forgotten");
    let around = live.folder.path().file_name().unwrap().to_str().unwrap();
    for asked in asked {
      let said = format!("{:?} {}", asked.headers, asked.body);
      assert!(!said.contains(around), "{said}");
    }
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_is_as_harmless_when_it_goes_on() {
  let look = Say::Code("text(Object.keys(tools).join())".into());
  let write = Say::call("exec_command", json!({"cmd": "echo x > own.txt"}));
  let edits = Say::call("mcp__harness__edit_file", edit());
  let script = [Say::text("I will."), look, write, edits, Say::text("Done.")];
  let live = Live::new(script, [ToolAnswer::ok("Changed.")]).await;
  std::fs::write(live.project().join("AGENTS.md"), "from-the-files").unwrap();
  let (steps, _) = run(live.agent(), turn(&live.project())).await;
  let turn = Turn {
    session: Some(comparable(steps).0),
    ..turn(&live.project())
  };
  let (steps, end) = run(live.agent(), turn).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = [
    call("item_0", "edit_file", edit()),
    result("item_0", ToolAnswer::ok("Changed.")),
    text("Done."),
    without_cache(4),
  ];
  assert_eq!(comparable(steps).1, expected);
  assert_eq!(live.server.calls(), [("edit_file".into(), edit())]);
  assert_eq!(live.files(), ["AGENTS.md"]);

  let asked = live.model.asked();
  let mut harmless = BTreeSet::from(HARMLESS.map(str::to_owned));
  harmless.extend(["exec".to_owned(), "wait".into()]);
  assert_eq!(offered(&asked[1])[0], harmless);
  harmless.retain(|name| !["exec", "wait"].contains(&name.as_str()));
  let inside = told(&asked[2]);
  let inside = inside.lines().last().unwrap().split(',').map(str::to_owned);
  assert_eq!(inside.collect::<BTreeSet<_>>(), harmless);
  assert_eq!(told(&asked[3]), "unsupported call: exec_command");
  for asked in &asked {
    let said = asked.body.to_string();
    assert!(!said.contains("from-the-files"), "{said}");
  }
}

/// With this effort Codex tells the model to keep its turn open for hours and to sleep between two looks at something.
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_persistent_does_not_outlast_its_turn_or_wake_itself() {
  let listed = listed_models();
  let has_it = |model: &&Value| {
    let mut efforts = model["supported_reasoning_levels"].as_array().unwrap().iter();
    efforts.any(|level| level["effort"] == "persistent")
  };
  let Some(model) = listed.iter().find(has_it) else {
    assert!(!is_from_178_on(), "no model has it any more, so this shows nothing");
    return;
  };
  let script = ["The answer.", "Another one.", "One too many."].map(Say::text);
  let live = Live::new(script, []).await;
  let with = |effort: &str, session| Turn {
    model: model["slug"].as_str().map(Into::into),
    effort: Some(effort.into()),
    session,
    ..turn(&live.project())
  };
  let (steps, end) = run(live.agent(), with("persistent", None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let (session, steps) = comparable(steps);
  assert_eq!(steps, [text("The answer."), without_cache(1)]);
  let (steps, end) = run(live.agent(), with("low", Some(session))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(comparable(steps).1, [text("Another one."), without_cache(1)]);

  let asked = live.model.asked();
  let [persistent, after] = &asked[..] else {
    panic!("asked {} times", asked.len())
  };
  let mut harmless = BTreeSet::from(HARMLESS.map(str::to_owned));
  harmless.extend(["exec".to_owned(), "wait".into()]);
  assert_eq!(offered(after)[0], harmless);
  // It only reads the time. Beside it there would be one that sleeps.
  harmless.insert("clock__curr_time".into());
  assert_eq!(offered(persistent)[0], harmless);
  assert!(persistent.body.to_string().contains("You are now in persistent mode"));
  assert_eq!(after.body["reasoning"]["effort"], "low");
  assert!(
    after
      .body
      .to_string()
      .contains("persistent-mode instructions no longer apply")
  );
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_does_not_go_on_with_a_setting_it_does_not_know() {
  let path = script_for_codex(WITH_ANOTHER_SETTING);
  let live = Live::new([Say::text("I will."), Say::text("With other settings.")], []).await;
  let (steps, _) = run(live.agent(), turn(&live.project())).await;
  let turn = Turn {
    session: Some(comparable(steps).0),
    ..turn(&live.project())
  };
  let (steps, end) = run(live.agent().with_path(path.path()), turn).await;
  assert_eq!(steps, []);
  let said = failure(end);
  assert!(
    said.contains("did not begin") && said.contains("no_such_setting"),
    "{said}"
  );
  assert_eq!(live.model.asked().len(), 1, "the model was asked all the same");
}

#[derive(Clone, Copy, Debug)]
enum Moment {
  Named,
  Asked,
  Working,
  Waiting,
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_goes_on_after_a_stop() {
  let read = "await tools.mcp__harness__read_file({path: 'b.txt'});";
  let pause = |time: u32| format!("await new Promise(done => setTimeout(done, {time}));");
  let denied = |which| ToolAnswer::failed(format!("The user said no to this call: not the {which}"));
  for (moment, is_first) in [Moment::Named, Moment::Asked, Moment::Working, Moment::Waiting]
    .into_iter()
    .flat_map(|moment| [(moment, true), (moment, false)])
  {
    let never = CancellationToken::new();
    let late = match moment {
      Moment::Named | Moment::Asked => vec![Say::after(&never, Say::text("Here I am."))],
      Moment::Working => vec![Say::AtOnce(vec![
        Say::call("mcp__harness__read_file", json!({"path": "a.txt"})),
        Say::Code(format!("{read}{}", pause(60_000))),
      ])],
      Moment::Waiting => vec![
        Say::Code(format!(
          "// @exec: {{\"yield_time_ms\": 100}}\n{read}{}{read}{}",
          pause(1000),
          pause(60_000)
        )),
        Say::call("wait", json!({"cell_id": "1"})),
      ],
    };
    let before = (!is_first).then(|| Say::text("Hello."));
    let script = before.into_iter().chain(late).chain([Say::text("Here I am.")]);
    let live = Live::new(script, ["first", "second"].map(denied)).await;
    let mut stopped = turn(&live.project());
    if !is_first {
      let mut before = turn(&live.project());
      before.prompt = "Hello?".into();
      stopped.session = Some(comparable(run(live.agent(), before).await.0).0);
    }
    let asked_before = live.model.asked().len();

    let stop = CancellationToken::new();
    let mut events = start(Arc::new(live.agent()), stopped, stop.clone());
    let Event::Step(Step::Session(session)) = next(&mut events).await else {
      panic!("no session")
    };
    match moment {
      Moment::Named => {}
      Moment::Asked => until(|| live.model.asked().len() > asked_before).await,
      Moment::Working | Moment::Waiting => {
        for _ in 0..2 {
          while !matches!(next(&mut events).await, Event::Step(Step::ToolResult { .. })) {}
        }
      }
    }
    stop.cancel();
    while let Some(event) = events.recv().await {
      assert!(!matches!(event, Event::End(End::Done | End::Failed(_))), "{event:?}");
    }

    never.cancel();
    let turn = Turn {
      prompt: "Go on.".into(),
      session: Some(session),
      ..turn(&live.project())
    };
    let (steps, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(comparable(steps).1, [text("Here I am."), without_cache(1)]);
    let asked = live.model.asked();
    let (_, conversation) = split(asked.last().unwrap());
    let count = |words: &str| conversation.matches(words).count();
    let counts = [count("Fix the numbers."), count("Go on.")];
    assert_eq!(counts, [1; 2], "{moment:?}, the first turn: {is_first}: {conversation}");
    // The instructions say what the model has to make of this. Of what was denied within a script it hears nothing.
    let heard = [
      r#""output":"aborted""#,
      "Script running with cell ID 1",
      "not the first",
      "not the second",
    ];
    let expected = match moment {
      Moment::Named | Moment::Asked => [0; 4],
      Moment::Working => [1, 0, 1, 0],
      Moment::Waiting => [1, 1, 0, 0],
    };
    assert_eq!(heard.map(count), expected, "{moment:?}: {conversation}");
    assert_eq!(count("read_file") > 0, expected[0] > 0, "{conversation}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_has_lost_what_is_not_in_the_account() {
  let refusal = json!({"error": {
    "message": "The encrypted content gAAA could not be verified. Reason: Encrypted content could not be decrypted.",
    "type": "invalid_request_error", "code": "invalid_encrypted_content",
  }});
  let refusal = Say::Raw {
    status: 400,
    headers: vec![("content-type", "application/json".into())],
    pieces: vec![refusal.to_string().into_bytes()],
  };
  let live = Live::new([Say::text("I will."), refusal], []).await;
  let (steps, _) = run(live.agent(), turn(&live.project())).await;
  let turn = Turn {
    session: Some(comparable(steps).0),
    ..turn(&live.project())
  };
  let (_, end) = run(live.agent(), turn.clone()).await;
  assert!(is_lost(&end), "{end:?}");

  let other = Live::new([Say::text("What plum?")], []).await;
  let (steps, end) = run(other.agent(), turn.clone()).await;
  assert_eq!(steps, []);
  assert!(is_lost(&end), "{end:?}");
  assert!(other.model.asked().is_empty(), "the model was asked all the same");

  std::fs::remove_dir_all(live.home().join("sessions")).unwrap();
  let (steps, end) = run(live.agent(), turn).await;
  assert_eq!(steps, []);
  assert!(is_lost(&end), "{end:?}");
  assert_eq!(live.model.asked().len(), 2);
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_shows_the_model_pictures() {
  let live = Live::new([Say::text("Red."), Say::text("Red again.")], []).await;
  let ask = |prompt: &str, session| Turn {
    prompt: prompt.into(),
    images: vec![picture("image/gif", GIF), picture("image/gif", GIF)],
    session,
    ..turn(&live.project())
  };
  let (steps, _) = run(live.agent(), ask("Which colour?", None)).await;
  let (_, end) = run(live.agent(), ask("", Some(comparable(steps).0))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  for (turns, asked) in (1..).zip(live.model.asked()) {
    let said = asked.body.to_string();
    assert_eq!(said.matches("\"input_image\"").count(), 2 * turns, "{said}");
    assert_eq!(said.matches("data:image/png;base64,").count(), 2 * turns, "{said}");
    assert!(said.contains("picture-1.gif") && !said.contains("AppData"), "{said}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_shows_the_model_the_pictures_of_what_failed() {
  let failed = ToolAnswer {
    images: vec![picture("image/gif", GIF)],
    ..ToolAnswer::failed("It failed after this.")
  };
  let [reads, _] = direct_calls();
  let live = Live::new([reads, Say::text("I see it.")], [failed]).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let is_failed = |step: &Step| matches!(step, Step::ToolResult { answer, .. } if answer.failed);
  assert!(steps.iter().any(is_failed), "{steps:?}");
  let asked = live.model.asked();
  let output = &asked[1].body["input"].as_array().unwrap().last().unwrap()["output"];
  let output = output.to_string();
  assert!(output.contains("It failed after this."), "{output}");
  assert_eq!(output.matches("\"input_image\"").count(), 1, "{output}");
}
