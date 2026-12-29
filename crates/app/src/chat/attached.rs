pub mod queue;

use std::fs;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::{join_all, ready};
use lurq::app::events::ClipboardImage;
use lurq::core::Signal;
use simpleharness_link::chat::Picture;
use simpleharness_link::turn::Image;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture::{self as drawn, Got};
use simpleharness_ui::signals::{set, until};
use tokio::task::spawn_blocking;

use self::queue::{ComesFrom, Over, Queue, Room, change};
use crate::chat::message_box::sent::{RefusedPicture, forget_refused, goes};
use crate::chat::picture::bytes::{Bytes, look_up};
use crate::desk::Desk;
use crate::known::{Attached, Draft, OpenChat};
use crate::place::{Dialog, Seen};
use crate::story::Key;

#[derive(Clone, Default, PartialEq)]
pub struct LeftOut(pub Arc<[String]>);

#[derive(Clone, Copy, Default, PartialEq)]
pub struct NoLongerKept(pub usize);

#[derive(Clone)]
pub struct Attaching {
  pub desk: Desk,
  pub chat: OpenChat,
}

impl Attaching {
  pub fn chosen(&self, words: &Words) {
    let choosing = self.desk.outside.pictures(words, &self.desk.window);
    let (queue, number) = (Queue::of(&self.chat), self.joins(0, ComesFrom::ThePerson));
    self.comes_once_read(number, async move {
      let chosen = choosing.await;
      let files: Vec<_> = chosen.iter().filter_map(|file| Some(file.path()?.to_owned())).collect();
      change(&queue, |queue| queue.has_chosen(number, pictures_among(&files)));
      Read {
        files,
        ..Read::default()
      }
    });
  }

  pub fn files(&self, files: Vec<PathBuf>) {
    let count = pictures_among(&files);
    let read = Read {
      files,
      ..Read::default()
    };
    self.reads(count, ready(read));
  }

  pub fn pasted(&self, picture: ClipboardImage) {
    let read = move || {
      let png = picture.to_png().unwrap_or_else(|why| {
        tracing::warn!("what was pasted is no picture: {why}");
        Vec::new()
      });
      Read {
        pictures: vec![attached("image/png", png, None)],
        ..Read::default()
      }
    };
    self.reads(1, apart(read));
  }

  pub fn reads(&self, pictures: usize, read: impl Future<Output = Read> + Send + 'static) {
    self.comes_once_read(self.joins(pictures, ComesFrom::ThePerson), read);
  }

  pub fn looks_up_first(&self, pictures: usize, read: impl Future<Output = Read> + Send + 'static) {
    self.comes_once_read(self.joins(pictures, ComesFrom::AMessage), read);
  }

  fn joins(&self, pictures: usize, comes_from: ComesFrom) -> u64 {
    let draft = self.chat.in_box_untracked();
    change(&Queue::of(&self.chat), |queue| queue.joins(draft, pictures, comes_from))
  }

  fn comes_once_read(&self, number: u64, read: impl Future<Output = Read> + Send + 'static) {
    let (own, queue) = (self.clone(), Queue::of(&self.chat));
    let kept_open = self.chat.keep_open();
    // Not as `desk.spawn` does it: a closing window would wait for a dialog that is open, or for a slow drive.
    self.desk.runtime().spawn(async move {
      let _kept_open = kept_open;
      let is_unwanted = || until(&queue, move |queue| queue.draft_of(number).is_none());
      let mut read = tokio::select! {
        read = read => read,
        () = is_unwanted() => return,
      };
      until(&queue, move |queue| queue.is_next(number)).await;
      let mut left_out = Over::default();
      if !read.files.is_empty() {
        let Some(draft) = queue.with_untracked(|queue| queue.draft_of(number)) else {
          return;
        };
        let (files, room) = (
          mem::take(&mut read.files),
          Room::beside(&draft.pictures.get_untracked()),
        );
        (read, left_out) = tokio::select! {
          read = apart(move || read_files(&files, room)) => read,
          () = is_unwanted() => return,
        };
      }
      let Read {
        pictures,
        others,
        no_longer_kept,
        ..
      } = read;
      let Some((goes_now, mut over)) = change(&queue, |queue| queue.arrives(number, pictures)) else {
        return;
      };
      if !others.is_empty() {
        set(&own.chat.own(Key::Entry(0)), LeftOut(others.into()));
      }
      over.by_number += left_out.by_number;
      over.by_size += left_out.by_size;
      if over != Over::default() {
        set(&own.chat.own(Key::Entry(0)), over);
      }
      if no_longer_kept > 0 {
        set(&own.chat.own(Key::Entry(0)), NoLongerKept(no_longer_kept));
      }
      if goes_now {
        goes(&own.desk, &own.chat);
      }
    });
  }

  pub fn kept_with_a_message(&self, pictures: &[Picture]) {
    if let Some(got) = self.looks_up(pictures) {
      self.looks_up_first(pictures.len(), async move {
        let Kept { pictures, missing } = got.await;
        Read {
          pictures: pictures.to_vec(),
          no_longer_kept: missing.len(),
          ..Read::default()
        }
      });
    }
  }

  /// The copy itself says what is missing, for it can be out of the box by the time that this is known.
  pub fn kept_with_a_copied_message(&self, pictures: &[Picture], kept: Signal<Kept>) {
    if let Some(got) = self.looks_up(pictures) {
      self.looks_up_first(pictures.len(), async move {
        let got = got.await;
        let pictures = got.pictures.to_vec();
        kept.set(got);
        Read {
          pictures,
          ..Read::default()
        }
      });
    }
  }

  fn looks_up(&self, pictures: &[Picture]) -> Option<impl Future<Output = Kept> + Send + use<>> {
    let number = self.chat.number.get_untracked().filter(|_| !pictures.is_empty())?;
    let pictures = pictures.to_vec();
    let (desk, bytes) = (self.desk.clone(), self.chat.own::<Bytes>(Key::Entry(0)).get_untracked());
    Some(async move {
      let got = pictures
        .iter()
        .map(|picture| look_up(&desk, &bytes, number, &picture.name));
      let (mut there, mut missing) = (Vec::new(), Vec::new());
      for (at, got) in join_all(got).await.into_iter().enumerate() {
        match got {
          Got::There(Image { media_type, bytes }) => {
            // The box tells its pictures apart by their bytes, and the same one can be in a message twice.
            let bytes = Arc::from(&*bytes);
            there.push(Attached::from(Image { media_type, bytes }));
          }
          Got::NotYet | Got::Never => missing.push(at + 1),
        }
      }
      Kept {
        pictures: there.into(),
        missing: missing.into(),
      }
    })
  }
}

#[derive(Clone, Default, PartialEq)]
pub struct Kept {
  pub pictures: Arc<[Attached]>,
  /// Counted from one, as a person sees them numbered.
  pub missing: Arc<[usize]>,
}

#[derive(Clone, Default)]
pub struct Read {
  /// Only read once it is their turn, for as many as there is room for then.
  pub files: Vec<PathBuf>,
  pub pictures: Vec<Attached>,
  pub others: Vec<String>,
  pub no_longer_kept: usize,
}

fn pictures_among(files: &[PathBuf]) -> usize {
  files.iter().filter(|file| media_type(file).is_some()).count()
}

async fn apart<T: Default + Send + 'static>(read: impl FnOnce() -> T + Send + 'static) -> T {
  spawn_blocking(read).await.unwrap_or_else(|why| {
    tracing::error!("what was attached cannot be read: {why}");
    T::default()
  })
}

fn attached(media_type: &str, bytes: Vec<u8>, name: Option<String>) -> Attached {
  let image = Image {
    media_type: media_type.to_owned(),
    bytes: bytes.into(),
  };
  Attached { image, name }
}

fn read_files(files: &[PathBuf], mut room: Room) -> (Read, Over) {
  let (mut pictures, mut others) = (Vec::new(), Vec::new());
  for file in files {
    let name = file.file_name().unwrap_or(file.as_os_str());
    let name = name.to_string_lossy().into_owned();
    match media_type(file).filter(|_| file.is_file()) {
      Some(media_type) => {
        let size = fs::metadata(file).map_or(0, |about| about.len());
        if !room.takes(usize::try_from(size).unwrap_or(usize::MAX)) {
          continue;
        }
        // One that cannot be read is as good as broken, and is shown so.
        let bytes = fs::read(file).unwrap_or_default();
        pictures.push(attached(media_type, bytes, Some(name)));
      }
      None => others.push(name),
    }
  }
  let read = Read {
    pictures,
    others,
    ..Read::default()
  };
  (read, room.over)
}

fn media_type(file: &Path) -> Option<&'static str> {
  match file.extension()?.to_ascii_lowercase().to_str()? {
    "png" => Some("image/png"),
    "jpg" | "jpeg" => Some("image/jpeg"),
    "gif" => Some("image/gif"),
    "webp" => Some("image/webp"),
    _ => None,
  }
}

pub struct Pictures {
  desk: Desk,
  chat: OpenChat,
  shown: Mutex<Shown>,
  on_awaited: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct Shown {
  made: usize,
  of: Option<Draft>,
  now: Vec<Arc<One>>,
}

struct One {
  bytes: Arc<[u8]>,
  id: Arc<str>,
  on_open: Arc<dyn Fn() + Send + Sync>,
  on_remove: Arc<dyn Fn() + Send + Sync>,
}

impl Pictures {
  pub fn new(desk: Desk, chat: OpenChat) -> Self {
    Self {
      desk,
      chat,
      shown: Mutex::default(),
      on_awaited: Arc::new(|| {}),
    }
  }

  pub fn drawn(&self, words: &Words, draft: &Draft) -> Arc<[drawn::Attached]> {
    let awaited = Queue::of(&self.chat).with(|queue| queue.awaited(draft));
    let pictures = draft.pictures.get();
    let refused = self.chat.own::<RefusedPicture>(Key::Entry(0)).get();
    let Shown { made, of, now } = &mut *self.shown.lock().unwrap_or_else(PoisonError::into_inner);
    // A picture can go over into another draft, and has to be taken away from that one then.
    if of.replace(draft.clone()).is_some_and(|before| before != *draft) {
      now.clear();
    }
    let ones = pictures.iter().map(|picture| {
      let known = now.iter().find(|one| Arc::ptr_eq(&one.bytes, &picture.image.bytes));
      known.cloned().unwrap_or_else(|| {
        *made += 1;
        Arc::new(self.one(*made, picture, &draft.pictures))
      })
    });
    *now = ones.collect();
    let label = |at: usize, name: Option<&String>| {
      let (number, all) = (words.number(at + 1), words.number(pictures.len() + awaited));
      let label = match name {
        None => words.t_args("message_box.picture", [("number", number), ("all", all)]),
        Some(name) => {
          let places = [("number", number), ("all", all), ("name", name.clone())];
          words.t_args("message_box.named_picture", places)
        }
      };
      label.to_string()
    };
    let drawn = pictures
      .iter()
      .zip(&*now)
      .enumerate()
      .map(|(at, (picture, one))| drawn::Attached {
        id: one.id.clone(),
        image: picture.image.clone(),
        label: label(at, picture.name.as_ref()),
        is_refused: refused.is(&one.bytes),
        is_being_prepared: false,
        on_open: one.on_open.clone(),
        on_remove: one.on_remove.clone(),
      });
    let awaited = (0..awaited).map(|at| drawn::Attached {
      id: format!("message-awaited-{at}").into(),
      image: Image {
        media_type: String::new(),
        bytes: Arc::default(),
      },
      label: label(pictures.len() + at, None),
      is_refused: false,
      is_being_prepared: true,
      on_open: self.on_awaited.clone(),
      on_remove: self.on_awaited.clone(),
    });
    drawn.chain(awaited).collect()
  }

  fn one(&self, number: usize, picture: &Attached, pictures: &Signal<Arc<[Attached]>>) -> One {
    let bytes = picture.image.bytes.clone();
    let is_this = {
      let bytes = bytes.clone();
      move |picture: &Attached| Arc::ptr_eq(&picture.image.bytes, &bytes)
    };
    let on_open = {
      let (dialogs, pictures, is_this) = (self.desk.dialogs.clone(), pictures.clone(), is_this.clone());
      Arc::new(move || {
        let all = pictures.get_untracked();
        if let Some(at) = all.iter().position(&is_this) {
          let pictures = all.iter().cloned().map(Seen::Attached).collect();
          dialogs.open(Dialog::Picture { pictures, at });
        }
      })
    };
    let on_remove = {
      let (chat, pictures, bytes) = (self.chat.clone(), pictures.clone(), bytes.clone());
      Arc::new(move || {
        pictures.update(|all| *all = all.iter().filter(|one| !is_this(one)).cloned().collect());
        forget_refused(&chat, &bytes);
      })
    };
    One {
      bytes,
      id: format!("message-picture-{number}").into(),
      on_open,
      on_remove,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn attached_files_are_read_only_as_far_as_there_is_room() {
    let folder = tempfile::tempdir().unwrap();
    let files: Vec<_> = (0..25)
      .map(|nth| {
        let path = folder.path().join(format!("{nth}.png"));
        fs::write(&path, [nth]).unwrap();
        path
      })
      .collect();
    for there in [0, 18, 20] {
      let before = vec![attached("image/png", vec![0], None); there];
      let (read, over) = read_files(&files, Room::beside(&before));
      let bytes: Vec<_> = read.pictures.iter().map(|picture| picture.image.bytes[0]).collect();
      let expected: Vec<_> = (0..25).take(20 - there).collect();
      assert_eq!(bytes, expected);
      assert_eq!((over.by_number, over.by_size), (5 + there, 0));
    }
  }
}
