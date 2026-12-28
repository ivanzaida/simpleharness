use std::iter;
use std::path::PathBuf;
use std::time::Duration;

use reqwest::Response;
use serde_json::Value;
use simpleharness_core::agent::ChatApi;
use simpleharness_core::secret::Secret;
use simpleharness_link::chat::{Compacted, Goes};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::waiting::Shown;
use super::*;
use crate::server::read;
use crate::support::NoCommands;
use crate::support::letters::Hold;
use crate::support::model::{Model, Say};
use crate::{claude_code, codex};

const NOT_SENT: Goes = Goes::NotSent(None);
const WORDS: &str = "Also the tests.";

enum Plays {
  ClaudeCode {
    claude: claude_code::played::Played,
    written: Option<Value>,
  },
  Codex(codex::played::Played),
  Api {
    model: Model,
    answers: CancellationToken,
  },
}

const EACH: [&str; 3] = ["Claude Code", "Codex", "DeepSeek"];

struct Set {
  runner: Runner,
  chat: Arc<Chat>,
  shown: Shown,
  hold: Arc<Hold>,
  plays: Plays,
  call: Option<Response>,
  begun: Begun,
}

impl Set {
  async fn of(name: &str, is_refused: bool) -> Self {
    let last = match is_refused {
      true => Say::Raw {
        status: 401,
        headers: Vec::new(),
        pieces: vec![b"{}".to_vec()],
      },
      false => Say::text("Both."),
    };
    Self::with(name, vec![last], None).await
  }

  async fn with(name: &str, last: Vec<Say>, window: Option<u64>) -> Self {
    let runner = Runner::new().await;
    if let Some(window) = window {
      let model = if name == "DeepSeek" { "a-model" } else { "" };
      let keep = "INSERT INTO context_windows VALUES (?, 'main', ?, ?)";
      runner
        .look()
        .execute(keep, rusqlite::params![name, model, window as i64])
        .unwrap();
    }
    let (agent, plays): (Arc<dyn Agent>, _) = match name {
      "Claude Code" => {
        let claude = claude_code::played::Played::new().await;
        (Arc::new(claude.agent()), Plays::ClaudeCode { claude, written: None })
      }
      "Codex" => {
        let codex = codex::played::Played::new().await;
        (Arc::new(codex.agent()), Plays::Codex(codex))
      }
      _ => {
        let answers = CancellationToken::new();
        let last = last.into_iter().map(|say| Say::after(&answers, say));
        let model = Model::start(iter::once(Say::call("hold", json!({}))).chain(last)).await;
        let api = ChatApi::new(name, &model.url, Secret::new("a-key")).with_sessions(runner.store.clone());
        (Arc::new(api), Plays::Api { model, answers })
      }
    };
    let hold = Hold::new();
    let by = Answerer {
      agent,
      name: name.into(),
      account: "main".into(),
      model: matches!(plays, Plays::Api { .. }).then(|| "a-model".into()),
      effort: None,
      instructions: String::new(),
      workspace: PathBuf::from("."),
      tools: hold.clone(),
      commands: Arc::new(NoCommands),
      around: Arc::new(()),
    };
    let begun = Begun {
      agent: by.name.clone(),
      account: by.account.clone(),
      model: by.model.clone(),
      effort: None,
    };
    let chat = runner.chat().await;
    let shown = Shown::of(&chat);
    chat.say(message("Go."), by).await.unwrap();
    let mut set = Self {
      runner,
      chat,
      shown,
      hold,
      plays,
      call: None,
      begun,
    };
    set.begins().await;
    set
  }

  async fn waits(&self) {
    let waits = self.chat.wait_for_turn(message(WORDS), self.begun.clone(), None, true);
    assert!(in_time(waits).await.unwrap());
  }

  async fn begins(&mut self) {
    self.call = match &mut self.plays {
      Plays::ClaudeCode { claude, .. } => {
        claude.begins().await;
        claude.tells_of("toolu_1").await;
        Some(claude.makes("toolu_1").await)
      }
      Plays::Codex(codex) => {
        codex.begins().await;
        codex.takes("Go.");
        codex.tells_of("item_0").await;
        Some(codex.makes().await)
      }
      Plays::Api { .. } => None,
    };
    self.hold.has_come().await;
  }

  async fn has_its_answer(&mut self) {
    self.hold.let_go();
    let call = self.call.take();
    match &mut self.plays {
      Plays::ClaudeCode { claude, written } => {
        *written = claude.hears().await;
        read(call.unwrap()).await;
        claude.has_answer("toolu_1").await;
      }
      Plays::Codex(codex) => {
        read(call.unwrap()).await;
        codex.has_answer("item_0").await;
      }
      Plays::Api { model, .. } => {
        let asked = async {
          while model.asked().len() < 2 {
            tokio::task::yield_now().await;
          }
        };
        in_time(asked).await;
      }
    }
  }

  async fn gets_it_without_a_word(&mut self) {
    self.waits().await;
    self.has_its_answer().await;
    if let Plays::Codex(codex) = &mut self.plays {
      codex.tells_of("item_1").await;
      codex.is_over().await;
      assert_eq!(codex.begins().await, WORDS);
    }
  }

  async fn takes_it(&mut self) {
    match &mut self.plays {
      Plays::ClaudeCode { claude, written } => claude.takes(written.as_ref().unwrap()).await,
      Plays::Codex(codex) => codex.takes(WORDS),
      Plays::Api { answers, .. } => answers.cancel(),
    }
  }

  async fn is_done(&mut self) {
    match &mut self.plays {
      Plays::ClaudeCode { claude, .. } => {
        claude.says_text("Both.").await;
        claude.is_done().await;
      }
      Plays::Codex(codex) => {
        codex.says_text("Both.").await;
        codex.is_done().await;
      }
      Plays::Api { answers, .. } => answers.cancel(),
    }
  }

  fn dies(&mut self) {
    match &mut self.plays {
      Plays::ClaudeCode { claude, .. } => claude.program = None,
      Plays::Codex(codex) => codex.dies(),
      Plays::Api { answers, .. } => answers.cancel(),
    }
  }

  async fn is_in_the_chat(&mut self) {
    self.shown.until_waiting(&[]).await;
    assert_eq!(entries_with_it(&self.shown), 1);
  }

  async fn after_a_crash(self) -> (Runner, Shown) {
    let Self {
      runner, chat, shown, ..
    } = self;
    let id = chat.id();
    drop((chat, shown));
    let runner = runner.crash().await;
    let chat = runner.chats.chat(id).await.unwrap();
    let mut shown = Shown::of(&chat);
    shown.until_ended(1).await;
    shown.until(|shown| shown.waiting.is_some()).await;
    (runner, shown)
  }
}

fn entries_with_it(shown: &Shown) -> usize {
  let is_it = |entry: &&Entry| matches!(&entry.what, What::SaidMeanwhile(text) if text == WORDS);
  shown.entries.iter().filter(is_it).count()
}

#[tokio::test]
async fn conversation_message_stands_where_each_agent_got_it() {
  for name in EACH {
    let mut set = Set::of(name, false).await;
    set.gets_it_without_a_word().await;
    set.shown.until_waiting(&[(WORDS, Goes::Unread)]).await;
    set.takes_it().await;
    set.is_done().await;
    set.shown.until_ended(1).await;
    set.is_in_the_chat().await;
    let story = story(&set.shown.entries);
    let at = story.iter().position(|what| matches!(what, What::SaidMeanwhile(_)));
    let (before, behind) = story.split_at(at.unwrap());
    let is_answer = |what: &What| matches!(what, What::Step(Step::ToolResult { .. }));
    assert!(before.iter().any(is_answer), "{name}: {story:?}");
    assert!(behind.contains(&What::Step(text("Both."))), "{name}: {story:?}");
    assert_eq!(behind.last(), Some(&What::Ended(Ended::Done)), "{name}");
    assert!(set.chat.next_to_send().is_none());
  }
}

#[tokio::test]
async fn conversation_has_a_message_that_an_agent_took_before_it_was_stopped() {
  for name in ["Claude Code", "Codex"] {
    let mut set = Set::of(name, false).await;
    set.gets_it_without_a_word().await;
    set.takes_it().await;
    if let Plays::ClaudeCode { claude, .. } = &mut set.plays {
      claude.falls_silent().await;
    }
    in_time(set.chat.stop()).await;
    set.shown.until_ended(1).await;
    set.is_in_the_chat().await;
    let ended = &set.shown.entries.last().unwrap().what;
    assert_eq!(ended, &What::Ended(Ended::Stopped), "{name}");
  }
}

#[tokio::test]
async fn conversation_loses_no_message_when_an_agent_ends_as_it_gets_it() {
  for name in EACH {
    let mut set = Set::of(name, true).await;
    set.gets_it_without_a_word().await;
    set.dies();
    set.shown.until_ended(1).await;
    set.shown.until_waiting(&[(WORDS, NOT_SENT)]).await;
    assert_eq!(entries_with_it(&set.shown), 0, "{name}");
    let ended = &set.shown.entries.last().unwrap().what;
    assert!(matches!(ended, What::Ended(Ended::Failed(_))), "{name}: {ended:?}");
  }
}

/// The agent makes no other call, after which it could get it.
#[tokio::test]
async fn conversation_message_that_no_agent_takes_any_more_begins_the_next_turn() {
  for name in EACH {
    let mut set = Set::of(name, false).await;
    // It is written to Claude Code, which does not say that it has taken it.
    let is_given = name == "Claude Code";
    if is_given {
      set.waits().await;
    }
    set.has_its_answer().await;
    if !is_given {
      set.waits().await;
    }
    set.is_done().await;
    set.shown.until_ended(1).await;
    assert!(in_time(set.chat.follows()).await, "{name}");
    set.shown.until_waiting(&[(WORDS, Goes::Unread)]).await;
    assert_eq!(entries_with_it(&set.shown), 0, "{name}");
    assert_eq!(
      set.shown.entries.last().unwrap().what,
      What::Ended(Ended::Done),
      "{name}"
    );
  }
}

#[tokio::test]
async fn conversation_has_a_message_once_when_the_runner_is_killed() {
  for name in EACH {
    for moment in ["before", "as it gets it", "after"] {
      let mut set = Set::of(name, false).await;
      match moment {
        "before" => set.waits().await,
        _ => set.gets_it_without_a_word().await,
      }
      if moment == "after" {
        set.takes_it().await;
        if let Plays::Codex(codex) = &mut set.plays {
          codex.says_text("Both.").await;
        }
        set.is_in_the_chat().await;
      }
      let (_runner, shown) = set.after_a_crash().await;
      let rows = shown.words();
      match moment {
        "before" => assert_eq!((rows, entries_with_it(&shown)), (vec![WORDS.to_owned()], 0), "{name}"),
        _ => assert_eq!((rows, entries_with_it(&shown)), (Vec::new(), 1), "{name}, {moment}"),
      }
    }
  }
}

const WRITTEN: &str = "## Where the work stands\nThe reader is done.";

#[tokio::test]
async fn conversation_memory_is_made_by_each_agent_in_the_middle_of_its_turn() {
  for name in EACH {
    let window = if name == "DeepSeek" { 10 } else { 1_000 };
    let mut set = Set::with(name, vec![Say::text(WRITTEN), Say::text("Both.")], Some(window)).await;
    let call = set.call.take();
    match &mut set.plays {
      Plays::ClaudeCode { claude, .. } => {
        claude.holds = Some(900);
        claude.says_text("I look.").await;
        let full = |what: &What| *what == What::Step(Step::Context(900));
        let is_full = |shown: &Shown| shown.entries.iter().any(|entry| full(&entry.what));
        set.shown.until(is_full).await;
        set.hold.let_go();
        // It has no answer yet, and stands still while another one of it writes the memory.
        let held = claude.program.take();
        let request = claude.begins().await;
        assert!(claude_code::played::words(&request).contains("## Where the work stands"));
        claude.says_text(WRITTEN).await;
        claude.is_done().await;
        let anew = claude.begins().await;
        assert!(claude_code::played::words(&anew).contains("The reader is done.\n</memory>"));
        claude.holds = Some(100);
        claude.says_text("Both.").await;
        claude.is_done().await;
        drop((held, call));
      }
      Plays::Codex(codex) => {
        set.hold.let_go();
        read(call.unwrap()).await;
        codex.holds = Some(850);
        codex.has_answer("item_0").await;
        codex.tells_of_uncounted("item_1").await;
        sleep(Duration::from_millis(100)).await;
        codex.holds = Some(900);
        codex.has_asked();
        codex.is_over().await;
        assert!(codex.begins().await.contains("## Where the work stands"));
        codex.says_text(WRITTEN).await;
        codex.is_done().await;
        assert!(codex.begins().await.contains("The reader is done.\n</memory>"));
        codex.holds = Some(100);
        codex.says_text("Both.").await;
        codex.is_done().await;
      }
      Plays::Api { answers, .. } => {
        set.hold.let_go();
        answers.cancel();
      }
    }
    set.shown.until_ended(1).await;
    let entries = &set.shown.entries;
    let kinds: Vec<_> = story(entries)
      .into_iter()
      .filter(|what| {
        !matches!(what, What::Step(Step::Session(_) | Step::Context(_) | Step::Usage(_)))
          && !matches!(what, What::Step(Step::Text(text)) if text != "Both.")
      })
      .collect();
    let [
      What::Said(_),
      What::Begun(_),
      What::Step(Step::ToolCall(_)),
      What::Step(Step::ToolResult { answer, .. }),
      What::Compacts { alone: true, .. },
      What::Compacted(Compacted::Memory(memory)),
      What::Step(Step::Text(_)),
      What::Ended(Ended::Done),
    ] = &kinds[..]
    else {
      panic!("{name}: {kinds:#?}")
    };
    assert_eq!(
      (&*answer.text, &*memory.written.stands),
      ("held", "The reader is done."),
      "{name}"
    );
    assert_eq!(set.hold.calls().len(), 1, "{name} did nothing twice");
  }
}
