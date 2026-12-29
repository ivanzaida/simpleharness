use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply, ReplyPicture};
use simpleharness_link::turn::Image;
use simpleharness_ui::picture::{Got, Why};

use crate::desk::Desk;

const MOST: usize = 32 << 20;

const PAUSE: Duration = Duration::from_secs(1);
const TRIES: usize = 3;

/// Without them a picture that comes back into view would move all that stands below it.
#[derive(Clone, Default)]
pub struct Bytes(Arc<Mutex<VecDeque<Kept>>>);

type Kept = (String, Image, Option<String>);

impl Bytes {
  pub fn of(&self, name: &str) -> Option<Image> {
    self.with_folder(name).map(|(image, _)| image)
  }

  pub fn with_folder(&self, name: &str) -> Option<(Image, Option<String>)> {
    let mut kept = self.lock();
    let at = kept.iter().position(|(kept, ..)| kept == name)?;
    let used = kept.remove(at)?;
    let found = (used.1.clone(), used.2.clone());
    kept.push_back(used);
    Some(found)
  }

  pub fn keep(&self, name: &str, image: &Image, folder: Option<String>) {
    let mut kept = self.lock();
    kept.retain(|(kept, ..)| kept != name);
    kept.push_back((name.to_owned(), image.clone(), folder));
    let mut many: usize = kept.iter().map(|(_, image, _)| image.bytes.len()).sum();
    while many > MOST
      && kept.len() > 1
      && let Some((_, first, _)) = kept.pop_front()
    {
      many -= first.bytes.len();
    }
  }

  pub fn forget_files(&self) {
    self.lock().retain(|(_, _, folder)| folder.is_none());
  }

  fn lock(&self) -> MutexGuard<'_, VecDeque<Kept>> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

pub async fn look_up(desk: &Desk, bytes: &Bytes, chat: ChatId, name: &str) -> Got {
  if let Some(image) = bytes.of(name) {
    return Got::There(image);
  }
  match fetch(desk, chat, name).await {
    Ok(image) => {
      bytes.keep(name, &image, None);
      Got::There(image)
    }
    Err(_) => Got::Never,
  }
}

/// As long as there is no runner it waits for one.
pub async fn fetch(desk: &Desk, chat: ChatId, name: &str) -> Result<Image, Why> {
  let mut refused = 0;
  loop {
    let name = name.to_owned();
    match desk.known.ask(Ask::Picture { chat, name }).await {
      Ok(Reply::Picture(Some(image))) => return Ok(image),
      Ok(_) => return Err(Why::NoLongerKept),
      Err(refusal) if desk.known.is_there() => {
        refused += 1;
        if refused == TRIES {
          return Err(Why::Refused(refusal.told));
        }
      }
      Err(_) => {}
    }
    desk.clock.after(PAUSE).await;
  }
}

pub async fn look_up_for_reply(desk: &Desk, ask: &Ask) -> ReplyPicture {
  loop {
    match desk.known.ask(ask.clone()).await {
      Ok(Reply::ReplyPicture(got)) => return got,
      Err(_) if !desk.known.is_there() => desk.clock.after(PAUSE).await,
      _ => return ReplyPicture::Failed,
    }
  }
}
