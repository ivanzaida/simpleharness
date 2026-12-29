use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::Arc;
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::Waiting;
use simpleharness_link::messages::{TakenOut, With};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::{set, until};

use super::just_put::{is_just_put, is_put};
use super::sent::is_taken;
use super::through::stand_before;
use crate::chat::refused::{ReadAlready, forget_all_refused};
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, Held, OpenChat};
use crate::story::Key;

/// The answer can come before the news of the chat.
const UNTIL_TOLD: Duration = Duration::from_secs(5);

/// The runner answers each time with the whole message, and may need longer than a double click.
#[derive(Default)]
struct AskedFor {
  latest_presses: BTreeMap<u64, Press>,
}

/// What was pressed while a message was on its way, the last one last.
#[derive(Default)]
struct PressedTooEarly(Vec<(u64, Duration)>);

struct Press {
  at: Duration,
  draft_in_box: Draft,
  text_in_box: String,
}

impl Press {
  fn made(at: Duration, chat: &OpenChat) -> Self {
    let draft_in_box = chat.in_box_untracked();
    Self {
      at,
      text_in_box: draft_in_box.text.get_untracked(),
      draft_in_box,
    }
  }

  /// Its pictures do not count: one that was attached before the press can have been read only now.
  fn is_box_as_before(&self, chat: &OpenChat) -> bool {
    let draft = chat.in_box_untracked();
    draft == self.draft_in_box && draft.text.with_untracked(|text| *text == self.text_in_box)
  }

  fn has_gone_on(&self, chat: &OpenChat) -> bool {
    chat.sending.get_untracked() || !chat.is_shown() || !self.is_box_as_before(chat)
  }
}

impl AskedFor {
  /// Whoever has pressed for another one since then still gets that, on top of this one.
  fn puts(&mut self, chat: &OpenChat, pressed: Duration, into_the_box: impl FnOnce()) {
    let presses = self.latest_presses.values_mut();
    let later: Vec<_> = presses
      .filter(|press| press.at > pressed && press.is_box_as_before(chat))
      .collect();
    into_the_box();
    for press in later {
      *press = Press::made(press.at, chat);
    }
  }
}

pub fn changes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  if is_just_put(desk, chat) || is_asked_back(chat, waiting) {
    return;
  }
  let pressed = desk.clock.passed();
  match chat.sending.get_untracked() {
    true => brings_once_it_is_sent(desk, chat, waiting, pressed),
    false => brings(&desk.clock, chat, waiting, pressed),
  }
  // lurq keeps the focus there when the box gets another text.
  goes_to_the_box(desk, chat);
}

fn is_asked_back(chat: &OpenChat, waiting: u64) -> bool {
  chat.asked_back.with_untracked(|asked| asked.contains(&waiting))
}

/// The box is emptied when the message in it is taken. The runner can have told of its row before that.
fn brings_once_it_is_sent(desk: &Desk, chat: &OpenChat, waiting: u64, pressed: Duration) {
  let too_early = chat.own::<PressedTooEarly>(Key::Entry(0));
  let mut is_first = false;
  too_early.update(|PressedTooEarly(presses)| {
    is_first = presses.is_empty();
    presses.retain(|(before, _)| *before != waiting);
    presses.push((waiting, pressed));
  });
  if !is_first {
    return;
  }
  let (clock, chat, sent) = (desk.clock.clone(), chat.clone(), chat.in_box_untracked());
  desk.spawn(async move {
    until(&chat.sending, |is_sending| !is_sending).await;
    let mut presses = Vec::new();
    too_early.update(|PressedTooEarly(all)| presses = mem::take(all));
    // One that was refused or taken back is still in the box, and is what the person has to do with now.
    if !chat.is_shown() || !is_taken(&chat, &sent) {
      return;
    }
    for (waiting, pressed) in presses {
      if !is_asked_back(&chat, waiting) {
        brings(&clock, &chat, waiting, pressed);
      }
    }
  });
}

fn brings(clock: &Clock, chat: &OpenChat, waiting: u64, pressed: Duration) {
  if chat
    .planned
    .with_untracked(|planned| planned.iter().any(|row| row.number == waiting))
  {
    return brings_a_planned(clock, chat, waiting, pressed);
  }
  let rows = chat.waiting.get_untracked();
  let Some(row) = rows.iter().find(|row| row.number == waiting).cloned() else {
    return;
  };
  let (clock, own, before) = (clock.clone(), chat.clone(), in_box(chat));
  let stand_before = stand_before(chat, waiting);
  chat.take_out(waiting, move |taken| match taken {
    Ok(Some(taken)) if has_gone_on(&own, waiting, &before) => own.put_back(row, taken),
    Ok(Some(taken)) => {
      comes(&clock, &own, pressed, (row, stand_before), taken);
    }
    Ok(None) => says_who_has_it(&own, &row),
    Err(refusal) => own.refused.set(Some(refusal.into())),
  });
}

fn brings_a_planned(clock: &Clock, chat: &OpenChat, planned: u64, pressed: Duration) {
  let asked_for = chat.own::<AskedFor>(Key::Entry(0));
  let mut is_new = false;
  asked_for.update(|asked| {
    let press = Press::made(pressed, chat);
    is_new = asked.latest_presses.insert(planned, press).is_none();
  });
  if is_new {
    let (clock, own) = (clock.clone(), chat.clone());
    chat.hold_planned(planned, move |held| {
      // Two answers can come at once, and each looks at what the other one changes.
      asked_for.update(|asked| {
        let press = asked
          .latest_presses
          .remove(&planned)
          .expect("only its answer takes it out");
        match held {
          Ok(Some(_)) if press.has_gone_on(&own) => own.let_go_planned(planned),
          Ok(Some(taken)) => {
            let with = taken.with.clone();
            let (held, draft) = Held::taken(taken);
            let what = Edits::Planned {
              number: planned,
              held: Signal::new(held),
              chosen_before: own.chosen.get_untracked(),
            };
            asked.puts(&own, press.at, || is_in_box(&clock, &own, draft, with, what));
          }
          Ok(None) => {}
          Err(refusal) => own.refused.set(Some(refusal.into())),
        }
      });
    });
  }
}

/// It can also be gone because another window has it, and then there is nothing to say.
pub fn says_who_has_it(chat: &OpenChat, row: &Waiting) {
  let (chat, number, agent) = (chat.clone(), row.number, row.by.agent.clone());
  let Some((runtime, too_long)) = chat.runs_for(UNTIL_TOLD) else {
    return;
  };
  runtime.spawn(async move {
    tokio::select! {
      () = until(&chat.entered, move |entered| entered.contains(&number)) => {
        set(&chat.own(Key::Entry(0)), ReadAlready(Some(agent)));
      }
      () = too_long => {}
    }
  });
}

pub type InBox = (Draft, String, Arc<[Attached]>);

pub fn in_box(chat: &OpenChat) -> InBox {
  let draft = chat.in_box_untracked();
  let (text, pictures) = (draft.text.get_untracked(), draft.pictures.get_untracked());
  (draft, text, pictures)
}

/// If it takes long, the person does something else, and the rest of a sentence would go on in the message that comes.
pub fn has_gone_on(chat: &OpenChat, waiting: u64, before: &InBox) -> bool {
  let is_late = is_asked_back(chat, waiting);
  chat.sending.get_untracked() || is_late && (!chat.is_shown() || in_box(chat) != *before)
}

fn comes(
  clock: &Clock,
  chat: &OpenChat,
  pressed: Duration,
  (row, before): (Arc<Waiting>, BTreeSet<u64>),
  taken: TakenOut,
) {
  let TakenOut { message, with, .. } = taken.clone();
  let draft = Draft::of(message);
  let what = Edits::Waiting {
    row,
    before,
    taken: taken.into(),
    chosen_before: chat.chosen.get_untracked(),
  };
  let asked_for = chat.own::<AskedFor>(Key::Entry(0));
  asked_for.update(|asked| asked.puts(chat, pressed, || is_in_box(clock, chat, draft, with, what)));
}

fn is_in_box(clock: &Clock, chat: &OpenChat, draft: Draft, with: With, what: Edits) {
  forget_all_refused(chat);
  let editing = Editing {
    draft,
    what,
    stood_there_before: chat.editing.get_untracked(),
  };
  chat.chosen.set(Some(with));
  chat.editing.set(Some(Arc::new(editing)));
  is_put(clock, chat);
}

pub fn removes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let own = chat.clone();
  let rows = chat.waiting.get_untracked();
  let row = rows.iter().find(|row| row.number == waiting).cloned();
  chat.take_out(waiting, move |taken| match taken {
    Ok(Some(_)) => {}
    Ok(None) => row.iter().for_each(|row| says_who_has_it(&own, row)),
    Err(refusal) => own.refused.set(Some(refusal.into())),
  });
  goes_to_the_box(desk, chat);
}

pub fn sends_now(desk: &Desk, chat: &OpenChat, waiting: u64) {
  chat.send_now(waiting);
  goes_to_the_box(desk, chat);
}

/// A second Enter that was meant for the row sends nothing there, and a second Up brings no other message.
fn goes_to_the_box(desk: &Desk, chat: &OpenChat) {
  is_put(&desk.clock, chat);
  desk.places.to_message_box();
}
