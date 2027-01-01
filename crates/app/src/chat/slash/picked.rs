use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use simpleharness_link::commands::Command;
use simpleharness_ui::message_box::{Edit, How};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::slash;

use super::skills::Skill;
use crate::chat::message_box::sent::forgets_picked_when_sent;
use crate::known::{Draft, OpenChat};
use crate::story::Key;

/// Ctrl+Z and Ctrl+Y bring back a text only, and the same one can have stood there once picked and once written by hand.
#[derive(Default)]
struct WithTexts {
  picked: HashMap<u64, Command>,
  hashes: RandomState,
}

impl WithTexts {
  fn of(&self, draft: &Draft, text: &str) -> u64 {
    self.hashes.hash_one((draft.text.id(), text))
  }

  fn stood_with(&mut self, draft: &Draft, text: &str, picked: Option<&Command>) {
    match picked {
      Some(picked) => _ = self.picked.insert(self.of(draft, text), picked.clone()),
      None if self.picked.is_empty() => {}
      None => _ = self.picked.remove(&self.of(draft, text)),
    }
  }
}

pub fn hears_edit(chat: &OpenChat, edit: &Edit<'_>) {
  let (draft, with_texts) = (chat.in_box_untracked(), chat.own::<WithTexts>(Key::Entry(0)));
  let stands = |picked: &Command| slash::written(edit.before, picked.name()).is_some();
  let picked = draft.picked.get_untracked().filter(stands);
  let can_come_back = !matches!(
    edit.how,
    How::Writes {
      goes_on_typing: true,
      ..
    }
  );
  if can_come_back {
    with_texts.update(|all| all.stood_with(&draft, edit.before, picked.as_ref()));
  }
  let stays = match &edit.how {
    How::BringsBack => with_texts.with_untracked(|all| {
      let own = (!all.picked.is_empty()).then(|| all.of(&draft, edit.after))?;
      all.picked.get(&own).cloned()
    }),
    How::Writes { in_place_of, .. } => {
      picked.filter(|picked| slash::is_left_alone(picked.name(), edit.before, in_place_of, edit.after))
    }
  };
  set(&draft.picked, stays);
}

pub fn forgets_all_but(chat: &OpenChat, usable: &[Skill]) {
  let is_there = |picked: &Command| {
    let mut usable = usable.iter().filter(|skill| skill.can_be_used());
    usable.any(|skill| skill.command() == *picked)
  };
  let with_texts = chat.own::<WithTexts>(Key::Entry(0));
  with_texts.update(|all| all.picked.retain(|_, picked| is_there(picked)));
  let picked = &chat.draft.picked;
  set(picked, picked.get_untracked().filter(is_there));
  if chat.editing.with_untracked(Option::is_none) {
    forgets_picked_when_sent(chat, is_there);
  }
}
