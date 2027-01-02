use std::sync::{Arc, Weak};

use futures_util::future::BoxFuture;
use simpleharness_link::chat::ChatId;
use simpleharness_link::terminal::{Terminal, TerminalId};

use super::Parts;
use crate::question::Who;
use crate::terminal::is_possible;
use crate::terminal::keyboard::NotTyped;
use crate::terminal::keys::Strokes;
use crate::terminal::screen::Passage;
use crate::tools::terminal::ChatTerminal;
use crate::work::terminals::Terminals;

pub struct OfThisChat {
  pub parts: Arc<Parts>,
  pub chat: ChatId,
}

impl OfThisChat {
  fn terminals(&self) -> Option<Arc<Terminals>> {
    let rooms = self.parts.rooms.get().and_then(Weak::upgrade)?;
    Some(rooms.terminals().clone())
  }
}

impl ChatTerminal for OfThisChat {
  fn terminal(&self) -> Result<Terminal, String> {
    if !is_possible() {
      return Err("There is no terminal on this system yet.".into());
    }
    let terminal = self.terminals().and_then(|terminals| terminals.shown(self.chat));
    terminal.ok_or_else(|| {
      "No terminal is open in this chat. Only the user can open one, beside the chat: ask them if you need it. Your own commands go \
       through `run_command`."
        .into()
    })
  }

  fn reads(&self, terminal: TerminalId, lines: Option<usize>) -> BoxFuture<'static, Option<Passage>> {
    let (terminals, chat) = (self.terminals(), self.chat);
    Box::pin(async move { terminals?.reads(chat, terminal, lines).await })
  }

  fn types(
    &self,
    terminal: TerminalId,
    who: Who,
    strokes: Strokes,
  ) -> BoxFuture<'static, Result<Option<Passage>, NotTyped>> {
    let (terminals, chat) = (self.terminals(), self.chat);
    Box::pin(async move {
      let terminals = terminals.ok_or(NotTyped::Gone)?;
      terminals.types_for(chat, terminal, who, &strokes).await
    })
  }
}
