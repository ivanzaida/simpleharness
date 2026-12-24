use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Ref, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_ui::menu::Handle;

use super::filed::{Files, OfProject};
use super::here::{Asked, Here};
use super::project::FIRST;
use crate::desk::Desk;
use crate::place::{Dialog, Dialogs, Place};

/// It leads the focus on when the row that has it goes.
#[derive(Clone)]
pub struct Onward {
  dialogs: Dialogs,
  within: Ref<Option<ChatId>>,
  asked: Asked,
}

struct Before {
  place: Place,
  is_archive: bool,
  lists: Lists,
}

/// One for each project, without chats if it is folded.
struct Lists(Vec<Arc<[ChatId]>>);

impl Onward {
  pub fn follow(
    ctx: &mut Ctx,
    desk: &Desk,
    files: &Files,
    here: &Here,
    is_archive: &Signal<bool>,
    new_chat: &ElementRef,
  ) -> Self {
    let onward = Self {
      dialogs: desk.dialogs.clone(),
      within: Ref::new(None),
      asked: Asked::default(),
    };
    let folds = [desk.known.remembered().folded.clone(), here.folded_in_archive.clone()];
    let (own, focus, new_chat) = (onward.clone(), ctx.focus_handle(), new_chat.clone());
    let (now, files, is_archive) = (desk.places.now().clone(), files.clone(), is_archive.clone());
    let before: Mutex<Option<Before>> = Mutex::default();
    ctx.on_effect(move || {
      let (place, is_archive, folds) = (now.get(), is_archive.get(), folds.each_ref().map(Signal::get));
      let lists = files.with(|files| Lists::of(&files.projects, is_archive, &folds[usize::from(is_archive)]));
      let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
      let last = before.replace(Before {
        place,
        is_archive,
        lists,
      });
      let (Some(last), Some(now)) = (last, &*before) else {
        return;
      };
      if last.place != now.place || last.is_archive != now.is_archive {
        own.within.set(None);
      }
      // With the one that is shown the page goes, and leads the focus to the next.
      let is_gone = |chat: &ChatId| last.lists.has(chat) && !now.lists.has(chat) && now.place != Place::Chat(*chat);
      let Some(gone) = own.within.get().filter(is_gone) else {
        return;
      };
      own.within.set(None);
      match last.lists.nearest(gone, &now.lists) {
        Some(chat) => own.leads_to(chat),
        None => focus.focus(&new_chat),
      }
    });
    onward
  }

  pub fn asked(&self) -> &Asked {
    &self.asked
  }

  pub fn leads_to(&self, chat: ChatId) {
    self.asked.asks_for(chat);
  }

  /// The focus goes back to the row from its menu, and from the question whether to delete the chat.
  pub fn watches(&self, ctx: &mut Ctx, chat: ChatId, row: &ElementRef, menu: &Handle) {
    let (own, row, menu) = (self.clone(), row.clone(), menu.clone());
    ctx.on_effect(move || {
      if row.focus_visible_within() {
        own.within.set(Some(chat));
      } else if !menu.is_open_untracked() && !own.is_asked_about(chat) {
        own.leaves(chat);
      }
    });
  }

  pub fn leaves(&self, chat: ChatId) {
    if self.within.get() == Some(chat) {
      self.within.set(None);
    }
  }

  fn is_asked_about(&self, chat: ChatId) -> bool {
    let asks = Dialog::DeleteChat { chat };
    let all = self.dialogs.all();
    all.with_untracked(|all| all.iter().any(|opened| *opened.dialog() == asks))
  }
}

impl Lists {
  fn of(projects: &[OfProject], is_archive: bool, folded: &BTreeSet<String>) -> Self {
    let lists = projects.iter().map(|own| match folded.contains(&own.folder) {
      true => Arc::default(),
      false => own.listed(is_archive).clone(),
    });
    Self(lists.collect())
  }

  fn has(&self, chat: &ChatId) -> bool {
    self.0.iter().any(|chats| chats.contains(chat))
  }

  fn nearest(&self, gone: ChatId, now: &Self) -> Option<ChatId> {
    let (list, at) = self.0.iter().enumerate().find_map(|(list, chats)| {
      let at = chats.iter().position(|chat| *chat == gone)?;
      Some((list, at))
    })?;
    let own = &self.0[list];
    let below = self.0[list + 1..].iter().filter_map(|chats| chats.first());
    // Of a project that shows more of them this is not the last row, but one that is there for certain.
    let above = self.0[..list].iter().rev();
    let above = above.filter_map(|chats| chats.iter().take(FIRST).next_back());
    let mut nearest = own[at + 1..]
      .iter()
      .chain(own[..at].iter().rev())
      .chain(below)
      .chain(above);
    nearest.find(|chat| now.has(chat)).copied()
  }
}
