use std::iter::successors;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut};
use simpleharness_ui::signals::set;

use super::list;
use super::sending::bring_back;
use crate::known::connection::{No, asking, until_answered};
use crate::known::{Edits, Known, OpenChat, lock, remembered};

/// It takes longer only if an agent is just getting the message. Who has it can then be unsure until the turn ends.
const PATIENCE: Duration = Duration::from_millis(300);

/// After `Some` nobody else has it any more.
type Taken = Result<Option<TakenOut>, Refusal>;

fn of(chat: &OpenChat) -> Option<(Known, ChatId)> {
  chat.known.upgrade().map(Known).zip(chat.number.get_untracked())
}

fn taken(answer: Result<Reply, No>) -> Taken {
  match answer.map_err(No::refusal)? {
    Reply::TookOut(taken) => Ok(taken),
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  }
}

/// `then` may hold nothing of the window, which can close before the answer comes.
pub fn take_out(chat: &OpenChat, waiting: u64, then: impl FnOnce(Taken) + Send + 'static) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let mut asked = Box::pin(asking(&known, Ask::TakeOut { chat: id, waiting }));
  let (clock, runtime) = (known.0.clock.clone(), known.0.runtime.clone());
  let (chat, kept_open) = (chat.clone(), chat.keep_open());
  known.spawn(async move {
    tokio::select! {
      biased;
      answer = &mut asked => return then(taken(answer)),
      () = clock.after(PATIENCE) => {}
    }
    // A closing window does not wait for this. The message then stays where it waits.
    runtime.spawn(async move {
      let _kept_open = kept_open;
      chat.asked_back.update(|asked| _ = Arc::make_mut(asked).insert(waiting));
      let answer = asked.await;
      then(match answer {
        // Whoever has pressed is elsewhere by now, and the row itself says that it is not sent.
        Err(No::Lost(_)) => Ok(None),
        answer => taken(answer),
      });
      chat
        .asked_back
        .update(|asked| _ = Arc::make_mut(asked).remove(&waiting));
    });
  });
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
  until_answered(&known, ask, move |known, answer| {
    if let Err(no) = answer {
      chat.draft.begins_with_message(message);
      remembered::changed(known);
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
