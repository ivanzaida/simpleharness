use super::shared::State;
use super::{Answerer, Chat, ChatError};

pub(super) const MOST: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
  /// Also for a message that had to wait.
  Person,
  Task,
  /// Only for a message that an agent has planned. What the person has planned is their own word.
  Plan,
}

/// So an agent that gives itself more to do in every turn does not use up an account overnight.
#[derive(Default)]
pub(super) struct Alone {
  turns: u64,
}

impl Alone {
  pub fn begins(&mut self, reason: Reason) {
    match reason {
      Reason::Person => self.hears_the_person(),
      Reason::Task | Reason::Plan => self.turns += 1,
    }
  }

  pub fn hears_the_person(&mut self) {
    self.turns = 0;
  }

  pub fn is_enough(&self) -> bool {
    self.turns >= MOST
  }

  fn lets(&self, reason: Reason) -> bool {
    reason == Reason::Person || !self.is_enough()
  }
}

impl Chat {
  /// For a turn that nobody asks for at this moment. `enters` puts into the chat what it begins with, or says that there is
  /// nothing any more. An error if something works here already, or has gone on for too long without the person.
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
      if !state.alone.lets(reason) {
        return Err(ChatError::Alone);
      }
      Ok(enters(state).then(|| self.begin_turn(state, by, reason)))
    })?;
    if let Some(begun) = begun {
      // Whatever becomes of it now, the chat has it and shows it.
      let _ = self.shared.saved(begun).await;
    }
    Ok(begun.is_some())
  }
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;
  use std::sync::Arc;
  use std::time::Duration;

  use futures_util::future::BoxFuture;
  use simpleharness_link::approval::Mode;
  use simpleharness_link::chat::{Message, What};
  use tokio::time::timeout;

  use super::super::Chats;
  use super::*;
  use crate::agent::{Agent, AgentError, Ran, Steps, Turn};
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

  fn by() -> Answerer {
    Answerer {
      agent: Arc::new(Nothing),
      name: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
      instructions: String::new(),
      workspace: PathBuf::new(),
      tools: Arc::new(Nothing),
    }
  }

  async fn is_done(chat: &Chat) {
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
