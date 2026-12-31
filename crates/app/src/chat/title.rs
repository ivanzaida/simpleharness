use std::sync::{Mutex, PoisonError};

use lurq::core::Memo;
use simpleharness_link::chat::ChatId;

use crate::known::Known;

type Title = Memo<Option<String>>;

#[derive(Default)]
pub struct LeadsNow(Mutex<Option<(ChatId, Memo<bool>)>>);

impl LeadsNow {
  pub fn get(&self, known: &Known, chat: ChatId) -> bool {
    let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_none_or(|(of, _)| *of != chat) {
      let known = known.clone();
      *own = Some((chat, Memo::new(move || known.leads_to(chat))));
    }
    own.as_ref().is_some_and(|(_, leads)| leads.get())
  }
}

/// A memo sees no props, so for another chat it is another one.
#[derive(Default)]
pub struct TitleNow(Mutex<Option<(ChatId, Title)>>);

impl TitleNow {
  pub fn get(&self, known: &Known, chat: ChatId) -> Option<String> {
    let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_none_or(|(of, _)| *of != chat) {
      let known = known.clone();
      *own = Some((chat, Memo::new(move || known.title_of(chat))));
    }
    own.as_ref().and_then(|(_, title)| title.get())
  }
}
