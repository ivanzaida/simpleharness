use simpleharness_core::conversation::{Around, Cover};
use simpleharness_link::chat::SuggestionStage as Stage;
use simpleharness_link::commands::{Command as Picked, Whose};
use simpleharness_link::messages::Until;
use simpleharness_link::turn::Usage;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::memory::{Secrets, WINDOW, WRITTEN, is_over, makes_room, writes};
use super::picked::codex;
use super::waiting::until as waits_for;
use super::*;
use crate::support::clock::Played;

const WORDS: &str = "Commit this and push";
const ASKS: &str = "What will the user most likely want to write next in this chat?";

fn used(input: u64, cached_input: u64) -> Step {
  Step::Usage(Usage {
    input,
    cached_input,
    output: 10,
    context_window: None,
  })
}

fn replies(cached_input: u64) -> Part {
  does(vec![session("s"), text("Done."), used(1000, cached_input)])
}

fn answers(words: &str, cached_input: u64) -> Part {
  does(vec![session("aside"), text(words), used(1000, cached_input)])
}

struct Asking {
  chat: Arc<Chat>,
  watch: Watch,
  agent: Arc<Script>,
}

impl Asking {
  async fn new(runner: &Runner, parts: impl IntoIterator<Item = Part>) -> Self {
    let chat = runner.chat().await;
    Self {
      watch: chat.watch(0),
      agent: Script::new(parts),
      chat,
    }
  }

  async fn say(&mut self, words: &str) {
    let by = by("Codex", &self.agent);
    self.chat.say(message(words), by).await.unwrap();
    to_the_end(&mut self.watch).await;
  }

  fn stage(&self) -> Option<Stage> {
    self.chat.suggestion().map(|suggestion| suggestion.stage)
  }

  fn reply(&self) -> u64 {
    self.chat.suggestion().unwrap().reply
  }

  async fn begins(&self, reply: u64) -> bool {
    self.chat.begins_suggestion(reply).await.unwrap().is_some()
  }

  async fn asks(&self) -> Option<JoinHandle<()>> {
    self.asks_of(by("Codex", &self.agent)).await
  }

  async fn asks_with(&self, secrets: Result<(), String>) -> Option<JoinHandle<()>> {
    let by = Answerer {
      around: Arc::new(Secrets(secrets)),
      ..by("Codex", &self.agent)
    };
    self.asks_of(by).await
  }

  async fn asks_of(&self, by: Answerer) -> Option<JoinHandle<()>> {
    let due = self.chat.begins_suggestion(self.reply()).await.unwrap()?;
    let chat = self.chat.clone();
    let offered = by.tools.definitions();
    Some(tokio::spawn(
      async move { chat.asks_for_suggestion(due, by, offered).await },
    ))
  }

  fn had_the_whole_chat(&self) -> bool {
    self.agent.turns().pop().unwrap().session.is_some()
  }

  async fn gets_with_secrets(&self) -> Option<Stage> {
    let asked = self.asks_with(Ok(())).await.expect("nothing is against it");
    in_time(asked).await.unwrap();
    self.stage()
  }

  async fn gets(&self) -> Option<Stage> {
    in_time(self.asks().await.expect("nothing is against it"))
      .await
      .unwrap();
    self.stage()
  }
}

fn words(words: &str) -> Option<Stage> {
  Some(Stage::Words(words.into()))
}

#[tokio::test]
async fn suggestion_is_asked_of_the_session_with_all_that_the_chat_has() {
  let runner = Runner::new().await;
  let parts = [replies(900), replies(900), answers(WORDS, 900)];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.chat.all_saved().await;
  let before = runner.last_saved(&asking.chat);
  assert_eq!(asking.gets().await, words(WORDS));

  let turns = asking.agent.turns();
  let (last, request) = (&turns[1], &turns[2]);
  assert_eq!(request.session.as_deref(), Some("s"));
  assert!(request.leaves_no_trace && request.prompt.contains(ASKS));
  let claims_nothing =
    "Never let the user claim that they have done, run, seen or decided something outside of this chat";
  assert!(request.prompt.contains(claims_nothing), "{}", request.prompt);
  assert_eq!(
    (&request.model, &request.effort, &request.instructions),
    (&last.model, &last.effort, &last.instructions)
  );
  let names = |turn: &Turn| {
    let tools = turn.tools.definitions().into_iter();
    tools.map(|tool| tool.name).collect::<Vec<_>>()
  };
  assert_eq!(names(request), names(last));
  let call = ToolCall {
    id: "1".into(),
    tool: "read_file".into(),
    arguments: json!({}),
  };
  assert!(request.tools.call("Codex", call).await.failed);
  asking.chat.all_saved().await;
  assert_eq!(runner.last_saved(&asking.chat), before, "it stands in no chat");
  let spent = asking.chat.spent_on_suggestions();
  assert_eq!((spent.requests, spent.input, spent.output), (1, 1000, 10));
}

#[tokio::test]
async fn suggestion_after_a_memory_in_the_turn_is_asked_of_the_session_only_if_that_came_from_the_cache() {
  for (cached, session_of_request) in [(900, Some("s2")), (0, None)] {
    let runner = Runner::new().await;
    let fills = part(async |steps: Steps| {
      for step in [session("s"), used(1000, 900), Step::Context(900)] {
        steps.send(step).await;
      }
      makes_room(&steps).await;
      Ok(())
    });
    let rest = does(vec![session("s2"), text("Done."), used(1000, cached)]);
    let parts = [replies(900), fills, writes(WRITTEN), rest, answers(WORDS, 900)];
    let mut asking = Asking::new(&runner, parts).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    assert_eq!(asking.gets().await, words(WORDS));
    let turns = asking.agent.turns();
    assert_eq!(turns[3].session, None, "it goes on from the memory");
    assert_eq!(turns[4].session.as_deref(), session_of_request, "{cached}");
  }
}

#[tokio::test]
async fn suggestion_is_still_asked_for_after_a_memory_of_the_app_behind_the_reply() {
  let runner = Runner::new().await;
  let fits = Usage {
    input: 1000,
    cached_input: 900,
    context_window: Some(WINDOW),
    ..Usage::default()
  };
  let full = does(vec![session("s"), text("Done."), Step::Context(900), Step::Usage(fits)]);
  let parts = [replies(900), full, writes(WRITTEN), answers(WORDS, 0)];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  let by_app = by("Codex", &asking.agent);
  asking.chat.say(message("And now?"), by_app).await.unwrap();
  up_to(&mut asking.watch, is_over).await;
  assert_eq!(asking.stage(), Some(Stage::Wanted));
  assert_eq!(asking.gets().await, words(WORDS));
  let request = &asking.agent.turns()[3];
  assert_eq!(request.session, None, "that of the reply is not gone on with any more");
  assert!(request.prompt.contains("And now?"), "{}", request.prompt);
}

#[tokio::test]
async fn suggestion_comes_from_the_second_reply_on_and_once_for_each() {
  let runner = Runner::new().await;
  let parts = [replies(900), replies(900), answers("NONE", 900)];
  let mut asking = Asking::new(&runner, parts).await;
  assert_eq!(asking.stage(), None);
  asking.say("Fix it.").await;
  assert_eq!(asking.stage(), Some(Stage::Wanted));
  assert!(!asking.begins(asking.reply()).await);
  assert_eq!(asking.stage(), None);

  asking.say("And now?").await;
  let reply = asking.reply();
  assert!(!asking.begins(reply - 1).await, "of another reply");
  let (one, other) = tokio::join!(asking.asks(), asking.asks());
  assert!(one.is_some() != other.is_some(), "of two windows one asks");
  in_time(one.or(other).unwrap()).await.unwrap();
  assert_eq!(asking.stage(), None);
  assert!(!asking.begins(reply).await);
}

#[tokio::test]
async fn suggestion_later_than_ten_minutes_after_the_reply_gets_only_the_end_of_the_chat() {
  for (minutes, has_all) in [(10, true), (11, false), (600, false)] {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let clock = Played::anywhere();
    let chats = Chats::open_with(store.clone(), clock.clone()).await.unwrap();
    let runner = Runner { store, chats, folder };
    let mut asking = Asking::new(&runner, [replies(900), replies(900), answers(WORDS, 900)]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    let reply = asking.reply();
    clock.passes(minutes);
    assert_eq!(asking.gets().await, words(WORDS), "{minutes}");
    assert_eq!(asking.had_the_whole_chat(), has_all, "{minutes}");
    assert!(!asking.begins(reply).await, "it was asked for once");
  }
}

#[tokio::test]
async fn suggestion_is_there_again_after_a_restart_and_goes_with_the_next_message() {
  let runner = Runner::new().await;
  let parts = [replies(900), replies(900), answers(WORDS, 900)];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.gets().await;
  let (id, kept) = (asking.chat.id(), asking.chat.suggestion());
  let copy = runner
    .chats
    .begin_from(id, Until::ThroughReply(asking.reply()))
    .await
    .unwrap()
    .chat
    .id;
  assert_eq!(runner.chats.chat(copy).await.unwrap().suggestion(), None);
  drop(asking);

  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(chat.suggestion(), kept);
  let agent = Script::new([hangs(vec![session("s")])]);
  chat.say(message("Yes."), by("Codex", &agent)).await.unwrap();
  assert_eq!(chat.suggestion(), None);
  chat.stop().await;
  assert_eq!(chat.suggestion(), None, "it was stopped");
}

#[tokio::test]
async fn suggestion_that_nobody_has_asked_for_waits_after_a_restart_for_the_next_reply() {
  let runner = Runner::new().await;
  let mut asking = Asking::new(&runner, [replies(900), replies(900)]).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  let (id, reply) = (asking.chat.id(), asking.reply());
  drop(asking);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(chat.suggestion(), None, "what was hidden by then is not known");
  assert!(chat.begins_suggestion(reply).await.unwrap().is_none());
  let mut asking = Asking {
    watch: chat.watch(chat.newest()),
    agent: Script::new([replies(900), answers(WORDS, 900)]),
    chat,
  };
  asking.say("Go on.").await;
  assert_eq!(asking.gets().await, words(WORDS));
}

#[tokio::test]
async fn suggestion_on_its_way_ends_with_the_first_letter_and_with_a_turn() {
  for is_written in [true, false] {
    let runner = Runner::new().await;
    let goes = CancellationToken::new();
    let late = waits_for(&goes, vec![text(WORDS)]);
    let mut asking = Asking::new(&runner, [replies(900), replies(900), late, replies(900)]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    let asked = asking.asks().await.unwrap();
    assert_eq!(asking.stage(), Some(Stage::OnItsWay));
    in_time(async {
      while asking.agent.turns().len() < 3 {
        tokio::task::yield_now().await;
      }
    })
    .await;
    match is_written {
      true => {
        asking.chat.stops_suggestion();
        assert_eq!(asking.stage(), None);
      }
      false => {
        asking.say("Go on.").await;
        assert_eq!(asking.stage(), Some(Stage::Wanted), "of the next reply");
      }
    }
    let stands = asking.stage();
    goes.cancel();
    in_time(asked).await.unwrap();
    assert_eq!(asking.stage(), stands, "what still came is thrown away");
    assert_eq!(asking.chat.spent_on_suggestions().requests, 1);
  }
}

#[tokio::test]
async fn suggestion_that_calls_a_tool_is_paid_for_and_held_to_the_cache() {
  let calls = |cached| {
    let calls = vec![text("I look."), call("1", "read_file", "a.rs"), used(1000, cached)];
    does(calls)
  };
  for (cached, has_all) in [(900, true), (0, false)] {
    let runner = Runner::new().await;
    let parts = [
      replies(900),
      replies(900),
      calls(cached),
      replies(900),
      answers(WORDS, 900),
    ];
    let mut asking = Asking::new(&runner, parts).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    assert_eq!(asking.gets().await, None, "no word before a call is one of the person");
    let spent = asking.chat.spent_on_suggestions();
    assert_eq!((spent.requests, spent.input, spent.cached_input), (1, 1000, cached));
    asking.say("Go on.").await;
    assert_eq!(asking.gets().await, words(WORDS));
    assert_eq!(asking.had_the_whole_chat(), has_all, "{cached}");
  }
}

#[tokio::test]
async fn suggestion_can_come_after_a_call_that_was_refused_unless_it_had_only_the_end() {
  for (cached, comes) in [(900, words(WORDS)), (0, None)] {
    let runner = Runner::new().await;
    let calls = does(vec![call("1", "read_file", "a.rs"), text(WORDS), used(1000, cached)]);
    let mut asking = Asking::new(&runner, [replies(cached), replies(cached), calls]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    assert_eq!(asking.gets().await, comes, "{cached}");
  }
}

#[tokio::test]
async fn suggestions_get_only_the_end_after_three_of_which_nobody_knows_the_price() {
  let broken = || fails(vec![text(WORDS)], AgentError::Failed(Told::said("no")));
  let runner = Runner::new().await;
  let mut parts = vec![replies(900)];
  for request in [broken(), broken(), answers(WORDS, 900), broken(), broken(), broken()] {
    parts.extend([replies(900), request]);
  }
  parts.extend([replies(900), answers(WORDS, 0)]);
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  for comes in [None, None, words(WORDS), None, None, None] {
    asking.say("And now?").await;
    assert_eq!(asking.gets().await, comes);
  }
  assert_eq!(asking.chat.spent_on_suggestions().requests, 6);
  assert!(asking.had_the_whole_chat());
  asking.say("Go on.").await;
  assert_eq!(asking.gets().await, words(WORDS));
  assert!(!asking.had_the_whole_chat());
}

#[tokio::test]
async fn suggestion_that_takes_too_long_is_none() {
  let thinks_on = part(async |steps: Steps| {
    loop {
      steps.send(Step::Thought("Hm. ".into())).await;
    }
  });
  for last in [hangs(vec![text(WORDS)]), thinks_on] {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let clock = Played::anywhere();
    let chats = Chats::open_with(store.clone(), clock.clone()).await.unwrap();
    let runner = Runner { store, chats, folder };
    let mut asking = Asking::new(&runner, [replies(900), replies(900), last]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    let asked = asking.asks().await.unwrap();
    assert_eq!(asking.stage(), Some(Stage::OnItsWay));
    in_time(async {
      while asking.agent.turns().len() < 3 {
        tokio::task::yield_now().await;
      }
    })
    .await;
    clock.passes(1);
    in_time(asked).await.unwrap();
    assert_eq!(asking.stage(), None);
    assert_eq!(asking.chat.spent_on_suggestions().requests, 1);
  }
}

#[tokio::test]
async fn suggestions_get_only_the_end_if_less_than_half_comes_from_the_cache() {
  for (cached, has_all) in [(500, true), (499, false)] {
    let runner = Runner::new().await;
    let parts = [
      replies(900),
      replies(900),
      answers(WORDS, cached),
      replies(900),
      answers(WORDS, 900),
    ];
    let mut asking = Asking::new(&runner, parts).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    assert_eq!(asking.gets().await, words(WORDS), "this one was paid for");
    asking.say("Go on.").await;
    assert_eq!(asking.gets().await, words(WORDS), "{cached}");
    assert_eq!(asking.had_the_whole_chat(), has_all, "{cached}");
    let id = asking.chat.id();
    drop(asking);
    let runner = runner.restart().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut asking = Asking {
      watch: chat.watch(chat.newest()),
      agent: Script::new([replies(900), answers(WORDS, 900)]),
      chat,
    };
    asking.say("Go on.").await;
    assert_eq!(asking.gets().await, words(WORDS), "{cached}");
    assert_eq!(asking.had_the_whole_chat(), has_all, "{cached}");
  }
}

#[tokio::test]
async fn suggestions_of_a_chat_that_had_stopped_by_the_old_rule_begin_again_with_the_end() {
  let runner = Runner::new().await;
  let mut asking = Asking::new(&runner, [replies(900), replies(900)]).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.chat.all_saved().await;
  let id = asking.chat.id();
  drop(asking);
  let runner = runner.restart().await;
  let stopped = "UPDATE chat_suggestions
    SET suggestion = json_set(json_remove(suggestion, '$.only_the_end'), '$.asks_no_more', json('true'))
    WHERE chat = ?";
  assert_eq!(runner.look().execute(stopped, [id as i64]).unwrap(), 1);

  let chat = runner.chats.chat(id).await.unwrap();
  let mut asking = Asking {
    watch: chat.watch(chat.newest()),
    agent: Script::new([replies(900), answers(WORDS, 900)]),
    chat,
  };
  asking.say("Go on.").await;
  assert_eq!(asking.gets().await, words(WORDS));
  assert!(!asking.had_the_whole_chat());
  let prompt = asking.agent.turns().pop().unwrap().prompt;
  assert!(prompt.contains("[User]\nGo on.\n\n[Codex]\nDone."), "{prompt}");
}

#[tokio::test]
async fn suggestion_without_a_cache_gets_only_the_end_of_the_chat() {
  let runner = Runner::new().await;
  let long = "a".repeat(40_000);
  let parts = [
    does(vec![session("s"), text(&long)]),
    does(vec![session("s"), text("The last words.")]),
    answers(WORDS, 0),
    replies(0),
  ];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("The first words.").await;
  asking.say("And now?").await;
  assert_eq!(asking.gets().await, words(WORDS));
  let request = asking.agent.turns().pop().unwrap();
  assert_eq!(request.session, None);
  assert!(request.leaves_no_trace);
  let prompt = &request.prompt;
  assert!(
    prompt.contains("[User]\nAnd now?\n\n[Codex]\nThe last words."),
    "{prompt}"
  );
  assert!(
    prompt.contains("comes from the end of the chat and not from the user"),
    "{prompt}"
  );
  assert!(
    prompt.contains(ASKS) && !prompt.contains("The first words."),
    "{prompt}"
  );
  assert!(prompt.len() < 20_000, "{}", prompt.len());
  asking.say("Go on.").await;
  assert_eq!(asking.stage(), Some(Stage::Wanted), "it told of no cache before");
}

#[tokio::test]
async fn suggestion_without_a_cache_does_not_begin_in_the_middle_of_a_secret() {
  let runner = Runner::new().await;
  // The two hundred newest entries begin with the second half.
  let written = [session("s"), text("It is hunt"), text("er2.")];
  let written = written.into_iter().chain((0..198).map(|_| text(" On.")));
  let parts = [replies(0), does(written.collect()), answers(WORDS, 0)];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  assert_eq!(asking.gets_with_secrets().await, words(WORDS));
  let prompt = asking.agent.turns().pop().unwrap().prompt;
  assert!(prompt.contains("[Codex]\nIt is ●●●. On."), "{prompt}");
}

fn helper_does(step: Step) -> What {
  What::Helped(Helped {
    helper: 1,
    what: HelperNews::Step(step),
  })
}

#[tokio::test]
async fn suggestion_hides_a_secret_that_came_in_pieces_with_others_between_them() {
  let says = |words: &str| What::Step(text(words));
  let in_three = vec![
    says("It is hun"),
    helper_does(text("I look.")),
    says("ter"),
    helper_does(call("1", "read_file", "a.rs")),
    says("2."),
  ];
  // The two hundred newest entries begin with the second half.
  let far_back = vec![
    says("It is hunt"),
    helper_does(call("1", "read_file", "a.rs")),
    says("er2."),
  ];
  let far_back = far_back.into_iter().chain((0..199).map(|_| says(" On."))).collect();
  let of_helper = vec![
    helper_does(text("It is hun")),
    says("I wait."),
    helper_does(text("ter")),
    says("Still."),
    helper_does(text("2.")),
  ];
  for (all, pieces) in [
    (in_three, ["hun", "ter\n", "\n2."]),
    (far_back, ["hun", "er2", "\n2."]),
    (of_helper, ["hun", "ter\n", "\n2."]),
  ] {
    let runner = Runner::new().await;
    let parts = [replies(0), replies(0), answers(WORDS, 0)];
    let mut asking = Asking::new(&runner, parts).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    asking.chat.all_saved().await;
    let last = runner.last_saved(&asking.chat);
    for (number, what) in (last.number + 1..).zip(all.clone()) {
      let entry = Entry {
        number,
        what,
        ..last.clone()
      };
      let entry = serde_json::to_string(&entry).unwrap();
      let of = (asking.chat.id() as i64, number as i64, entry);
      let insert = "INSERT INTO chat_entries VALUES (?, ?, ?)";
      runner.look().execute(insert, of).unwrap();
    }
    assert_eq!(asking.gets_with_secrets().await, words(WORDS));
    let request = asking.agent.turns().pop().unwrap();
    assert_eq!(request.session, None);
    let chat = request.prompt.split(ASKS).next().unwrap();
    assert!(chat.contains("●●●."), "{chat}");
    for piece in pieces {
      assert!(!chat.contains(piece), "{piece}\n\n{chat}");
    }
  }
}

#[tokio::test]
async fn suggestion_knows_all_messages_whatever_the_secret_is() {
  // Each is the name of a kind of entry, or of something in one.
  for secret in ["review", "released", "said"] {
    let cover: Cover = Arc::new(move |text| text.replace(secret, "●●●"));
    let runner = Runner::new().await;
    let mut asking = Asking::new(&runner, [replies(0), replies(0), answers(WORDS, 0)]).await;
    asking.say("Fix it.").await;
    let review = Message {
      command: Some(Picked::Review),
      ..message("/review of it")
    };
    asking.chat.say(review, codex(&asking.agent)).await.unwrap();
    to_the_end(&mut asking.watch).await;
    let by = Answerer {
      around: Arc::new(Covers(cover)),
      ..by("Codex", &asking.agent)
    };
    in_time(asking.asks_of(by).await.unwrap()).await.unwrap();
    let prompt = asking.agent.turns().pop().unwrap().prompt;
    let last = "/review of it".replace(secret, "●●●");
    let told = format!("[User]\nFix it.\n\n[Codex]\nDone.\n\n[User]\n{last}\n\n[Codex]\nDone.");
    assert!(prompt.contains(&told), "{prompt}");
  }
}

pub struct Covers(pub Cover);

impl Around for Covers {
  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    let cover = self.0.clone();
    Box::pin(async { Ok(cover) })
  }

  fn count_of_hidden(&self) -> Option<u64> {
    Some(0)
  }
}

#[tokio::test]
async fn suggestion_hides_a_secret_that_is_a_part_of_a_call_before_that_is_cut() {
  // Of a call its first 200 bytes and its last 400 are told.
  let arguments = json!({"a": "a".repeat(158), "b": {"token": "dummy4711"}, "z": "z".repeat(520)});
  let demo = Step::ToolCall(ToolCall {
    id: "1".into(),
    tool: "test__demo".into(),
    arguments,
  });
  let cover: Cover = Arc::new(|text| text.replace(r#"{"token":"dummy4711"}"#, "●●●"));
  let runner = Runner::new().await;
  let works = does(vec![session("s"), demo, text("Done."), used(1000, 0)]);
  let mut asking = Asking::new(&runner, [replies(0), works, answers(WORDS, 0)]).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  let by = Answerer {
    around: Arc::new(Covers(cover)),
    ..by("Codex", &asking.agent)
  };
  in_time(asking.asks_of(by).await.unwrap()).await.unwrap();
  let prompt = asking.agent.turns().pop().unwrap().prompt;
  assert!(
    prompt.contains(r#""b":●●●"#) && prompt.contains("bytes are left out here"),
    "{prompt}"
  );
  assert!(!prompt.contains("dummy"), "{prompt}");
}

#[tokio::test]
async fn suggestion_is_not_asked_for_if_the_secrets_cannot_be_hidden() {
  for cached in [900, 0] {
    let runner = Runner::new().await;
    let mut asking = Asking::new(&runner, [replies(cached), replies(cached)]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    let asked = asking.asks_with(Err("The secrets cannot be read.".into())).await;
    in_time(asked.unwrap()).await.unwrap();
    assert_eq!(asking.stage(), None);
    assert_eq!(asking.agent.turns().len(), 2, "nothing went out");
    assert_eq!(asking.chat.spent_on_suggestions().requests, 0);
  }
}

#[tokio::test]
async fn suggestion_without_a_cache_knows_the_last_words_of_the_person_after_many_calls() {
  let runner = Runner::new().await;
  let calls = (0..150).flat_map(|at| {
    let id = at.to_string();
    let answer = ToolAnswer::ok("a".repeat(4000));
    [call(&id, "read_file", "a.rs"), Step::ToolResult { id, answer }]
  });
  let works = [session("s")].into_iter().chain(calls).chain([text("Fertig.")]);
  let parts = [replies(0), does(works.collect()), answers(WORDS, 0)];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("The first words.").await;
  asking.say("Mach das bitte auf Deutsch.").await;
  assert_eq!(asking.gets().await, words(WORDS));
  let prompt = asking.agent.turns().pop().unwrap().prompt;
  assert!(
    prompt.contains("[User]\nMach das bitte auf Deutsch.\n\n(What came before this is left out"),
    "{prompt}"
  );
  assert!(
    prompt.contains("[Codex]\nFertig.") && !prompt.contains("The first words."),
    "{prompt}"
  );
  assert!(prompt.len() < 20_000, "{}", prompt.len());
}

#[tokio::test]
async fn suggestion_is_none_after_a_turn_that_failed_and_goes_if_the_chat_changes() {
  let runner = Runner::new().await;
  let broken = || fails(vec![session("s")], AgentError::Failed(Told::said("no")));
  let mut asking = Asking::new(&runner, [replies(900), replies(900), broken()]).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.say("Go on.").await;
  assert_eq!(asking.stage(), None);

  let mut asking = Asking::new(&runner, [replies(900), replies(900), answers(WORDS, 900)]).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.gets().await;
  let run = asking
    .chat
    .begins_run("tally".into(), Whose::Person, "tally.js".into(), "/tally".into());
  run.unwrap();
  assert_eq!(asking.stage(), None);

  let parts = [
    replies(900),
    replies(900),
    answers(WORDS, 900),
    answers("All of it.", 0),
  ];
  let mut asking = Asking::new(&runner, parts).await;
  asking.say("Fix it.").await;
  asking.say("And now?").await;
  asking.gets().await;
  let by = by("Codex", &asking.agent);
  asking.chat.compact(String::new(), by).await.unwrap();
  in_time(async {
    while asking.chat.works() {
      tokio::task::yield_now().await;
    }
  })
  .await;
  assert_eq!(asking.stage(), None);
}

#[tokio::test]
async fn suggestion_goes_if_the_chat_goes_back() {
  let runner = Runner::new().await;
  let mut asking = Asking::new(&runner, [replies(900), replies(900), answers(WORDS, 900)]).await;
  asking.say("Fix it.").await;
  let first = asking.chat.newest();
  asking.say("And now?").await;
  asking.gets().await;
  asking
    .chat
    .go_back(first + 1, Default::default(), None, |_| ())
    .await
    .unwrap();
  assert_eq!(asking.stage(), None);
}

#[tokio::test]
async fn suggestion_is_none_while_a_goal_is_at_work() {
  let runner = Runner::new().await;
  let mut asking = Asking::new(&runner, [replies(900), replies(900)]).await;
  asking.say("Fix it.").await;
  let goal = Message {
    command: Some(Picked::Goal),
    ..message("/goal All tests pass")
  };
  asking.chat.say(goal, by("Codex", &asking.agent)).await.unwrap();
  to_the_end(&mut asking.watch).await;
  assert_eq!(asking.stage(), None);
}

#[tokio::test]
async fn suggestions_go_from_every_chat_once_nobody_wants_them() {
  let runner = Runner::new().await;
  let mut ids = Vec::new();
  for _ in 0..2 {
    let mut asking = Asking::new(&runner, [replies(900), replies(900), answers(WORDS, 900)]).await;
    asking.say("Fix it.").await;
    asking.say("And now?").await;
    asking.gets().await;
    ids.push(asking.chat.id());
  }
  let runner = runner.restart().await;
  let open = runner.chats.chat(ids[0]).await.unwrap();
  assert!(open.suggestion().is_some());
  runner.chats.forget_suggestions().await.unwrap();
  for id in ids {
    assert_eq!(runner.chats.chat(id).await.unwrap().suggestion(), None);
  }
}
