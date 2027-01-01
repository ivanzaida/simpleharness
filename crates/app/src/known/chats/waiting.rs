use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::chat::{ChatId, Message, Picture, Waiting};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::OfGoal;
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut, With};
use simpleharness_ui::signals::set;

use super::sending::bring_back;
use super::{list, stand};
use crate::chat::message_box::in_turn::{all_boxes_close, in_turn};
use crate::chat::message_box::{editing, sent};
use crate::known::connection::{No, asking, number as connection, until_answered};
use crate::known::{GivenBack, InQueue, Known, OpenChat, TookOut, remembered};
use crate::story::Key;

/// It takes longer only if an agent is just getting the message. Who has it can then be unsure until the turn ends.
const PATIENCE: Duration = Duration::from_millis(300);

/// After `Some` nobody else has it any more.
type HeldPlanned = Result<Option<TakenOut>, Refusal>;

/// By the numbers of the messages, the connections over which they were taken out.
#[derive(Default)]
struct TakenOver(BTreeMap<u64, Option<u64>>);

fn of(chat: &OpenChat) -> Option<(Known, ChatId)> {
  chat.known.upgrade().map(Known).zip(chat.number.get_untracked())
}

fn took_out(answer: Result<Reply, No>) -> Result<TookOut, Refusal> {
  match answer.map_err(No::refusal)? {
    Reply::TookOut(Some(taken)) => Ok(TookOut::Here(taken.into())),
    Reply::TookOut(None) => Ok(TookOut::Gone),
    Reply::AgentHasIt => Ok(TookOut::AgentHasIt),
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  }
}

fn held_planned(answer: Result<Reply, No>) -> HeldPlanned {
  match answer.map_err(No::refusal)? {
    Reply::TookOut(taken) => Ok(taken),
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  }
}

/// `then` may hold nothing of the window, which can close before the answer comes.
pub fn take_out(chat: &OpenChat, waiting: u64, then: impl FnOnce(Result<TookOut, Refusal>) + Send + 'static) {
  let kept_open = chat.keep_open();
  takes_out(chat, waiting, then, move |chat, act| {
    in_turn(chat, move || {
      let _kept_open = kept_open;
      act();
    });
  });
}

/// It does not keep the chat open: one that is left with nothing is given up, but not while something can still come back.
pub fn remove(chat: &OpenChat, waiting: u64, then: impl FnOnce(Result<TookOut, Refusal>) + Send + 'static) {
  let own = chat.clone();
  let then = move |taken: Result<TookOut, Refusal>| {
    if let Ok(TookOut::Here(_)) = taken {
      let_go(&own, waiting);
    }
    then(taken);
  };
  takes_out(chat, waiting, then, |_, act| act());
}

pub fn let_go(chat: &OpenChat, waiting: u64) {
  if let Some((known, id)) = of(chat) {
    let let_go = asking(&known, Ask::LetGo { chat: id, waiting });
    // The next runner sends nothing by itself.
    known.spawn(async move { drop(let_go.await) });
  }
}

fn takes_out(
  chat: &OpenChat,
  waiting: u64,
  then: impl FnOnce(Result<TookOut, Refusal>) + Send + 'static,
  acts: impl FnOnce(&OpenChat, Box<dyn FnOnce() + Send>) + Send + 'static,
) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let over = connection(&known);
  let mut asked = Box::pin(asking(&known, Ask::TakeOut { chat: id, waiting }));
  let (is_late, runtime) = (known.0.clock.after(PATIENCE), known.0.runtime.clone());
  let chat = chat.clone();
  let then = {
    let own = chat.clone();
    move |taken: Result<TookOut, Refusal>| {
      let chat = own.clone();
      let act = move || {
        if let Ok(TookOut::Here(_)) = taken {
          let taken_over = chat.own::<TakenOver>(Key::Entry(0));
          taken_over.update(|TakenOver(all)| _ = all.insert(waiting, over));
        }
        let is_there = |all: &Arc<BTreeMap<u64, GivenBack>>| all.get(&waiting).is_some_and(|given| given.is_answered);
        if taken.is_ok() && chat.given_back.with_untracked(is_there) {
          chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&waiting));
        }
        then(taken);
        if let Some(known) = chat.known.upgrade().map(Known) {
          known.has_unsent();
        }
        if chat.asked_back.with_untracked(|asked| asked.contains(&waiting)) {
          chat
            .asked_back
            .update(|asked| _ = Arc::make_mut(asked).remove(&waiting));
        }
      };
      acts(&own, Box::new(act));
    }
  };
  known.spawn(async move {
    tokio::select! {
      biased;
      answer = &mut asked => return then(took_out(answer)),
      () = is_late => {}
    }
    // A closing window does not wait for this. The message then stays where it waits.
    runtime.spawn(async move {
      chat.asked_back.update(|asked| _ = Arc::make_mut(asked).insert(waiting));
      let answer = asked.await;
      then(match answer {
        // Whoever has pressed is elsewhere by now, and the row itself says that it is not sent.
        Err(No::Lost(_)) => Ok(TookOut::Gone),
        answer => took_out(answer),
      });
    });
  });
}

/// `then` may hold nothing of the window, which can close before the answer comes.
pub fn hold_planned(chat: &OpenChat, planned: u64, then: impl FnOnce(HeldPlanned) + Send + 'static) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let held = asking(&known, Ask::HoldPlanned { chat: id, planned });
  let (chat, kept_open) = (chat.clone(), chat.keep_open());
  known.spawn(async move {
    let held = held_planned(held.await);
    in_turn(&chat, move || {
      let _kept_open = kept_open;
      then(held);
    });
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
        chat.is_held_again(planned, held_planned(held));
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

pub fn put_back(chat: &OpenChat, place: InQueue, taken: TakenOut) {
  puts_back(chat, place, taken, once());
}

/// Without it the runner goes by the number of the message alone, which another window can have changed.
fn once() -> Option<u64> {
  let mut bytes = [0; 8];
  getrandom::fill(&mut bytes).ok()?;
  // The database of the runner has numbers with a sign.
  Some(u64::from_ne_bytes(bytes) >> 1)
}

fn puts_back(chat: &OpenChat, place: InQueue, taken: TakenOut, once: Option<u64>) {
  let ask = move |chat, waiting, message, with| Ask::PutBack {
    chat,
    waiting,
    message,
    with,
    once,
  };
  gives_back(chat, place, taken, ask, move |chat, number, _| {
    chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&number));
    chat.let_go(number);
  });
}

/// Refused, the runner itself puts it back as it was. It cannot if it has never heard of the change, or has begun or lost this
/// window since the message was taken out. Whether it did before the connection was lost, only the runner knows: if so, it does
/// nothing when it is asked once more.
pub fn put_back_changed(chat: &OpenChat, place: InQueue, changed: TakenOut, as_it_was: TakenOut) {
  let once = once();
  let ask = move |chat, waiting, message, with| Ask::PutBackChanged {
    chat,
    waiting,
    message,
    with,
    once,
  };
  let changed_place = with_message(place.clone(), &changed.message);
  gives_back(chat, changed_place, changed, ask, move |chat, number, refusal| {
    let mut before = None;
    let taken_over = chat.own::<TakenOver>(Key::Entry(0));
    taken_over.update(|TakenOver(all)| before = all.remove(&number).flatten());
    let now = chat.known.upgrade().and_then(|known| connection(&Known(known)));
    let may_be_lost = refusal.told.key == "runner.not_sent" || before.is_none() || before != now;
    if may_be_lost && !stand(chat).change(|stand| stand.has_entered(number)) {
      puts_back(chat, place, as_it_was, once);
    } else {
      chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&number));
    }
  });
}

fn with_message(place: InQueue, message: &Message) -> InQueue {
  let pictures = message.images.iter().map(|image| Picture {
    name: String::new(),
    media_type: image.media_type.clone(),
  });
  let row = Waiting {
    words: message.text.clone(),
    pictures: pictures.collect(),
    command: message.command.clone(),
    ..Waiting::clone(&place.row)
  };
  InQueue {
    row: row.into(),
    ..place
  }
}

fn gives_back(
  chat: &OpenChat,
  place: InQueue,
  taken: TakenOut,
  ask: impl FnOnce(ChatId, u64, Message, With) -> Ask,
  when_refused: impl FnOnce(&OpenChat, u64, &Refusal) + Send + 'static,
) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let (chat, kept_open, message) = (chat.clone(), chat.keep_open(), taken.message.clone());
  let (number, row) = (place.row.number, place.row.clone());
  let ask = ask(id, number, taken.message, taken.with.fixed());
  chat.given_back.update(|all| {
    let is_answered = false;
    Arc::make_mut(all).insert(number, GivenBack { place, is_answered });
  });
  let when_lost = {
    let chat = chat.clone();
    move || {
      stand(&chat).change(|stand| stand.goes_back_later(&row));
      chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&number));
    }
  };
  until_answered(&known, ask, when_lost, move |known, answer| {
    let _kept_open = kept_open;
    let has_entered = stand(&chat).change(|stand| {
      stand.went_back(number, &answer);
      stand.has_entered(number)
    });
    match answer {
      Ok(Reply::WentBackBefore) => chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&number)),
      Ok(_) if has_entered => chat.given_back.update(|all| _ = Arc::make_mut(all).remove(&number)),
      // If an agent has read it meanwhile, it is not there any more.
      Ok(_) => chat.given_back.update(|all| {
        if let Some(given) = Arc::make_mut(all).get_mut(&number) {
          given.is_answered = true;
        }
      }),
      Err(no) => {
        chat.draft.begins_with_message(message);
        remembered::changed(known);
        let refusal = no.refusal();
        when_refused(&chat, number, &refusal);
        chat.refused.set(Some(refusal.into()));
      }
    }
  });
}

/// Of a window that closes nobody else knows what it has taken out.
pub fn put_back_all(known: &Known) {
  let open = list(known).change(|list| list.all_open());
  open.iter().for_each(all_boxes_close);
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
  goes_on(chat, |chat| Ask::SendNow { chat, waiting }, || {});
}

/// Which one it is and whether there is any, the runner alone knows. So the chat comes out of the archive there as well.
pub fn send_first(chat: &OpenChat) {
  let Some((known, id)) = of(chat) else {
    return;
  };
  let before = chat.refused.get_untracked();
  let (chat, sent) = (chat.clone(), asking(&known, Ask::SendFirst { chat: id }));
  known.spawn(async move {
    match sent.await {
      Ok(Reply::SentFirst(true)) if chat.refused.get_untracked() == before => set(&chat.refused, None),
      Ok(_) => {}
      Err(no) => chat.refused.set(Some(no.refusal().into())),
    }
  });
}

pub fn tell_now(chat: &OpenChat, untold: u64, with: Option<With>, then: impl FnOnce() + Send + 'static) {
  goes_on(chat, move |chat| Ask::TellNow { chat, untold, with }, then);
}

pub fn change_goal(chat: &OpenChat, does: OfGoal) {
  goes_on(chat, |chat| Ask::Goal { chat, does }, || {});
}

pub fn compact(chat: &OpenChat, keep: &str, with: With) {
  let text = format!("/{} {keep}", Command::Compact.name());
  let message = Message {
    text: text.trim_end().to_owned(),
    images: Vec::new(),
    command: Some(Command::Compact),
    device: None,
  };
  let ask = |chat| Ask::Say {
    thinking_since: None,
    chat,
    message,
    with: with.fixed(),
    place: None,
  };
  goes_on(chat, ask, || {});
}

fn goes_on(chat: &OpenChat, ask: impl FnOnce(ChatId) -> Ask, then: impl FnOnce() + Send + 'static) {
  let Some((known, id)) = of(chat) else {
    return then();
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
    then();
    if let Err(Some(no)) = done {
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}
