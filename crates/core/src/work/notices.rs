use std::sync::Arc;

use jiff::ZonedDateTime;
use simpleharness_link::chat::ChatId;
use tokio::sync::{Mutex, mpsc};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until};
use tokio_util::task::AbortOnDropHandle;

use super::room::Parts;
use crate::conversation::ChatError;
use board::{Act, Board, News};

mod board;
#[cfg(target_os = "macos")]
mod mac;
mod said;
#[cfg(windows)]
mod windows;
mod words;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
  pub chat: ChatId,
  pub what: String,
  pub of: String,
  pub words: Option<String>,
  /// Until the person does something with it, as far as the system lets it.
  pub stays: bool,
}

/// Both can take a while, and an error is only for the log.
pub trait Notifier: Send + Sync + 'static {
  /// In the place of the one that the chat already has.
  fn show(&self, notice: &Notice) -> Result<(), String>;

  /// Also of one that an earlier runner has shown. It is no error if there is none.
  fn take_away(&self, chat: ChatId) -> Result<(), String>;
}

pub fn of_this_computer() -> Arc<dyn Notifier> {
  #[cfg(windows)]
  return Arc::new(windows::WindowsNotices::default());
  #[cfg(target_os = "macos")]
  Arc::new(mac::MacNotices::default())
}

pub struct Nobody;

impl Notifier for Nobody {
  fn show(&self, _: &Notice) -> Result<(), String> {
    Ok(())
  }

  fn take_away(&self, _: ChatId) -> Result<(), String> {
    Ok(())
  }
}

pub struct Notices {
  /// One way for all of it: who looks at a chat has to be known in the order in which it was, among what happens there.
  news: mpsc::UnboundedSender<Heard>,
  telling: Mutex<Option<AbortOnDropHandle<()>>>,
}

enum Heard {
  News(News),
  NothingMore,
}

impl Notices {
  /// Of the chats in `broken_off` a runner that has crashed may have told that something in them waits for the person.
  pub fn begin(parts: Arc<Parts>, windows: Arc<dyn Notifier>, broken_off: Vec<ChatId>) -> Arc<Self> {
    let (news, heard) = mpsc::unbounded_channel();
    parts.chats.tell({
      let news = news.clone();
      Box::new(move |chat, happened| _ = news.send(Heard::News(News::OfChat(chat, happened))))
    });
    let teller = Teller {
      parts,
      windows,
      board: Board::default(),
      refused: Refused::default(),
    };
    let telling = tokio::spawn(teller.tell(heard, broken_off));
    Arc::new(Self {
      news,
      telling: Mutex::new(Some(AbortOnDropHandle::new(telling))),
    })
  }

  pub fn looks_at(&self, window: u64, chat: Option<ChatId>) {
    let _ = self.news.send(Heard::News(News::LooksAt { window, chat }));
  }

  pub async fn close_once_all_is_told(&self) {
    let _ = self.news.send(Heard::NothingMore);
    if let Some(telling) = self.telling.lock().await.take() {
      // If it broke, that is in the log already.
      let _ = telling.await;
    }
  }
}

struct Teller {
  parts: Arc<Parts>,
  windows: Arc<dyn Notifier>,
  board: Board,
  refused: Refused,
}

/// Windows mostly refuses one notice after the other for the same reason.
#[derive(Default)]
struct Refused(Option<String>);

impl Refused {
  fn is_news(&mut self, why: &str) -> bool {
    let is_news = self.0.as_deref() != Some(why);
    self.0 = Some(why.to_owned());
    is_news
  }
}

impl Teller {
  async fn tell(mut self, mut heard: mpsc::UnboundedReceiver<Heard>, broken_off: Vec<ChatId>) {
    for chat in broken_off {
      self.act(Act::TakeAway(chat)).await;
    }
    let parts = self.parts.clone();
    let notify = || parts.settings.now().general.notify;
    loop {
      let next_look = self.board.next_look();
      let acts = tokio::select! {
        // An answer that lies there already comes before the notice of its question.
        biased;
        heard = heard.recv() => match heard {
          Some(Heard::News(news)) => self.board.hear(news, Instant::now(), &notify).into_iter().collect(),
          Some(Heard::NothingMore) | None => break,
        },
        () = sleep_until(next_look.unwrap_or_else(Instant::now)), if next_look.is_some() => {
          self.board.looks_at_the_time(Instant::now(), &notify)
        }
      };
      for act in acts {
        self.act(act).await;
      }
    }
    for act in self.board.takes_all_away() {
      self.act(act).await;
    }
  }

  async fn act(&mut self, act: Act) {
    let windows = self.windows.clone();
    let done = match act {
      Act::TakeAway(chat) => spawn_blocking(move || windows.take_away(chat)).await,
      Act::Show(chat, what) => {
        // Only now, for somebody may have given it another name since it began.
        let listed = match self.parts.chats.listed(chat).await {
          Ok(listed) => listed,
          Err(ChatError::Gone) => return,
          Err(error) => {
            tracing::warn!(%error, chat, "a chat cannot be read, and nobody is told of it");
            return;
          }
        };
        let notice = words::notice(&listed, &what, &self.parts.settings.now(), &ZonedDateTime::now());
        let shown = spawn_blocking(move || windows.show(&notice)).await;
        if let Ok(Ok(())) = shown {
          self.refused = Refused::default();
        }
        shown
      }
    };
    if let Ok(Err(why)) = done
      && self.refused.is_news(&why)
    {
      tracing::warn!(error = why, "the system does not take a notice");
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn notice_that_windows_refuses_is_one_line_in_the_log() {
    let mut refused = Refused::default();
    let lines = ["off", "off", "off", "no such app", "off"].map(|why| refused.is_news(why));
    assert_eq!(lines, [true, false, false, true, true]);
  }
}
