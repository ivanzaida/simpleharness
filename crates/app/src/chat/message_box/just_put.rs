use std::time::Duration;

use simpleharness_ui::clock::Clock;
use simpleharness_ui::presses::DOUBLE;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, Default)]
struct PutAt(Option<Duration>);

#[derive(Clone, Default)]
struct CameBackAt(Option<Duration>);

pub fn is_put(clock: &Clock, chat: &OpenChat) {
  chat.own(Key::Entry(0)).set(PutAt(Some(clock.passed())));
}

/// The second press of a double click, or of Enter, comes too late for the button: it finds the box, or a new chat with the
/// same button in the same place.
pub fn is_just_put(desk: &Desk, chat: &OpenChat) -> bool {
  let PutAt(at) = chat.own(Key::Entry(0)).get_untracked();
  is_just(desk, at)
}

pub fn comes_back(clock: &Clock, chat: &OpenChat) {
  is_put(clock, chat);
  chat.own(Key::Entry(0)).set(CameBackAt(Some(clock.passed())));
}

/// The first press on the cross, or of Esc, was for what lay over it. Right after the pencil such a press is meant.
pub fn has_just_come_back(desk: &Desk, chat: &OpenChat) -> bool {
  let CameBackAt(at) = chat.own(Key::Entry(0)).get_untracked();
  is_just(desk, at)
}

/// Whoever has pressed another key since then means the next press.
pub fn is_no_longer_just_put(chat: &OpenChat) {
  chat.own(Key::Entry(0)).set(PutAt(None));
  chat.own(Key::Entry(0)).set(CameBackAt(None));
}

fn is_just(desk: &Desk, at: Option<Duration>) -> bool {
  at.is_some_and(|at| desk.clock.passed().saturating_sub(at) < DOUBLE)
}
