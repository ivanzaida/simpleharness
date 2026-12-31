use std::sync::{Arc, Weak};

use rusqlite::{Connection, params};
use simpleharness_link::chat::Picture;

use super::ChatError;
use super::database::{self, sql};
use super::memory::Cover;
use super::shared::Shared;
use crate::tools::Image;
use places::places;

mod places;
mod told;

pub(crate) use told::Said;

/// Whoever keeps it does not keep the chat.
#[derive(Clone)]
pub(crate) struct LookBack(Weak<Shared>);

#[derive(Clone, Default)]
pub(crate) struct Words(Vec<Word>);

#[derive(Clone)]
struct Word {
  plain: String,
  in_json: String,
}

pub(crate) struct Search {
  pub words: Words,
  pub before: Option<usize>,
  pub most_told: usize,
  pub most_counted: usize,
}

pub(crate) struct Found {
  pub said: Vec<Said>,
  pub count: usize,
}

pub(crate) struct Read {
  pub said: Vec<Said>,
  pub in_chat: usize,
}

impl Words {
  pub const MOST: usize = 16;

  pub fn of(text: &str) -> Self {
    let words = text.split_whitespace().map(|word| {
      let plain = word.to_lowercase();
      let in_json = in_json(&plain);
      Word { plain, in_json }
    });
    Self(words.collect())
  }

  pub fn count(&self) -> usize {
    self.0.len()
  }

  pub fn each(&self) -> impl Iterator<Item = &str> {
    self.0.iter().map(|word| word.plain.as_str())
  }

  fn are_there(&self) -> bool {
    !self.0.is_empty()
  }

  fn found_in(&self, json: &str) -> u32 {
    if self.0.is_empty() {
      return 0;
    }
    let json = json.to_lowercase();
    let found = self.0.iter().enumerate();
    let found = found.filter(|(_, word)| json.contains(&word.in_json));
    found.fold(0, |all, (nth, _)| all | 1 << nth)
  }

  fn are_all(&self, found: u32) -> bool {
    self.are_there() && found.count_ones() as usize == self.0.len()
  }

  fn are_all_in(&self, text: &str) -> bool {
    let text = text.to_lowercase();
    let is_in = |word: &Word| text.contains(&word.plain) || text.contains(&word.in_json);
    self.are_there() && self.0.iter().all(is_in)
  }
}

fn in_json(text: &str) -> String {
  let quoted = serde_json::Value::from(text).to_string();
  quoted[1..quoted.len() - 1].to_owned()
}

impl LookBack {
  pub(super) fn of(chat: &Arc<Shared>) -> Self {
    Self(Arc::downgrade(chat))
  }

  async fn read<T: Send + 'static>(
    &self,
    work: impl FnOnce(&Connection, u64) -> rusqlite::Result<T> + Send + 'static,
  ) -> Result<T, ChatError> {
    let chat = self.0.upgrade().ok_or(ChatError::Gone)?;
    let newest = {
      let state = chat.state();
      if state.gone {
        return Err(ChatError::Gone);
      }
      state.newest
    };
    // If the last of it cannot be saved, all before that can still be read.
    let _ = chat.saved(newest).await;
    let id = chat.chat;
    Ok(chat.store.read(move |look| work(look, id)).await?)
  }

  /// `of` is the helper that asks. It has only its own work, and the agent of the chat has all of it.
  pub async fn search(&self, of: Option<u32>, search: Search, cover: Cover) -> Result<Found, ChatError> {
    let search = move |look: &Connection, chat| {
      let places = places(look, chat, of, &search.words)?;
      let mut found = Found {
        said: Vec::new(),
        count: 0,
      };
      let older = places
        .iter()
        .enumerate()
        .take(search.before.map_or(usize::MAX, |before| before - 1));
      for (nth, place) in older.rev().filter(|(_, place)| place.may_have_all) {
        if found.count == search.most_counted {
          break;
        }
        let mut said = told::said(look, chat, nth + 1, place, of.is_some(), &cover)?;
        if !search.words.are_all_in(&said.words()) {
          continue;
        }
        said.cover(&cover);
        if !search.words.are_all_in(&said.words()) {
          continue;
        }
        found.count += 1;
        if found.said.len() < search.most_told {
          found.said.push(said);
        }
      }
      Ok(found)
    };
    self.read(search).await
  }

  /// As many as have `room` bytes together, and always the first one.
  pub async fn said(
    &self,
    of: Option<u32>,
    (from, to): (usize, Option<usize>),
    room: usize,
    cover: Cover,
  ) -> Result<Read, ChatError> {
    let read = move |look: &Connection, chat| {
      let places = places(look, chat, of, &Words::default())?;
      let (mut said, mut size) = (Vec::new(), 0);
      let wanted = places.iter().enumerate().take(to.unwrap_or(usize::MAX)).skip(from - 1);
      for (nth, place) in wanted {
        let mut one = told::said(look, chat, nth + 1, place, of.is_some(), &cover)?;
        one.cover(&cover);
        size += one.parts.iter().map(|part| part.text.len()).sum::<usize>();
        said.push(one);
        if size > room {
          break;
        }
      }
      Ok(Read {
        said,
        in_chat: places.len(),
      })
    };
    self.read(read).await
  }

  pub async fn picture(&self, picture: &Picture) -> Result<Option<Image>, ChatError> {
    let name = picture.name.clone();
    self.read(move |look, chat| database::picture(look, chat, &name)).await
  }

  /// The whole chat, or by its agent the older part of its own conversation.
  pub async fn was_summed_up(&self) -> Result<bool, ChatError> {
    const OF_CHAT: &str = r#""what":{"compacted":{"memory":"#;
    const OF_CHAT_BEFORE: &str = r#""what":{"compacted":{"done":"#;
    const OF_AGENT: &str = r#""what":{"step":{"sums_up":"done""#;
    // Only the first `what` is that of the entry. In it there can be one of a helper.
    let find = r#"SELECT EXISTS (
      SELECT 1 FROM (SELECT substr(entry, instr(entry, '"what":'), 40) AS what FROM chat_entries WHERE chat = ?1)
      WHERE substr(what, 1, length(?2)) = ?2 OR substr(what, 1, length(?3)) = ?3 OR substr(what, 1, length(?4)) = ?4
    )"#;
    let was_summed_up = move |look: &Connection, chat| {
      let all = params![sql(chat), OF_CHAT, OF_CHAT_BEFORE, OF_AGENT];
      look.query_row(find, all, |row| row.get(0))
    };
    self.read(was_summed_up).await
  }
}
