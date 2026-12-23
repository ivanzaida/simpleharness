use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::turn::Image;
use simpleharness_ui::picture::Got;

use crate::desk::Desk;

const MOST: usize = 32 << 20;

const PAUSE: Duration = Duration::from_secs(1);
const TRIES: usize = 3;

/// Of one chat, so that a picture that comes back into view is there at once and moves nothing.
#[derive(Clone, Default)]
pub struct Bytes(Arc<Mutex<VecDeque<(String, Image)>>>);

impl Bytes {
  pub fn of(&self, name: &str) -> Option<Image> {
    let mut kept = self.lock();
    let at = kept.iter().position(|(kept, _)| kept == name)?;
    let used = kept.remove(at)?;
    let image = used.1.clone();
    kept.push_back(used);
    Some(image)
  }

  fn keep(&self, name: &str, image: &Image) {
    let mut kept = self.lock();
    kept.retain(|(kept, _)| kept != name);
    kept.push_back((name.to_owned(), image.clone()));
    let mut many: usize = kept.iter().map(|(_, image)| image.bytes.len()).sum();
    while many > MOST
      && kept.len() > 1
      && let Some((_, first)) = kept.pop_front()
    {
      many -= first.bytes.len();
    }
  }

  fn lock(&self) -> MutexGuard<'_, VecDeque<(String, Image)>> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// As long as there is no runner it waits for one.
pub async fn look_up(desk: &Desk, bytes: &Bytes, chat: ChatId, name: &str) -> Got {
  if let Some(image) = bytes.of(name) {
    return Got::There(image);
  }
  let mut refused = 0;
  loop {
    let name = name.to_owned();
    match desk
      .known
      .ask(Ask::Picture {
        chat,
        name: name.clone(),
      })
      .await
    {
      Ok(Reply::Picture(Some(image))) => {
        bytes.keep(&name, &image);
        return Got::There(image);
      }
      Ok(_) => return Got::Never,
      Err(_) if desk.known.is_there() => refused += 1,
      Err(_) => {}
    }
    if refused == TRIES {
      return Got::Never;
    }
    desk.clock.after(PAUSE).await;
  }
}
