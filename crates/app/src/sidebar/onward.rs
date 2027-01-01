use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::core::{ElementRef, Ref, Signal};
use simpleharness_ui::menu::Handle;

use super::filed::{Files, OfProject};
use super::here::{Asked, Here};
use super::project::FIRST;
use crate::computers::{ChatAt, Computers};
use crate::frame::room::{Layout, Part};
use crate::place::Dialog;
use crate::way::Stop;

#[derive(Clone)]
pub struct Onward {
  computers: Computers,
  files: Files,
  folded_in_archive: Signal<Arc<BTreeSet<String>>>,
  is_archive: Signal<bool>,
  focus: FocusHandle,
  new_chat: ElementRef,
  within: Ref<Option<Within>>,
  before: Ref<Option<Arc<Before>>>,
  asked: Asked,
}

#[derive(Clone, Copy)]
struct Within {
  chat: ChatAt,
  is_unmounted: bool,
  next: Option<Next>,
}

#[derive(Clone, Copy)]
enum Next {
  Chat(ChatAt),
  NewChat,
}

struct Before {
  stop: Stop,
  is_archive: bool,
  lists: Lists,
}

struct Lists(Vec<Arc<[ChatAt]>>);

impl Onward {
  pub fn new(
    ctx: &mut Ctx,
    computers: &Computers,
    files: &Files,
    here: &Here,
    is_archive: &Signal<bool>,
    new_chat: &ElementRef,
  ) -> Self {
    let own = Self {
      computers: computers.clone(),
      files: files.clone(),
      folded_in_archive: here.folded_in_archive.clone(),
      is_archive: is_archive.clone(),
      focus: ctx.focus_handle(),
      new_chat: new_chat.clone(),
      within: Ref::new(None),
      before: Ref::new(None),
      asked: Asked::default(),
    };
    own.forgets_off_the_page(ctx);
    own
  }

  /// Offstage nothing here hears of a layout, and it would lead on only once the sidebar is opened again.
  fn forgets_off_the_page(&self, ctx: &mut Ctx) {
    let Some(layout) = ctx.use_context::<Layout>() else {
      return;
    };
    let (own, is_on_page) = (self.clone(), layout.shows_chats());
    ctx.on_effect(move || {
      if !is_on_page.get() && own.within.get().is_some() {
        layout.focus().is_in_a_menu_of(Part::Sidebar);
      }
      own.within.set(None);
      own.before.set(None);
      own.asked.answers_all();
    });
  }

  pub fn asked(&self) -> &Asked {
    &self.asked
  }

  pub fn leads_to(&self, chat: ChatAt) {
    self.asked.asks_for(chat);
  }

  pub fn watches(&self, ctx: &mut Ctx, chat: ChatAt, row: &ElementRef, menu: &Handle) {
    let (own, row, menu) = (self.clone(), row.clone(), menu.clone());
    ctx.on_effect(move || match row.focus_visible_within() {
      true => own.within.set(Some(Within {
        chat,
        is_unmounted: false,
        next: None,
      })),
      false if own.can_come_back(chat, &menu) => {}
      false => own.leaves(chat),
    });
  }

  /// The focus of the row does not change when a press beside its menu or its question has closed that.
  pub fn after_layout_of_row(&self, chat: ChatAt, row: &ElementRef, menu: &Handle) {
    let has_focus = || row.focus_visible_within_signal().get_untracked();
    if self.within_row(chat).is_some() && !has_focus() && !self.can_come_back(chat, menu) {
      self.leaves(chat);
    }
  }

  pub fn unmounts(&self, chat: ChatAt) {
    if let Some(within) = self.within_row(chat) {
      self.within.set(Some(Within {
        is_unmounted: true,
        ..within
      }));
    }
  }

  /// Not as soon as the news of a chat come: that is on another thread, and what asks for the focus while the menu or the
  /// question is still there loses it as they close.
  pub fn after_layout(&self) {
    let Some(mut within) = self.within.get() else {
      return self.before.set(None);
    };
    let (chat, now) = (within.chat, Arc::new(self.now()));
    let last = self.before.get();
    self.before.set(Some(now.clone()));
    if let Some(last) = last {
      if last.stop != now.stop || last.is_archive != now.is_archive {
        return self.within.set(None);
      }
      // With the one that is shown the page goes, and leads the focus to the next.
      if last.lists.has(chat) && !now.lists.has(chat) && now.stop != chat.place() {
        let nearest = last.lists.nearest(chat, &now.lists);
        within.next = Some(nearest.map_or(Next::NewChat, Next::Chat));
      }
    }
    if !within.is_unmounted || within.next.is_some() && self.is_asked_about(chat) {
      return self.within.set(Some(within));
    }
    self.within.set(None);
    match within.next {
      Some(Next::Chat(chat)) => self.leads_to(chat),
      Some(Next::NewChat) => self.focus.focus(&self.new_chat),
      None => {}
    }
  }

  fn now(&self) -> Before {
    let is_archive = self.is_archive.get_untracked();
    let folded = match is_archive {
      true => &self.folded_in_archive,
      false => &self.computers.here().known.remembered().folded,
    };
    let folded = folded.get_untracked();
    Before {
      stop: self.computers.way().stop().get_untracked(),
      is_archive,
      lists: self.files.with(|files| Lists::of(&files.projects, is_archive, &folded)),
    }
  }

  fn within_row(&self, chat: ChatAt) -> Option<Within> {
    self.within.get().filter(|within| within.chat == chat)
  }

  fn leaves(&self, chat: ChatAt) {
    if self.within_row(chat).is_some() {
      self.within.set(None);
    }
  }

  fn can_come_back(&self, chat: ChatAt, menu: &Handle) -> bool {
    menu.is_open_or_still_drawn() || self.is_asked_about(chat)
  }

  fn is_asked_about(&self, chat: ChatAt) -> bool {
    let asks = Dialog::DeleteChat { chat: chat.chat };
    let desk = self.computers.of_untracked(chat.on);
    desk.is_some_and(|desk| desk.dialogs.has_or_still_draws(&asks))
  }
}

impl Lists {
  fn of(projects: &[OfProject], is_archive: bool, folded: &BTreeSet<String>) -> Self {
    let lists = projects.iter().map(|own| match folded.contains(&*own.project.id) {
      true => Arc::default(),
      false => own.listed(is_archive).clone(),
    });
    Self(lists.collect())
  }

  fn has(&self, chat: ChatAt) -> bool {
    self.0.iter().any(|chats| chats.contains(&chat))
  }

  fn place(&self, of: ChatAt) -> Option<(usize, usize)> {
    self.0.iter().enumerate().find_map(|(list, chats)| {
      let at = chats.iter().position(|chat| *chat == of)?;
      Some((list, at))
    })
  }

  fn nearest(&self, gone: ChatAt, now: &Self) -> Option<ChatAt> {
    let (list, at) = self.place(gone)?;
    let own = &self.0[list];
    let below = self.0[list + 1..].iter().filter_map(|chats| chats.first());
    // Of a project that shows more of them this is not the last row, but one that is there for certain.
    let above = self.0[..list].iter().rev();
    let above = above.filter_map(|chats| chats.iter().take(FIRST).next_back());
    let nearest = own[at + 1..]
      .iter()
      .chain(own[..at].iter().rev())
      .chain(below)
      .chain(above);
    nearest.copied().find(|chat| now.has(*chat))
  }
}
