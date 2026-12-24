use simpleharness_ui::clock::Clock;
use simpleharness_ui::presses::DOUBLE;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, Default)]
struct PutAt(Option<u64>);

pub fn is_put(clock: &Clock, chat: &OpenChat) {
  chat.own(Key::Entry(0)).set(PutAt(Some(clock.now())));
}

/// The second press of a double click, or of Enter, comes too late for the button: it finds the box, or a new chat with the
/// same button in the same place.
pub fn is_just_put(desk: &Desk, chat: &OpenChat) -> bool {
  let PutAt(at) = chat.own(Key::Entry(0)).get_untracked();
  let since = at.and_then(|at| desk.clock.now().checked_sub(at));
  since.is_some_and(|since| u128::from(since) < DOUBLE.as_millis())
}
