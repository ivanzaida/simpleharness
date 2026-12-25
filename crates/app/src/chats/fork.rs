use simpleharness_link::messages::Until;
use simpleharness_ui::signals::set;

use crate::chat::attached::NoLongerKept;
use crate::chat::message_box::just_put::{is_just_put, is_put};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::OpenChat;
use crate::place::Place;
use crate::story::{Key, Says};

pub fn forks(desk: &Desk, chat: &OpenChat, until: Until) {
  let Some(from) = chat.number.get_untracked().filter(|_| !is_just_put(desk, chat)) else {
    return;
  };
  // A press that is on its way already can find the button of a chat that has just been left for the new one.
  if desk.places.now().get_untracked() != Place::Chat(from) {
    return;
  }
  let pictures = match until {
    Until::BeforeMessage(message) => pictures_of(chat, message),
    Until::ThroughReply(_) => 0,
  };
  let errand = chat.own::<Errand>(Key::Entry(0)).get_untracked();
  let begins = {
    let (known, chat) = (desk.known.clone(), chat.clone());
    async move {
      set(&chat.refused, None);
      let begun = known.begin_from(from, until).await;
      if let Err(refusal) = &begun {
        chat.refused.set(Some(refusal.clone().into()));
      }
      begun
    }
  };
  let own = desk.clone();
  errand.run(desk, begins, move |(new, left_out)| {
    if let Some(message) = left_out {
      let gone = pictures.saturating_sub(message.images.len());
      set(&new.own(Key::Entry(0)), NoLongerKept(gone));
      new.draft.begins_with_message(message);
      own.known.has_unsent();
    }
    let id = new.number.get_untracked().expect("it has begun");
    if own.places.now().get_untracked() == Place::Chat(from) {
      is_put(&own.clock, &new);
      own.places.go(Place::Chat(id));
    }
  });
}

pub fn pictures_of(chat: &OpenChat, message: u64) -> usize {
  chat.line(Key::Entry(message)).map_or(0, |line| match &line.says {
    Says::You { pictures, .. } => pictures.len(),
    _ => 0,
  })
}
