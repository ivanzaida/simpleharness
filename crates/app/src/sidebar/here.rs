use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Ref, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_ui::signals::set;

use super::filed::Files;
use crate::desk::Desk;
use crate::place::Place;
use crate::projects::{fold, fold_in};

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
  pub chat: ChatId,
  pub project: String,
  pub is_archived: bool,
}

/// Where the chat that is shown stands in the sidebar.
#[derive(Clone)]
pub struct Here {
  pub row: Memo<Option<Arc<Row>>>,
  pub folded_in_archive: Signal<Arc<BTreeSet<String>>>,
  asked: Signal<Option<(ChatId, u64)>>,
  answered: Ref<u64>,
}

struct Before {
  asks: u64,
  row: Option<Arc<Row>>,
}

impl Here {
  pub fn follow(ctx: &mut Ctx, desk: &Desk, files: &Files, is_archive: &Signal<bool>) -> Self {
    let row = {
      let (now, files) = (desk.places.now().clone(), files.clone());
      ctx.memo(move || {
        let now = now.get();
        files.with(|files| {
          let Place::Chat(id) = now else { return None };
          let chat = &files.chat(id)?.chat;
          Some(Arc::new(Row {
            chat: id,
            project: chat.project.clone(),
            is_archived: chat.put_away,
          }))
        })
      })
    };
    let here = Self {
      row,
      folded_in_archive: Signal::new(Arc::default()),
      asked: Signal::new(None),
      answered: Ref::new(0),
    };
    let (shows, desk, is_archive) = (here.clone(), desk.clone(), is_archive.clone());
    let before: Mutex<Option<Before>> = Mutex::default();
    ctx.on_effect(move || {
      let (has_begun, asks) = (desk.known.has_begun().get(), desk.places.asks().get());
      let (now, row) = (desk.places.now().get(), shows.row.get());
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
      let is_shown = |last: &Before| last.asks == asks && last.row.as_ref() == Some(&row);
      if last.as_ref().is_some_and(is_shown) {
        return;
      }
      set(&is_archive, row.is_archived);
      // What the window begins with may have been folded over the chat before it was closed.
      if last.is_some() {
        match row.is_archived {
          true => fold_in(&shows.folded_in_archive, &row.project, false),
          false => fold(&desk, &row.project, false),
        }
      }
      shows.asked.update(|asked| {
        let before = asked.map_or(0, |(_, number)| number);
        *asked = Some((row.chat, before + 1));
      });
    });
    here
  }

  /// Another number each time that the row of `chat` is to be brought into view.
  pub fn asks_for(&self, ctx: &mut Ctx, chat: ChatId) -> Memo<u64> {
    let asked = self.asked.clone();
    ctx.memo(move || asked.with(|asked| asked.filter(|(of, _)| *of == chat).map_or(0, |(_, number)| number)))
  }

  /// Only the first time: a row can come into the tree again long after it was asked for.
  pub fn is_news(&self, asked: u64) -> bool {
    let is_news = asked > self.answered.get();
    if is_news {
      self.answered.set(asked);
    }
    is_news
  }
}
