use std::mem;
use std::sync::Arc;

use lurq::core::Effect;
use simpleharness_link::chat::{ChatId, Goes, Now, Waiting};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::worktree::Stage;
use simpleharness_ui::signals::set;

use super::sending::is_new_again;
use super::show_again;
use crate::known::connection::asking;
use crate::known::{Known, OpenChat, Opening, lock, remembered};

/// The first message of a chat waits with the runner until the worktree is made. If that comes to nothing, it is not lost and the
/// chat does not begin in the project instead: the words are in the box of a new chat again, with the reason. A chat in which
/// something is planned stays as it is, for that would be deleted with it.
pub fn brings_back_what_waited(known: &Known) -> Effect {
  let known = Arc::downgrade(&known.0);
  Effect::new(move || {
    let Some(known) = known.upgrade().map(Known) else {
      return;
    };
    let chat = known.0.shown.get();
    let Some((id, waited)) = has_come_to_nothing(&chat) else {
      return;
    };
    if !mem::replace(&mut lock(&chat.keeping).comes_back, true) {
      comes_back(&known, &chat, id, waited);
    }
  })
}

struct Waited {
  numbers: Vec<u64>,
  why: Option<Refusal>,
}

fn has_come_to_nothing(chat: &OpenChat) -> Option<(ChatId, Waited)> {
  let (id, listed, waiting) = (chat.number.get(), chat.listed.get(), chat.waiting.get());
  let is_read = chat.opening.get() == Opening::There;
  let says_nothing = chat.lines.with(|lines| lines.is_empty());
  let (is_sending, is_editing) = (chat.sending.get(), chat.editing.with(Option::is_some));
  let has_planned = has_planned(chat, &waiting);
  let listed = listed.filter(|_| is_read && says_nothing && !is_sending && !is_editing && !has_planned)?;
  let is_wanted = listed
    .chat
    .worktree
    .as_ref()
    .is_some_and(|worktree| worktree.stage == Stage::Wanted);
  if !is_wanted || listed.chat.now != Now::Idle {
    return None;
  }
  let mut why = None;
  for row in waiting.iter() {
    match &row.goes {
      Goes::NotSent(refusal) => why = why.or_else(|| refusal.clone()),
      Goes::Now | Goes::AfterStep | Goes::AfterTurn(_) => return None,
    }
  }
  let numbers: Vec<_> = waiting.iter().map(|row| row.number).collect();
  Some((id?, Waited { numbers, why })).filter(|(_, waited)| !waited.numbers.is_empty())
}

fn has_planned(chat: &OpenChat, waiting: &[Arc<Waiting>]) -> bool {
  let is_next = chat
    .listed
    .with(|listed| listed.as_ref().is_some_and(|listed| listed.chat.next_planned.is_some()));
  let is_there = chat.planned.with(|planned| !planned.is_empty());
  is_next || is_there || waiting.iter().any(|row| row.was_for.is_some() || row.is_missed)
}

fn comes_back(known: &Known, chat: &OpenChat, id: ChatId, waited: Waited) {
  // The first one is to stand before the others.
  let numbers = waited.numbers.iter().rev().copied();
  let taken: Vec<_> = numbers
    .map(|waiting| asking(known, Ask::TakeOut { chat: id, waiting }))
    .collect();
  let (window, chat) = (Arc::downgrade(&known.0), chat.clone());
  known.spawn(async move {
    let (mut has_any, mut has_all) = (false, true);
    for taken in taken {
      // Another window can have been faster.
      let Ok(Reply::TookOut(Some(taken))) = taken.await else {
        has_all = false;
        continue;
      };
      has_any = true;
      chat.draft.begins_with_message(taken.message);
      set(&chat.chosen, Some(taken.with));
    }
    if let Some(known) = window.upgrade().map(Known) {
      if has_any {
        set(&chat.refused, waited.why.map(Into::into));
        if has_all && has_nothing_but(&chat, &waited.numbers) {
          is_new_again(&known, &chat, id);
        }
        remembered::changed(&known);
      }
      lock(&chat.keeping).comes_back = false;
      show_again(&known);
    }
  });
}

/// Meanwhile another window can have sent or planned something in it.
fn has_nothing_but(chat: &OpenChat, taken: &[u64]) -> bool {
  let waiting = chat.waiting.get_untracked();
  let is_idle = !chat.is_at_work();
  is_idle && !has_planned(chat, &waiting) && waiting.iter().all(|row| taken.contains(&row.number))
}
