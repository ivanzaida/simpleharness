use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::chat::{ChatId, Message, Waiting};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::OfGoal;
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut, With};
use simpleharness_ui::signals::{set, until};

use super::sending::bring_back;
use super::{list, stand};
use crate::chat::message_box::{editing, sent};
use crate::known::connection::{No, asking, until_answered};
use crate::known::{Connection, Known, OpenChat, remembered};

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
  let (is_late, runtime) = (known.0.clock.after(PATIENCE), known.0.runtime.clone());
  let (chat, kept_open) = (chat.clone(), chat.keep_open());
  let then = {
    let chat = chat.clone();
    move |taken| {
      then(taken);
      if let Some(known) = chat.known.upgrade().map(Known) {
        known.has_unsent();
      }
    }
  };
  known.spawn(async move {
    tokio::select! {
      biased;
      answer = &mut asked => return then(taken(answer)),
      () = is_late => {}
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

/// `then` may hold nothing of the window, which can close before the answer comes.
pub fn hold_planned(chat: &OpenChat, planned: u64, then: impl FnOnce(Taken) + Send + 'static) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let held = asking(&known, Ask::HoldPlanned { chat: id, planned });
  let kept_open = chat.keep_open();
  known.spawn(async move {
    let _kept_open = kept_open;
    then(taken(held.await));
  });
}

/// The runner before this one has held them back for this window, or for the one before it, and this one does not know of it.
pub fn hold_again(chat: &OpenChat) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  for planned in chat.planned_in_box() {
    let held = asking(&known, Ask::HoldPlanned { chat: id, planned });
    let (chat, kept_open) = (chat.clone(), chat.keep_open());
    known.spawn(async move {
      let _kept_open = kept_open;
      let held = held.await;
      // The next runner is asked again.
      if !matches!(held, Err(No::Lost(_))) {
        chat.is_held_again(planned, taken(held));
      }
    });
  }
}

pub fn let_go_planned(chat: &OpenChat, planned: u64) {
  if let Some((known, id)) = of(chat) {
    let let_go = asking(&known, Ask::LetGoPlanned { chat: id, planned });
    // A runner that is gone holds nothing back any more.
    known.spawn(async move { drop(let_go.await) });
  }
}

pub fn put_back(chat: &OpenChat, row: Arc<Waiting>, taken: TakenOut) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let (chat, kept_open, message) = (chat.clone(), chat.keep_open(), taken.message.clone());
  let ask = Ask::PutBack {
    chat: id,
    waiting: row.number,
    message: taken.message,
    with: taken.with.fixed(),
  };
  let number = row.number;
  let when_lost = {
    let chat = chat.clone();
    move || stand(&chat).change(|stand| stand.goes_back_later(&row))
  };
  until_answered(&known, ask, when_lost, move |known, answer| {
    let _kept_open = kept_open;
    stand(&chat).change(|stand| stand.went_back(number, answer.is_ok()));
    if let Err(no) = answer {
      chat.draft.begins_with_message(message);
      remembered::changed(known);
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}

/// Of a window that closes nobody else knows what it has taken out.
pub fn put_back_all(known: &Known) {
  for chat in list(known).change(|list| list.that_change_what_waits()) {
    // Else a picture that is read by now would let it go, with what is in the box then.
    sent::takes_back(&chat);
    if !chat.sending.get_untracked() {
      list(known).change(|list| list.keeps_changing(&chat));
    }
    // While it is being sent, the runner may have it already.
    while chat.changes_what_waits() && !chat.sending.get_untracked() {
      editing::leaves(&chat);
    }
  }
}

pub fn send_now(chat: &OpenChat, waiting: u64) {
  let has_number = |row: &&Arc<Waiting>| row.number == waiting;
  let row = chat
    .waiting
    .with_untracked(|rows| rows.iter().find(has_number).cloned());
  if row.is_some() {
    chat.sent_now.update(|sent| _ = Arc::make_mut(sent).insert(waiting));
  }
  let own = chat.clone();
  goes_on(
    chat,
    |chat| Ask::SendNow { chat, waiting },
    move |is_done| match row {
      Some(row) if is_done => is_told_anew(&own, row),
      Some(_) => is_no_longer_sent(&own, waiting),
      None => {}
    },
  );
}

fn is_no_longer_sent(chat: &OpenChat, waiting: u64) {
  chat.sent_now.update(|sent| _ = Arc::make_mut(sent).remove(&waiting));
}

/// The runner can tell of the row later than it answers.
fn is_told_anew(chat: &OpenChat, row: Arc<Waiting>) {
  let Some(known) = chat.known.upgrade().map(Known) else {
    return;
  };
  let (chat, connection) = (chat.clone(), known.0.connection.clone());
  known.spawn(async move {
    let waiting = row.number;
    let is_told = until(&chat.waiting, move |rows| {
      !rows.iter().any(|now| Arc::ptr_eq(now, &row))
    });
    // The next runner may never have heard of it.
    let is_lost = until(&connection, |now| {
      matches!(now, Connection::Again | Connection::Gone { .. })
    });
    tokio::select! {
      () = is_told => {}
      () = is_lost => {}
    }
    is_no_longer_sent(&chat, waiting);
  });
}

pub fn tell_now(chat: &OpenChat, untold: u64, with: Option<With>, then: impl FnOnce() + Send + 'static) {
  goes_on(chat, move |chat| Ask::TellNow { chat, untold, with }, |_| then());
}

pub fn change_goal(chat: &OpenChat, does: OfGoal) {
  goes_on(chat, |chat| Ask::Goal { chat, does }, |_| {});
}

pub fn compact(chat: &OpenChat, keep: &str, with: With) {
  let text = format!("/{} {keep}", Command::Compact.name());
  let message = Message {
    text: text.trim_end().to_owned(),
    images: Vec::new(),
    command: Some(Command::Compact),
  };
  let ask = |chat| Ask::Say {
    thinking_since: None,
    chat,
    message,
    with: with.fixed(),
    place: None,
  };
  goes_on(chat, ask, |_| {});
}

fn goes_on(chat: &OpenChat, ask: impl FnOnce(ChatId) -> Ask, then: impl FnOnce(bool) + Send + 'static) {
  let Some((known, id)) = of(chat) else {
    return then(false);
  };
  set(&chat.refused, None);
  let (window, chat, ask) = (Arc::downgrade(&known.0), chat.clone(), ask(id));
  known.spawn(async move {
    let done = async {
      bring_back(&window, &chat, id).await?;
      let known = window.upgrade().map(Known).ok_or(None)?;
      let done = asking(&known, ask);
      drop(known);
      done.await.map_err(Some)
    };
    let done = done.await;
    then(done.is_ok());
    if let Err(Some(no)) = done {
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}
