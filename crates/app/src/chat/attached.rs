use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::events::ClipboardImage;
use simpleharness_link::turn::Image;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture as drawn;
use simpleharness_ui::signals::{set, until};
use tokio::task::spawn_blocking;

use crate::chat::message_box::sent::RefusedPicture;
use crate::desk::Desk;
use crate::known::{Attached, OpenChat};
use crate::place::{Dialog, Seen};
use crate::story::Key;

/// The names of the files that are no pictures, of the last time that there were any.
#[derive(Clone, Default, PartialEq)]
pub struct LeftOut(pub Arc<[String]>);

#[derive(Clone)]
pub struct Attaching {
  pub desk: Desk,
  pub chat: OpenChat,
}

impl Attaching {
  pub fn chosen(&self) {
    let choosing = self.desk.outside.pictures(&self.desk.window);
    self.does(|own| async move {
      let chosen = choosing.await;
      own
        .take(chosen.iter().filter_map(|file| Some(file.path()?.to_owned())).collect())
        .await;
    });
  }

  pub fn files(&self, files: Vec<PathBuf>) {
    self.does(|own| async move { own.take(files).await });
  }

  pub fn pasted(&self, picture: ClipboardImage) {
    self.does(|own| async move {
      match spawn_blocking(move || picture.to_png()).await {
        Ok(Ok(png)) => own.add(vec![attached("image/png", png, None)]).await,
        Ok(Err(why)) => tracing::warn!("what was pasted is no picture: {why}"),
        Err(why) => tracing::error!("a pasted picture broke: {why}"),
      }
    });
  }

  /// Not as `desk.spawn` does it: a closing window would wait for a dialog that is open.
  fn does<D: Future<Output = ()> + Send + 'static>(&self, what: impl FnOnce(Self) -> D) {
    self.desk.runtime().spawn(what(self.clone()));
  }

  async fn take(&self, files: Vec<PathBuf>) {
    let Ok((pictures, others)) = spawn_blocking(move || read(&files)).await else {
      return;
    };
    self.add(pictures).await;
    if !others.is_empty() {
      set(&self.chat.own(Key::Entry(0)), LeftOut(others.into()));
    }
  }

  async fn add(&self, new: Vec<Attached>) {
    if new.is_empty() {
      return;
    }
    // Once a message is taken, the draft is emptied, and these did not go with it.
    until(&self.chat.sending, |is_sending| !is_sending).await;
    let pictures = &self.chat.draft.pictures;
    pictures.update(|before| *before = before.iter().cloned().chain(new).collect());
  }
}

fn attached(media_type: &str, bytes: Vec<u8>, name: Option<String>) -> Attached {
  let image = Image {
    media_type: media_type.to_owned(),
    bytes: bytes.into(),
  };
  Attached { image, name }
}

fn read(files: &[PathBuf]) -> (Vec<Attached>, Vec<String>) {
  let (mut pictures, mut others) = (Vec::new(), Vec::new());
  for file in files {
    let name = file.file_name().unwrap_or(file.as_os_str());
    let name = name.to_string_lossy().into_owned();
    match media_type(file).filter(|_| file.is_file()) {
      Some(media_type) => {
        // One that cannot be read is as good as broken, and is shown so.
        let bytes = fs::read(file).unwrap_or_default();
        pictures.push(attached(media_type, bytes, Some(name)));
      }
      None => others.push(name),
    }
  }
  (pictures, others)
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
}

#[derive(Default)]
struct Shown {
  made: usize,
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
    }
  }

  pub fn drawn(&self, words: &Words) -> Arc<[drawn::Attached]> {
    let pictures = self.chat.draft.pictures.get();
    let refused = self.chat.own::<RefusedPicture>(Key::Entry(0)).get();
    let Shown { made, now } = &mut *self.shown.lock().unwrap_or_else(PoisonError::into_inner);
    let ones = pictures.iter().map(|picture| {
      let known = now.iter().find(|one| Arc::ptr_eq(&one.bytes, &picture.image.bytes));
      known.cloned().unwrap_or_else(|| {
        *made += 1;
        Arc::new(self.one(*made, picture))
      })
    });
    *now = ones.collect();
    let drawn = pictures.iter().zip(&*now).enumerate().map(|(at, (picture, one))| {
      let (number, all) = (words.number(at + 1), words.number(pictures.len()));
      let label = match &picture.name {
        None => words.t_args("message_box.picture", [("number", number), ("all", all)]),
        Some(name) => {
          let places = [("number", number), ("all", all), ("name", name.clone())];
          words.t_args("message_box.named_picture", places)
        }
      };
      drawn::Attached {
        id: one.id.clone(),
        image: picture.image.clone(),
        label: label.to_string(),
        is_refused: refused.is(&one.bytes),
        is_being_prepared: false,
        on_open: one.on_open.clone(),
        on_remove: one.on_remove.clone(),
      }
    });
    drawn.collect()
  }

  fn one(&self, number: usize, picture: &Attached) -> One {
    let bytes = picture.image.bytes.clone();
    let is_this = {
      let bytes = bytes.clone();
      move |picture: &Attached| Arc::ptr_eq(&picture.image.bytes, &bytes)
    };
    let on_open = {
      let (dialogs, pictures, is_this) = (
        self.desk.dialogs.clone(),
        self.chat.draft.pictures.clone(),
        is_this.clone(),
      );
      Arc::new(move || {
        let all = pictures.get_untracked();
        if let Some(at) = all.iter().position(&is_this) {
          let pictures = all.iter().cloned().map(Seen::Attached).collect();
          dialogs.open(Dialog::Picture { pictures, at });
        }
      })
    };
    let on_remove = {
      let pictures = self.chat.draft.pictures.clone();
      Arc::new(move || {
        pictures.update(|all| *all = all.iter().filter(|one| !is_this(one)).cloned().collect());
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
