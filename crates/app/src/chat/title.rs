use std::sync::{Mutex, PoisonError};

use lurq::core::Memo;
use simpleharness_link::chat::ChatId;

use crate::known::Known;

type Title = Memo<Option<String>>;

/// What another chat is called now, if it is still there. A memo sees no props, so for another chat it is another one.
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
