use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;

use jiff::ZonedDateTime;
use simpleharness_link::address::Address;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{self, Messages};
use simpleharness_link::notice::Notice as Told;
use simpleharness_link::serve::Window;
use simpleharness_link::told;
use simpleharness_link::visible::written_out;
use tokio::sync::{Mutex, mpsc};
use tokio::task::{JoinError, spawn_blocking};
use tokio::time::{Instant, sleep_until};
use tokio_util::task::AbortOnDropHandle;

use super::room::Parts;
use crate::conversation::ChatError;
use board::{About, Act, Board, News};

mod board;
#[cfg(target_os = "macos")]
mod mac;
mod said;
#[cfg(windows)]
mod windows;
mod words;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
  pub at: Address,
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
  fn take_away(&self, at: &Address) -> Result<(), String>;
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

  fn take_away(&self, _: &Address) -> Result<(), String> {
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
  /// `None` is a window of this computer.
  UsedIn(Option<Window<Messages>>),
  OfAnother(Address, Option<Told>),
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
      used_in: None,
      shown_in: HashMap::new(),
      staying_of_others: HashSet::new(),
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

  pub fn is_used_in(&self, elsewhere: Option<Window<Messages>>) {
    let _ = self.news.send(Heard::UsedIn(elsewhere));
  }

  /// A window here has heard it from the runner of the other computer.
  pub fn of_another(&self, at: Address, notice: Option<Told>) {
    let _ = self.news.send(Heard::OfAnother(at, notice));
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
  /// On another computer, if the person has used that one last.
  used_in: Option<Window<Messages>>,
  shown_in: HashMap<ChatId, Window<Messages>>,
  staying_of_others: HashSet<Address>,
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
    let settings = self.parts.settings.clone();
    let notify = || settings.now().general.notify;
    loop {
      let next_look = self.board.next_look();
      let heard = tokio::select! {
        // An answer that lies there already comes before the notice of its question.
        biased;
        heard = heard.recv() => heard,
        () = sleep_until(next_look.unwrap_or_else(Instant::now)), if next_look.is_some() => {
          for act in self.board.looks_at_the_time(Instant::now(), &notify) {
            self.act(act).await;
          }
          continue;
        }
      };
      match heard {
        Some(Heard::News(news)) => {
          if let Some(act) = self.board.hear(news, Instant::now(), &notify) {
            self.act(act).await;
          }
        }
        Some(Heard::UsedIn(window)) => self.used_in = window,
        Some(Heard::OfAnother(at, None)) => {
          self.staying_of_others.remove(&at);
          self.take_away(at).await;
        }
        Some(Heard::OfAnother(at, Some(told))) => {
          let about = match told.needs_person {
            true => About::Needs,
            false => About::Done,
          };
          if about.is_wanted(notify()) {
            let stays = about == About::Needs;
            match stays {
              true => self.staying_of_others.insert(at.clone()),
              false => self.staying_of_others.remove(&at),
            };
            let Told { what, of, words, .. } = told;
            self
              .show(Notice {
                at,
                what,
                of,
                words,
                stays,
              })
              .await;
          }
        }
        Some(Heard::NothingMore) | None => break,
      }
    }
    for act in self.board.takes_all_away() {
      self.act(act).await;
    }
    for at in mem::take(&mut self.staying_of_others) {
      self.take_away(at).await;
    }
  }

  async fn act(&mut self, act: Act) {
    match act {
      Act::TakeAway(chat) => match self.shown_in.remove(&chat) {
        Some(window) => _ = tells(&window, chat, None),
        None => self.take_away(chat.into()).await,
      },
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
        let told = Told {
          what: notice.what.clone(),
          of: notice.of.clone(),
          words: notice.words.clone(),
          needs_person: what.about() == About::Needs,
        };
        let used_in = self.used_in.clone();
        let shows = used_in.filter(|window| tells(window, chat, Some(told)));
        let before = match &shows {
          Some(window) => self.shown_in.insert(chat, window.clone()),
          None => self.shown_in.remove(&chat),
        };
        // The one from before goes, for it can be at another computer than this one.
        match (before, &shows) {
          (Some(before), Some(now)) if before.is(now) => {}
          (Some(before), _) => _ = tells(&before, chat, None),
          (None, Some(_)) => self.take_away(chat.into()).await,
          (None, None) => {}
        }
        if shows.is_none() {
          self.show(notice).await;
        }
      }
    }
  }

  async fn show(&mut self, notice: Notice) {
    let windows = self.windows.clone();
    let shown = spawn_blocking(move || windows.show(&notice)).await;
    if let Ok(Ok(())) = shown {
      self.refused = Refused::default();
    }
    self.says_if_refused(shown);
  }

  async fn take_away(&mut self, at: Address) {
    let windows = self.windows.clone();
    let done = spawn_blocking(move || windows.take_away(&at)).await;
    self.says_if_refused(done);
  }

  fn says_if_refused(&mut self, done: Result<Result<(), String>, JoinError>) {
    if let Ok(Err(why)) = done
      && self.refused.is_news(&why)
    {
      tracing::warn!(error = why, "the system does not take a notice");
    }
  }
}

fn tells(window: &Window<Messages>, chat: ChatId, notice: Option<Told>) -> bool {
  window.tell(&messages::News::Notice { chat, notice }).is_ok()
}

/// With the name of the computer on which the chat is.
pub fn on_computer(notice: Told, computer: &str) -> Told {
  Told {
    of: told!(
      "notice.on_computer",
      of = &notice.of,
      computer = &*written_out(computer)
    )
    .sentence,
    ..notice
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
