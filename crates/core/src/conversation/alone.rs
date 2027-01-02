use super::shared::State;
use super::{Answerer, Chat, ChatError};

pub(super) const MOST: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
  /// Also for a message that had to wait.
  Person,
  TryAgain,
  Task,
  /// Only for a message that an agent has planned. What the person has planned is their own word.
  Plan,
  /// As [`Self::Plan`], but the person has said yes to it. It counts for nothing, and is still no word of theirs.
  AllowedPlan,
  Script,
  Goal,
}

#[derive(Default)]
pub(super) struct Alone {
  turns: u64,
}

impl Alone {
  pub fn goes_on(&mut self) {
    self.turns += 1;
  }

  pub fn hears_the_person(&mut self) {
    self.turns = 0;
  }

  pub fn is_enough(&self) -> bool {
    self.turns >= MOST
  }

  pub fn lets(&self, reason: Reason) -> bool {
    !matches!(reason, Reason::Task | Reason::Plan | Reason::Script) || !self.is_enough()
  }
}

impl Chat {
  pub(super) async fn begin_by_itself(
    &self,
    reason: Reason,
    by: Answerer,
    enters: impl FnOnce(&mut State) -> bool,
  ) -> Result<bool, ChatError> {
    let begun = self.shared.change(|state| {
      if state.turn.is_some() || state.goes_back {
        return Err(ChatError::Working);
      }
      state.can_be_saved()?;
      if !state.alone.lets(reason) && !state.goal.is_at_work() {
        return Err(ChatError::Alone);
      }
      Ok(enters(state).then(|| self.begin_turn(state, by, reason, None)))
    })?;
    if let Some(begun) = begun {
      // Whatever becomes of it now, the chat has it and shows it.
      let _ = self.shared.saved(begun).await;
    }
    Ok(begun.is_some())
  }
}

#[cfg(test)]
pub(super) mod tests {
  use std::path::PathBuf;
  use std::sync::Arc;
  use std::time::Duration;

  use futures_util::future::BoxFuture;
  use simpleharness_link::approval::Mode;
  use simpleharness_link::chat::{Message, What};
  use simpleharness_link::commands::Command;
  use simpleharness_link::told::Told;
  use tokio::time::timeout;

  use super::super::Chats;
  use super::*;
  use crate::agent::{Agent, AgentError, Ran, Steps, Turn};
  use crate::commands::{Commands, SoFar};
  use crate::store::Store;
  use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

  struct Nothing;

  impl Agent for Nothing {
    fn run(&self, _: Turn, _: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
      Box::pin(async { Ok(Ran::default()) })
    }
  }

  impl Toolbox for Nothing {
    fn definitions(&self) -> Vec<ToolDefinition> {
      Vec::new()
    }

    fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
      Box::pin(async { ToolAnswer::failed("There is no tool.") })
    }
  }

  impl Commands for Nothing {
    fn told(&self, _: &Command, message: &str, _: &SoFar) -> Result<String, Told> {
      Ok(message.into())
    }
  }

  pub fn by() -> Answerer {
    Answerer {
      agent: Arc::new(Nothing),
      name: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
      instructions: String::new(),
      workspace: PathBuf::new(),
      tools: Arc::new(Nothing),
      commands: Arc::new(Nothing),
      around: Arc::new(()),
    }
  }

  pub async fn is_done(chat: &Chat) {
    let done = chat.shared.until(|state| state.turn.is_none().then_some(()));
    timeout(Duration::from_secs(30), done).await.expect("in time");
  }

  #[tokio::test]
  async fn conversation_goes_on_by_itself_only_so_often_without_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let chats = Chats::open(store).await.unwrap();
    let chat = chats.begin("app", Mode::Read).await.unwrap();
    let begins = async |reason| {
      let enters = |state: &mut State| {
        state.append(What::Said("Go on.".into()).into());
        true
      };
      let begun = chat.begin_by_itself(reason, by(), enters).await;
      is_done(&chat).await;
      begun
    };
    let message = || Message {
      text: "Go.".into(),
      images: Vec::new(),
      command: None,
      device: None,
    };
    for _ in 0..2 {
      chat.say(message(), by()).await.unwrap();
      is_done(&chat).await;
      for _ in 0..MOST {
        assert!(begins(Reason::Task).await.unwrap());
      }
      let newest = chat.newest();
      assert!(matches!(begins(Reason::Task).await, Err(ChatError::Alone)));
      assert_eq!(chat.newest(), newest);
    }
    assert!(begins(Reason::Person).await.unwrap());
    assert!(begins(Reason::Task).await.unwrap());
    let nothing = chat.begin_by_itself(Reason::Task, by(), |_| false).await;
    assert!(!nothing.unwrap());
    assert!(!chat.is_answering());
  }
}
