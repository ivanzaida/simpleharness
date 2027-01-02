use futures_util::FutureExt;
use simpleharness_core::conversation::{Around, ChatError};
use simpleharness_core::tools::{ToolDefinition, Toolbox};
use simpleharness_link::chat::{Compacted, Goes};
use simpleharness_link::messages::Until;
use tokio_util::sync::CancellationToken;

use super::waiting::{Shown, until, waits};
use super::*;

const SUMMARY: &str = "1. The user wants the login fixed.\n2. Nothing was decided.";

fn by_codex() -> Begun {
  Begun {
    agent: "Codex".into(),
    account: "main".into(),
    model: None,
    effort: None,
  }
}

fn stands(compacted: &Compacted) -> &str {
  match compacted {
    Compacted::Memory(memory) => &memory.written.stands,
    other => panic!("{other:?}"),
  }
}

impl Window {
  async fn compact(&mut self, keep: &str, by: Answerer) -> Compacted {
    self.chat.compact(keep.into(), by).await.unwrap();
    self.compacted().await
  }

  async fn compacted(&mut self) -> Compacted {
    let entries = up_to(&mut self.watch, |what| matches!(what, What::Compacted(_))).await;
    match entries.last() {
      Some(Entry {
        what: What::Compacted(compacted),
        ..
      }) => compacted.clone(),
      other => panic!("{other:?}"),
    }
  }
}

fn answers(name: &str, words: &str) -> Part {
  does(vec![session(name), text(words)])
}

#[tokio::test]
async fn compact_has_the_agent_begin_anew_with_its_summary() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "I have fixed it."),
    does(vec![
      session("aside"),
      text("  1. The user wants the login fixed.\n"),
      text("2. Nothing was decided.\n"),
    ]),
    answers("s2", "It is still fixed."),
    answers("s2", "Yes."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  let compacted = window.compact("the numbers", by("Codex", &agent)).await;
  assert_eq!(stands(&compacted), SUMMARY);
  window.ask("And now?", by("Codex", &agent)).await;
  window.ask("Sure?", by("Codex", &agent)).await;

  let turns = agent.turns();
  assert_eq!(agent.sessions(), [None, Some("s1".into()), None, Some("s2".into())]);
  let aside: Vec<_> = turns.iter().map(|turn| turn.leaves_no_trace).collect();
  assert_eq!(aside, [false, true, false, false]);
  let request = &turns[1].prompt;
  assert!(
    request.contains("what the user has said about what to keep:\n\nthe numbers\n\n"),
    "{request}"
  );
  assert!(
    request.contains("## Where the work stands") && !request.contains("Fix the login"),
    "{request}"
  );
  let anew = &turns[2].prompt;
  assert!(
    anew.contains(&format!(
      "\n{SUMMARY}\n</memory>\n\nThis is the user's new message to you:\n\nAnd now?"
    )),
    "{anew}"
  );
  assert!(
    !anew.contains("I have fixed it") && anew.contains("<said>\nFix the login.\n</said>"),
    "{anew}"
  );
  assert_eq!(turns[3].prompt, "Sure?");
  assert_eq!(turns[2].parts.len(), 2);
  assert!(turns[2].parts[0].is_earlier && !turns[2].parts[1].is_earlier);

  let mut all = window.chat.watch(0);
  let entries = up_to(&mut all, |what| *what == What::Said("Sure?".into())).await;
  let story = story(&entries);
  let at = |wanted: &What| story.iter().position(|what| what == wanted).unwrap();
  let compacts = What::Compacts {
    by: by_codex(),
    keep: "the numbers".into(),
    alone: false,
  };
  assert!(
    at(&What::Said("Fix the login.".into())) < at(&compacts),
    "the chat keeps all of it"
  );
  assert!(
    matches!(story[at(&compacts) + 1], What::Compacted(Compacted::Memory(_))),
    "nothing of the turn is shown: {story:?}"
  );
  let listed = runner.chats.listed(window.chat.id()).await.unwrap();
  assert_eq!(listed.title, "Fix the login.");
}

#[tokio::test]
async fn compact_that_fails_changes_nothing() {
  let limit = || AgentError::AtLimit {
    agent: "Codex".into(),
    model: None,
    until: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(7)),
  };
  let calls = |count: usize| (0..count).map(|number| call(&format!("c{number}"), "read_file", "a.rs"));
  let no_summary = |compacted: Compacted| {
    let Compacted::Failed(Failure { kind, told }) = compacted else {
      panic!("{compacted:?}")
    };
    assert_eq!(kind, FailureKind::Other);
    assert_eq!(
      told.sentence,
      "Codex was asked for the memory of this chat and has written none that can be used."
    );
  };
  let at_limit = |compacted: Compacted| {
    let Compacted::Failed(failure) = compacted else {
      panic!("{compacted:?}")
    };
    assert_eq!(failure.kind, FailureKind::AtLimit { until: Some(7000) });
  };
  type Is = Box<dyn Fn(Compacted)>;
  let cases: [(Part, Is); 6] = [
    (fails(vec![text("1. The")], limit()), Box::new(at_limit)),
    (does(vec![]), Box::new(no_summary)),
    (does(vec![text(" \n")]), Box::new(no_summary)),
    (
      does([vec![text("I look first.")], calls(1).collect()].concat()),
      Box::new(no_summary),
    ),
    (hangs(calls(20).collect()), Box::new(no_summary)),
    (hangs(vec![text(&"x".repeat(70_000))]), Box::new(no_summary)),
  ];
  for (part, is) in cases {
    let runner = Runner::new().await;
    let mut window = Window::new(runner.chat().await, 0);
    let agent = Script::new([answers("s1", "Fixed."), part, answers("s1", "Yes.")]);
    window.ask("Fix the login.", by("Codex", &agent)).await;
    is(window.compact("", by("Codex", &agent)).await);
    window.ask("And now?", by("Codex", &agent)).await;
    assert_eq!(agent.sessions()[2], Some("s1".into()));
    assert_eq!(agent.prompts()[2], "And now?");
    let listed = runner.chats.listed(window.chat.id()).await.unwrap();
    assert_eq!(listed.ended, Some(Outcome::Done), "what the turn came to stays");
  }
}

#[tokio::test]
async fn compact_runs_no_tool_and_takes_what_is_written_after_that() {
  struct Counted(Mutex<u32>);
  impl Toolbox for Counted {
    fn definitions(&self) -> Vec<ToolDefinition> {
      vec![ToolDefinition {
        name: "write_file".into(),
        description: "Writes.".into(),
        parameters: json!({"type": "object"}),
      }]
    }

    fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
      *self.0.lock().unwrap() += 1;
      Box::pin(async { ToolAnswer::ok("done") })
    }
  }
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    does(vec![
      text("I look first."),
      call("c1", "write_file", "a.rs"),
      text(SUMMARY),
    ]),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  let tools = Arc::new(Counted(Mutex::default()));
  let answerer = Answerer {
    tools: tools.clone(),
    ..by("Codex", &agent)
  };
  assert_eq!(stands(&window.compact("", answerer).await), SUMMARY);
  let given = agent.turns()[1].tools.clone();
  assert_eq!(
    given.definitions()[0].name,
    "write_file",
    "the request begins as all others do"
  );
  let Step::ToolCall(call) = call("c2", "write_file", "a.rs") else {
    unreachable!()
  };
  let answer = given.call("Codex", call).await;
  assert!(
    answer.failed && answer.text.contains("no tool runs for that"),
    "{answer:?}"
  );
  assert_eq!(*tools.0.lock().unwrap(), 0);
}

#[tokio::test]
async fn compact_can_be_stopped_and_nothing_else_begins_meanwhile() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    hangs(vec![text("1. The")]),
    answers("s1", "Yes."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  let chat = window.chat.clone();
  let before = window.last;
  chat.compact(String::new(), by("Codex", &agent)).await.unwrap();
  assert_eq!(runner.chats.listed(chat.id()).await.unwrap().now, Now::Working);
  for refused in [
    chat.say(message("Now?"), by("Codex", &agent)).await,
    chat.compact(String::new(), by("Codex", &agent)).await,
    chat.go_back(before, Default::default(), None, |_| ()).await.map(drop),
  ] {
    assert!(matches!(refused, Err(ChatError::Working)), "{refused:?}");
  }
  in_time(chat.stop()).await;
  assert_eq!(window.compacted().await, Compacted::Stopped);
  assert_eq!(runner.chats.listed(chat.id()).await.unwrap().now, Now::Idle);
  window.ask("And now?", by("Codex", &agent)).await;
  assert_eq!(agent.prompts()[2], "And now?");
}

struct Stops(Arc<Chat>);

impl Around for Stops {
  fn forget_what_was_read(&self) {
    assert_eq!(self.0.stop().now_or_never(), None, "it waits for the end");
  }
}

#[tokio::test]
async fn compact_that_is_done_just_when_it_is_stopped_holds_back_what_waits() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let go = CancellationToken::new();
  let agent = Script::new([answers("s1", "Fixed."), until(&go, vec![text(SUMMARY)])]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  let chat = window.chat.clone();
  let answerer = Answerer {
    around: Arc::new(Stops(chat.clone())),
    ..by("Codex", &agent)
  };
  chat.compact(String::new(), answerer).await.unwrap();
  waits(&chat, "Then this.", "Codex").await;
  go.cancel();
  assert_eq!(stands(&window.compacted().await), SUMMARY);
  let mut shown = Shown::of(&chat);
  shown.until_waiting(&[("Then this.", Goes::NotSent(None))]).await;
}

#[tokio::test]
async fn compact_that_the_runner_has_not_survived_changes_nothing() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    hangs(vec![text("1. The")]),
    answers("s1", "Yes."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  let id = window.chat.id();
  window.chat.compact("a".into(), by("Codex", &agent)).await.unwrap();
  let has_begun = async {
    while agent.turns().len() < 2 {
      tokio::task::yield_now().await;
    }
  };
  in_time(has_begun).await;
  drop(window);
  let runner = runner.crash().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
  assert_eq!(window.compacted().await, Compacted::Interrupted);
  let listed = runner.chats.listed(id).await.unwrap();
  assert_eq!((listed.now, listed.ended), (Now::Idle, Some(Outcome::Done)));
  window.ask("And now?", by("Codex", &agent)).await;
  assert_eq!(
    (agent.sessions()[2].clone(), &*agent.prompts()[2]),
    (Some("s1".into()), "And now?")
  );
}

#[tokio::test]
async fn compact_has_all_agents_go_on_from_the_same_memory() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let codex = Script::new([answers("s1", "Codex has fixed it."), answers("s1", "Still.")]);
  let deep_seek = Script::new([answers("d", SUMMARY), answers("d1", "I know."), answers("d1", "Yes.")]);
  window.ask("Fix the login.", by("Codex", &codex)).await;
  // It has never been here, so it is told the chat first.
  assert_eq!(stands(&window.compact("", by("DeepSeek", &deep_seek)).await), SUMMARY);
  let request = &deep_seek.prompts()[0];
  assert!(
    request.contains("[User]\nFix the login.\n\n[Codex]\nCodex has fixed it.\n</chat>\n\n[This comes from the app"),
    "{request}"
  );
  window.ask("And now?", by("DeepSeek", &deep_seek)).await;
  window.ask("Codex?", by("Codex", &codex)).await;
  assert_eq!(codex.sessions(), [None, None], "it begins anew as well");
  let memory = |told: &str| {
    let (_, memory) = told.split_once("<memory>").unwrap();
    memory.split_once("</memory>").unwrap().0.to_owned()
  };
  let told = codex.prompts()[1].clone();
  assert_eq!(memory(&told), memory(&deep_seek.prompts()[1]));
  assert!(memory(&told).contains(SUMMARY) && told.contains("I know."), "{told}");
  assert!(!told.contains("Codex has fixed it"), "{told}");
}

#[tokio::test]
async fn compact_tells_what_was_said_since_when_the_agent_has_lost_its_conversation_again() {
  let lost = || AgentError::SessionLost { agent: "Codex".into() };
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    answers("aside", SUMMARY),
    answers("s2", "The second answer."),
    fails(vec![], lost()),
    answers("s3", "The third answer."),
    fails(vec![], lost()),
    fails(vec![], lost()),
    answers("aside", "All is well."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  window.compact("", by("Codex", &agent)).await;
  window.ask("Second?", by("Codex", &agent)).await;
  window.ask("Third?", by("Codex", &agent)).await;
  let told = &agent.prompts()[4];
  for part in [
    SUMMARY,
    "Here is what was said in this chat since then",
    "[User]\nSecond?\n\n[Codex]\nThe second answer.\n</chat>",
    "new message to you:\n\nThird?",
  ] {
    assert!(told.contains(part), "{part} is not in {told}");
  }
  assert!(!told.contains("Fixed."), "{told}");

  let tools = Arc::new(Views(Mutex::default()));
  let attempt = Answerer {
    tools: tools.clone(),
    ..by("Codex", &agent)
  };
  assert!(matches!(window.compact("", attempt).await, Compacted::Failed(_)));
  assert_eq!(*tools.0.lock().unwrap(), 1);
  let compacted = window.compact("", by("Codex", &agent)).await;
  assert_eq!(stands(&compacted), "All is well.");
  for asked in &agent.prompts()[6..=7] {
    assert!(
      asked.contains(SUMMARY) && asked.contains("The third answer.") && asked.contains("[This comes from the app")
    );
  }
}

#[tokio::test]
async fn compact_is_undone_by_going_back_and_goes_along_into_a_fork() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    answers("aside", SUMMARY),
    answers("s2", "The second answer."),
    answers("f1", "In the fork."),
    answers("s3", "Anew."),
  ]);
  let first = window.ask("Fix the login.", by("Codex", &agent)).await;
  window.compact("", by("Codex", &agent)).await;
  let second = window.ask("Second?", by("Codex", &agent)).await;
  let said = |entries: &[Entry]| {
    entries
      .iter()
      .find(|entry| matches!(entry.what, What::Said(_)))
      .unwrap()
      .number
  };

  let chat = window.chat.id();
  let through = Until::ThroughReply(first.last().unwrap().number);
  let begun = runner.chats.begin_from(chat, through).await.unwrap();
  let mut fork = runner.chats.chat(begun.chat.id).await.unwrap().watch(0);
  let copied = up_to(&mut fork, |what| matches!(what, What::GoesOnFrom { .. })).await;
  let has_summary = |entries: &[Entry]| entries.iter().any(|entry| matches!(entry.what, What::Compacted(_)));
  assert!(!has_summary(&copied), "it came after that reply");

  let begun = runner
    .chats
    .begin_from(chat, Until::BeforeMessage(said(&second)))
    .await
    .unwrap();
  let mut fork = Window::new(runner.chats.chat(begun.chat.id).await.unwrap(), 0);
  let entries = fork.ask("In a fork?", by("Codex", &agent)).await;
  assert!(!entries.is_empty());
  let told = &agent.prompts()[3];
  assert!(
    told.contains(SUMMARY) && !told.contains("Fixed.") && told.ends_with("In a fork?"),
    "{told}"
  );

  let before = said(&first);
  window
    .chat
    .go_back(before, Default::default(), None, |_| ())
    .await
    .unwrap();
  window.watch = window.chat.watch(0);
  window.ask("Fix it.", by("Codex", &agent)).await;
  assert_eq!(agent.prompts()[4], "Fix it.");
}

#[tokio::test]
async fn compact_leaves_what_has_failed_to_be_tried_again() {
  let broke = || AgentError::Failed(Told::said("It broke."));
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    answers("s1", "Fixed."),
    fails(vec![], broke()),
    answers("aside", SUMMARY),
    answers("s2", "Now it went well."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  window.ask("And the logout.", by("Codex", &agent)).await;
  window.compact("", by("Codex", &agent)).await;
  let request = &agent.prompts()[2];
  assert!(
    request.contains("[User]\nAnd the logout.\n"),
    "it had not heard that: {request}"
  );
  window.again(by("Codex", &agent)).await;
  let told = &agent.prompts()[3];
  assert!(
    told.ends_with(&format!("\n{SUMMARY}\n</memory>\n\nGo on where you stopped.")),
    "{told}"
  );
}

#[tokio::test]
async fn compact_needs_something_to_sum_up() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let nothing = window.chat.can_compact().await;
  assert!(matches!(nothing, Err(ChatError::NothingToCompact)), "{nothing:?}");
  let agent = Script::new([
    answers("s1", "Fixed."),
    answers("aside", SUMMARY),
    answers("s2", "Yes."),
  ]);
  window.ask("Fix the login.", by("Codex", &agent)).await;
  window.chat.can_compact().await.unwrap();
  window.compact("", by("Codex", &agent)).await;
  let again = window.chat.can_compact().await.unwrap_err();
  assert_eq!(
    again.to_string(),
    "Codex has compacted this chat already, and nothing was said since"
  );
  window.ask("And now?", by("Codex", &agent)).await;
  window.chat.can_compact().await.unwrap();
}

#[tokio::test]
async fn compact_forgets_the_conversation_that_nobody_goes_on_with() {
  use simpleharness_core::agent::ChatApi;
  use simpleharness_core::secret::Secret;

  use crate::support::model::{Model, Say};

  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let model = Model::start([
    Say::text("Fixed."),
    Say::text(SUMMARY),
    Say::text(""),
    Say::text("Yes."),
  ])
  .await;
  let api = ChatApi::new("DeepSeek", &model.url, Secret::new("a-key"));
  let api: Arc<dyn Agent> = Arc::new(api.with_sessions(runner.store.clone()));
  let deep_seek = || Answerer {
    agent: api.clone(),
    model: Some("a-model".into()),
    ..by("DeepSeek", &Script::new([]))
  };
  let kept = || -> Vec<String> {
    let look = runner.look();
    let mut find = look
      .prepare("SELECT message FROM api_message ORDER BY session, number")
      .unwrap();
    let rows = find.query_map([], |row| row.get(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
  };
  window.ask("Fix the login.", deep_seek()).await;
  in_time(window.chat.all_saved()).await;
  assert_eq!(kept().len(), 2);
  assert_eq!(stands(&window.compact("", deep_seek()).await), SUMMARY);
  in_time(window.chat.all_saved()).await;
  assert_eq!(kept(), Vec::<String>::new());
  let request = model.asked()[1].body["messages"].to_string();
  assert!(
    request.contains("Fix the login.") && request.contains("You write a part of it"),
    "{request}"
  );
  let failed = window.compact("", deep_seek()).await;
  assert!(matches!(failed, Compacted::Failed(_)), "{failed:?}");
  window.ask("And now?", deep_seek()).await;
  in_time(window.chat.all_saved()).await;
  let anew = model.asked()[3].body["messages"].to_string();
  assert!(
    anew.contains("The user wants the login fixed.") && !anew.contains("Fixed."),
    "{anew}"
  );
  assert!(
    !kept().iter().any(|message| message.contains("You write a part of it")),
    "{:?}",
    kept()
  );
}
