use simpleharness_ui::clock::Clock;
use simpleharness_ui::presses::DOUBLE;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, Default)]
struct PutAt(Option<u64>);

#[derive(Clone, Default)]
struct CameBackAt(Option<u64>);

pub fn is_put(clock: &Clock, chat: &OpenChat) {
  chat.own(Key::Entry(0)).set(PutAt(Some(clock.now())));
}

/// The second press of a double click, or of Enter, comes too late for the button: it finds the box, or a new chat with the
/// same button in the same place.
pub fn is_just_put(desk: &Desk, chat: &OpenChat) -> bool {
  let PutAt(at) = chat.own(Key::Entry(0)).get_untracked();
  is_just(desk, at)
}

pub fn comes_back(clock: &Clock, chat: &OpenChat) {
  is_put(clock, chat);
  chat.own(Key::Entry(0)).set(CameBackAt(Some(clock.now())));
}

/// The first press on the cross, or of Esc, was for what lay over it. Right after the pencil such a press is meant.
pub fn has_just_come_back(desk: &Desk, chat: &OpenChat) -> bool {
  let CameBackAt(at) = chat.own(Key::Entry(0)).get_untracked();
  is_just(desk, at)
}

fn is_just(desk: &Desk, at: Option<u64>) -> bool {
  let since = at.and_then(|at| desk.clock.now().checked_sub(at));
  since.is_some_and(|since| u128::from(since) < DOUBLE.as_millis())
}
