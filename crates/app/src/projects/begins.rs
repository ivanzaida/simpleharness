use std::iter::once;

use simpleharness_ui::signals::set;

use crate::chat::attached::queue::{Queue, change};
use crate::chat::slash::has_come_from_elsewhere;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Place;
use crate::projects::all::{Project, of_all, used_last};

/// Also from the settings: the chat that was shown last is still known there.
pub(crate) fn new_chat(desk: &Desk) {
  let desks = desk.all();
  let others = desks.iter().filter(|other| *other != desk);
  let drafted = once(desk).chain(others).find_map(|desk| {
    let project = desk.known.project_of_draft()?;
    Some((desk.clone(), project))
  });
  if let Some((desk, project)) = drafted {
    return goes_to_new(&desks, &desk, project);
  }
  let (projects, last) = (
    of_all(&desks),
    desk.known.shown().get_untracked().project.get_untracked(),
  );
  let last = last.and_then(|last| projects.iter().find(|own| own.is_at(desk.computer, &last)));
  if let Some(project) = last.or(projects.first())
    && let Some((desk, folder)) = used_last(&desks, project)
  {
    goes_to_new(&desks, &desk, folder.to_string());
  }
}

/// What is written goes along, also to another computer. It stays here if that one was never there: nothing is shown of it then,
/// and what was written there before is not known yet.
pub(crate) fn begin_chat_in(desk: &Desk, project: &Project) {
  if let Some((desk, folder)) = used_last(&desk.all(), project) {
    begin_chat(&desk, &folder);
  }
}

pub(crate) fn begin_chat(desk: &Desk, folder: &str) {
  let desks = desk.all();
  let new = desk.known.new_chat();
  let has_begun = desk.known.has_begun().get_untracked();
  for other in desks.iter().filter(|other| has_begun && *other != desk) {
    let from = other.known.new_chat();
    if is_free(&new) && is_free(&from) && !from.draft.is_empty() && new.draft.is_empty() {
      hands_over(&from, &new);
      other.known.has_unsent();
      desk.known.has_unsent();
    }
  }
  let has_moved = desk.known.move_new(folder);
  let now = desk.places.now().get_untracked();
  // There is only one new chat, so a step back would lead to the same.
  if has_moved && matches!(now, Place::NewChat { .. }) {
    let project = Some(folder.to_owned());
    desk.places.becomes(&now, &Place::NewChat { project });
  }
  goes_to_new(&desks, desk, folder.to_owned());
}

fn goes_to_new(desks: &[Desk], desk: &Desk, project: String) {
  for other in desks.iter().filter(|other| *other != desk) {
    let new = other.known.new_chat();
    if is_free(&new) && new.draft.is_empty() {
      let way = desk.places.way();
      way.new_chat_moves(other.computer, desk.computer, &project);
    }
  }
  let new = Place::NewChat { project: Some(project) };
  let now = desk.places.now().get_untracked();
  // The page that the window begins with shows this one already, so there would be a step back to the same.
  if now == (Place::NewChat { project: None }) {
    desk.places.becomes(&now, &new);
  }
  desk.places.go(new);
}

fn is_free(new: &OpenChat) -> bool {
  !new.sending.get_untracked()
}

fn hands_over(from: &OpenChat, to: &OpenChat) {
  let (from_draft, to_draft) = (&from.draft, &to.draft);
  set(&to_draft.text, from_draft.text.get_untracked());
  set(&to_draft.picked, from_draft.picked.get_untracked());
  set(&to_draft.left_at, from_draft.left_at.get_untracked());
  change(&Queue::of(from), |queue| queue.hands_over(from_draft, to_draft));
  from_draft.is_emptied();
  has_come_from_elsewhere(to);
}
