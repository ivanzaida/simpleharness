use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::changes::How;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_ui::file_menu::Names;
use simpleharness_ui::signals::set;
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::known::OpenChat;

const MOST_CHANGED: usize = 8;
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(2);

pub struct Naming {
  desk: Desk,
  chat: OpenChat,
  pub names: Signal<Option<Names>>,
  last: Arc<AtomicU64>,
  asking: Mutex<Option<AbortOnDropHandle<()>>>,
}

impl Naming {
  pub fn new(desk: Desk, chat: OpenChat) -> Self {
    Self {
      desk,
      chat,
      names: Signal::new(None),
      last: Arc::default(),
      asking: Mutex::default(),
    }
  }

  pub fn looks_for(&self, letters: Option<Arc<str>>) {
    let begins = self.asking().take().is_none();
    let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
    let asks = letters
      .zip(self.chat.project.get_untracked())
      .map(|(letters, project)| Asks {
        desk: self.desk.clone(),
        project,
        letters,
        changed: changed(&self.chat),
        names: self.names.clone(),
        last: self.last.clone(),
        number,
      });
    if begins || asks.is_none() {
      set(&self.names, None);
    }
    *self.asking() = asks.map(|asks| {
      let asking = self.desk.runtime().spawn(asks.until_all_is_read(begins));
      AbortOnDropHandle::new(asking)
    });
  }

  fn asking(&self) -> MutexGuard<'_, Option<AbortOnDropHandle<()>>> {
    self.asking.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

struct Asks {
  desk: Desk,
  project: String,
  letters: Arc<str>,
  changed: Vec<String>,
  names: Signal<Option<Names>>,
  last: Arc<AtomicU64>,
  number: u64,
}

impl Asks {
  async fn until_all_is_read(self, begins: bool) {
    let (mut reads_again, mut pause) = (begins, FIRST_PAUSE);
    loop {
      let ask = Ask::Find {
        project: self.project.clone(),
        letters: self.letters.to_string(),
        changed: self.changed.clone(),
        reads_again,
      };
      let Ok(Reply::Found(found)) = self.desk.known.ask(ask).await else {
        return self.is_answered(None);
      };
      let is_reading = found.is_reading;
      self.is_answered(Some(Names {
        letters: self.letters.clone(),
        files: found.files.into(),
        is_reading,
      }));
      if !is_reading {
        return;
      }
      self.desk.clock.after(pause).await;
      (reads_again, pause) = (false, (pause * 2).min(LONGEST_PAUSE));
    }
  }

  fn is_answered(&self, answer: Option<Names>) {
    // Within the signal, so that nothing newer is written between the look at the number and this.
    self.names.update(|names| {
      if self.last.load(Ordering::Relaxed) == self.number {
        *names = answer;
      }
    });
  }
}

fn changed(chat: &OpenChat) -> Vec<String> {
  chat.files.with_untracked(|files| {
    let there = files.iter().rev().filter(|file| file.how != How::Deleted);
    there.take(MOST_CHANGED).map(|file| file.path.clone()).collect()
  })
}
