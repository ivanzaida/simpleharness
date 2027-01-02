use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Ref, Signal};
use simpleharness_ui::menu::OnPage;
use simpleharness_ui::signals::set;

use super::filed::Files;
use crate::computers::{ChatAt, Computers};
use crate::frame::room::{Layout, Part};
use crate::place::Place;
use crate::projects::fold_in;

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
  pub chat: ChatAt,
  pub project: Arc<str>,
  pub is_archived: bool,
}

#[derive(Clone)]
pub struct Here {
  pub row: Memo<Option<Arc<Row>>>,
  pub folded_in_archive: Signal<Arc<BTreeSet<String>>>,
  asked: Asked,
  opened_for_a_chat: Ref<Option<Arc<str>>>,
  on_page: Option<Memo<bool>>,
}

#[derive(Clone)]
pub struct Asked {
  last: Signal<Option<(ChatAt, u64)>>,
  answered: Ref<u64>,
}

struct Before {
  asks: u64,
  row: Option<Arc<Row>>,
}

impl Here {
  pub fn follow(ctx: &mut Ctx, computers: &Computers, files: &Files, is_archive: &Signal<bool>) -> Self {
    let row = {
      let (stop, files) = (computers.way().stop().clone(), files.clone());
      ctx.memo(move || {
        let at = ChatAt::of(&stop.get());
        files.with(|files| {
          let chat = at?;
          Some(Arc::new(Row {
            chat,
            project: files.project_of(chat)?.clone(),
            is_archived: files.chat(chat)?.shown.chat.put_away,
          }))
        })
      })
    };
    let here = Self {
      row,
      folded_in_archive: Signal::new(Arc::default()),
      asked: Asked::default(),
      opened_for_a_chat: Ref::new(None),
      on_page: ctx.use_context::<OnPage>().map(|OnPage(is_on_page)| is_on_page),
    };
    here.asks_as_it_opens(ctx, computers);
    let (shows, desk, is_archive) = (here.clone(), computers.here().clone(), is_archive.clone());
    let computers = computers.clone();
    let before: Mutex<Option<Before>> = Mutex::default();
    ctx.on_effect(move || {
      let asks = computers.all().iter().map(|desk| desk.places.asks().get()).sum();
      let has_begun = desk.known.has_begun().get();
      let (now, row) = (computers.way().now().get(), shows.row.get());
      if !has_begun {
        return;
      }
      let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
      let last = before.take();
      // After the settings one is where one was, and a chat of which nothing is known yet comes later.
      let stays = matches!(now, Place::Settings(_) | Place::Chat(_));
      *before = Some(Before {
        asks,
        row: row.clone().or_else(|| last.as_ref()?.row.clone().filter(|_| stays)),
      });
      drop(before);
      let Some(row) = row else { return };
      // One that is archived while it is shown is left in a moment, and leads nobody into the archive.
      let is_shown = |last: &Row| {
        let comes_back = last.is_archived && !row.is_archived;
        last.chat == row.chat && !comes_back
      };
      let shown = last.as_ref().filter(|last| last.asks == asks);
      if shown.and_then(|last| last.row.as_deref()).is_some_and(is_shown) {
        return;
      }
      set(&is_archive, row.is_archived);
      // What the window begins with may have been folded over the chat before it was closed.
      if last.is_some() {
        shows.opened_for_a_chat.set(Some(row.project.clone()));
        let folded = match row.is_archived {
          true => &shows.folded_in_archive,
          false => &desk.known.remembered().folded,
        };
        fold_in(folded, &row.project, false);
      }
      shows.asked.asks_for(row.chat);
    });
    here
  }

  /// Over the page it opens where it was scrolled to, and the window can have been higher then.
  fn asks_as_it_opens(&self, ctx: &mut Ctx, computers: &Computers) {
    let Some(layout) = ctx.use_context::<Layout>() else {
      return;
    };
    let (now, asked) = (computers.way().stop().clone(), self.asked.clone());
    ctx.watch(layout.laid_over(), move |laid_over| {
      if *laid_over == Some(Part::Sidebar)
        && let Some(id) = ChatAt::of(&now.get_untracked())
      {
        asked.asks_for(id);
      }
    });
  }

  pub fn asked(&self) -> &Asked {
    &self.asked
  }

  pub fn is_opening(&self, project: &str) -> bool {
    self.asked.is_waited_for() && self.opened_for_a_chat.with(|opened| opened.as_deref() == Some(project))
  }

  pub fn is_news(&self, asked: u64) -> bool {
    let is_on_page = || self.on_page.as_ref().is_none_or(Memo::get);
    self.asked.is_news(asked) && is_on_page()
  }
}

impl Default for Asked {
  fn default() -> Self {
    Self {
      last: Signal::new(None),
      answered: Ref::new(0),
    }
  }
}

impl Asked {
  pub fn asks_for(&self, chat: ChatAt) {
    self.last.update(|last| {
      let before = last.map_or(0, |(_, number)| number);
      *last = Some((chat, before + 1));
    });
  }

  pub fn waits_for(&self) -> Option<ChatAt> {
    let last = self.last.get().filter(|(_, number)| self.is_news(*number));
    last.map(|(chat, _)| chat)
  }

  pub fn is_waited_for(&self) -> bool {
    self
      .last
      .with_untracked(|last| last.is_some_and(|(_, number)| self.is_news(number)))
  }

  pub fn last_for(&self, ctx: &mut Ctx, chat: ChatAt) -> Memo<u64> {
    let last = self.last.clone();
    ctx.memo(move || last.with(|last| last.filter(|(of, _)| *of == chat).map_or(0, |(_, number)| number)))
  }

  /// A row can come into the tree again long after it was asked for.
  pub fn is_news(&self, asked: u64) -> bool {
    asked > self.answered.get()
  }

  pub fn answers(&self, asked: u64) {
    if self.is_news(asked) {
      self.answered.set(asked);
    }
  }

  pub fn answers_all(&self) {
    self.answers(self.last.get_untracked().map_or(0, |(_, number)| number));
  }
}
