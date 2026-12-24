use std::sync::Arc;
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::Now;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::signals::{set, until};

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

const AT_MOST: Duration = Duration::from_secs(1);

/// It stays marked when what the runner said of it is closed.
#[derive(Clone, Default)]
pub struct RefusedPicture(Option<Arc<[u8]>>);

impl RefusedPicture {
  pub fn is(&self, bytes: &Arc<[u8]>) -> bool {
    self.0.as_ref().is_some_and(|refused| Arc::ptr_eq(refused, bytes))
  }
}

/// The runner answers as soon as the message is saved, and says only after that in the list that an agent works.
#[derive(Clone, Default, PartialEq)]
struct Begins(bool);

pub fn send(desk: &Desk, chat: &OpenChat) {
  let pictures = chat.draft.pictures.get_untracked();
  let (begins, refused) = (begins(chat), chat.own::<RefusedPicture>(Key::Entry(0)));
  refused.set(RefusedPicture::default());
  set(&begins, Begins(true));
  chat.send();
  let (chat, clock) = (chat.clone(), desk.clock.clone());
  desk.runtime().spawn(async move {
    until(&chat.sending, |is_sending| !is_sending).await;
    let kind = chat
      .refused
      .with_untracked(|refusal| Some(refusal.as_ref()?.kind.clone()));
    if let Some(FailureKind::Picture(at)) = kind {
      refused.set(RefusedPicture(
        pictures.get(at).map(|picture| picture.image.bytes.clone()),
      ));
    }
    if is_taken(&chat) {
      let works = until(&chat.listed, |listed| {
        listed.as_ref().is_some_and(|listed| listed.chat.now != Now::Idle)
      });
      tokio::select! {
        () = works => {}
        () = clock.after(AT_MOST) => {}
      }
    }
    set(&begins, Begins(false));
  });
}

pub fn begins_to_work(chat: &OpenChat) -> bool {
  begins(chat).get().0 && is_taken(chat)
}

fn begins(chat: &OpenChat) -> Signal<Begins> {
  chat.own(Key::Entry(0))
}

fn is_taken(chat: &OpenChat) -> bool {
  let draft = &chat.draft;
  chat.refused.with_untracked(Option::is_none)
    && draft.text.with_untracked(String::is_empty)
    && draft.pictures.with_untracked(|pictures| pictures.is_empty())
}
