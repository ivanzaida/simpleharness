use std::iter::successors;
use std::sync::Arc;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut};
use simpleharness_ui::signals::set;

use super::list;
use super::sending::bring_back;
use crate::known::connection::{No, asking, until_answered};
use crate::known::{Edits, Known, OpenChat, lock};

fn of(chat: &OpenChat) -> Option<(Known, ChatId)> {
  chat.known.upgrade().map(Known).zip(chat.number.get_untracked())
}

/// After `Some` nobody else has it any more.
pub fn take_out(
  chat: &OpenChat,
  waiting: u64,
) -> impl Future<Output = Result<Option<TakenOut>, Refusal>> + Send + use<> {
  let asked = of(chat).map(|(known, chat)| asking(&known, Ask::TakeOut { chat, waiting }));
  async move {
    let Some(asked) = asked else { return Ok(None) };
    match asked.await.map_err(No::refusal)? {
      Reply::TookOut(taken) => Ok(taken),
      other => unreachable!("the runner answers what it is asked and not {other:?}"),
    }
  }
}

pub fn put_back(chat: &OpenChat, waiting: u64, taken: TakenOut) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let (chat, message) = (chat.clone(), taken.message.clone());
  let ask = Ask::PutBack {
    chat: id,
    waiting,
    message: taken.message,
    with: taken.with,
  };
  until_answered(&known, ask, move |_, answer| {
    if let Err(no) = answer {
      chat.draft.begins_with_message(message);
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}

/// Of a window that closes nobody else knows what it has taken out.
pub fn put_back_all(known: &Known) {
  for chat in list(known).change(|list| list.changing()) {
    // While it is being sent, the runner may have it already.
    if lock(&chat.keeping).sending.is_some() {
      continue;
    }
    let editing = chat.editing.get_untracked();
    chat.editing.set(None);
    for editing in successors(editing, |editing| editing.stood_there_before.clone()) {
      if let Edits::Waiting { number, taken, .. } = &editing.what {
        put_back(&chat, *number, taken.clone());
      }
    }
  }
}

pub fn send_now(chat: &OpenChat, waiting: u64) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  set(&chat.refused, None);
  let (window, chat) = (Arc::downgrade(&known.0), chat.clone());
  known.spawn(async move {
    let sent = async {
      bring_back(&window, &chat, id).await?;
      let known = window.upgrade().map(Known).ok_or(None)?;
      let sent = asking(&known, Ask::SendNow { chat: id, waiting });
      drop(known);
      sent.await.map_err(Some)
    };
    if let Err(Some(no)) = sent.await {
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}
