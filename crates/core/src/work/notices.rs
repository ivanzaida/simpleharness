use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use futures_util::FutureExt;
use jiff::ZonedDateTime;
use simpleharness_link::address::Address;
use simpleharness_link::chat::{ChatId, Listed, Outcome};
use simpleharness_link::messages::{self, Messages};
use simpleharness_link::notice::{Notice as Told, ShownNotice};
use simpleharness_link::serve::Window;
use simpleharness_link::told;
use simpleharness_link::visible::written_out;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::{JoinError, spawn_blocking};
use tokio::time::{Instant, sleep_until};
use tokio_util::task::AbortOnDropHandle;

use super::room::Parts;
use crate::conversation::ChatError;
use crate::store::Store;
use board::{About, Act, Board, News};
use kept::{Kept, OfAnother, Own};

mod board;
mod kept;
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
  OfAnother {
    at: Address,
    mark: u64,
    told: Option<Told>,
  },
  ShownOf(String, oneshot::Sender<Vec<ShownNotice>>),
  Over {
    window: Window<Messages>,
    shown: Vec<ShownNotice>,
    reply: oneshot::Sender<Vec<ShownNotice>>,
  },
  NothingMore,
}

impl Notices {
  /// `chats` are all that there are, as the runner begins.
  pub fn begin(parts: Arc<Parts>, windows: Arc<dyn Notifier>, store: Arc<Store>, chats: &[Listed]) -> Arc<Self> {
    let chats = chats
      .iter()
      .map(|chat| (chat.id, chat.ended == Some(Outcome::Interrupted)));
    let chats = chats.collect();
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
      elsewhere: Vec::new(),
      shown: BTreeMap::new(),
      of_others: BTreeMap::new(),
      last_mark: 0,
      store,
      kept: Kept::default(),
    };
    let telling = tokio::spawn(teller.tell(heard, chats));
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
  pub fn of_another(&self, at: Address, mark: u64, told: Option<Told>) {
    let _ = self.news.send(Heard::OfAnother { at, mark, told });
  }

  pub async fn shown_of(&self, computer: String) -> Vec<ShownNotice> {
    let (reply, shown) = oneshot::channel();
    let _ = self.news.send(Heard::ShownOf(computer, reply));
    shown.await.unwrap_or_default()
  }

  pub async fn over(&self, window: &Window<Messages>, shown: Vec<ShownNotice>) -> Vec<ShownNotice> {
    let (reply, over) = oneshot::channel();
    let window = window.clone();
    let _ = self.news.send(Heard::Over { window, shown, reply });
    over.await.unwrap_or_default()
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
  elsewhere: Vec<Window<Messages>>,
  shown: BTreeMap<ChatId, Shown>,
  of_others: BTreeMap<Address, ShownHere>,
  last_mark: u64,
  store: Arc<Store>,
  kept: Kept,
}

struct Shown {
  mark: u64,
  place: At,
  /// `None` if it does not stay.
  stays: Option<Own>,
}

enum At {
  Here,
  /// `None` if an earlier runner has told it.
  Elsewhere(Option<Window<Messages>>),
}

struct ShownHere {
  mark: u64,
  stands: Stands,
}

#[derive(Clone, Copy, PartialEq)]
enum Stands {
  Stays,
  Done,
  /// Known on, for an older one can still be on its way through a window that lags behind.
  Gone,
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
  async fn tell(mut self, mut heard: mpsc::UnboundedReceiver<Heard>, was_broken_off: HashMap<ChatId, bool>) {
    self.begins_with_what_was_kept(&was_broken_off).await;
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
        Some(Heard::UsedIn(window)) => {
          if let Some(window) = &window {
            self.is_elsewhere(window);
          }
          self.used_in = window;
        }
        Some(Heard::OfAnother { at, mark, told: None }) => {
          let shown = self.of_others.get(&at).map(|shown| shown.mark);
          if mark == 0 || shown == Some(mark) {
            self.take_away_of_another(at).await;
            self.keeps_what_is_shown().await;
          }
        }
        Some(Heard::OfAnother {
          at,
          mark,
          told: Some(told),
        }) => {
          let about = match told.needs_person {
            true => About::Needs,
            false => About::Done,
          };
          let is_late = mark != 0 && self.of_others.get(&at).is_some_and(|shown| shown.mark >= mark);
          if about.is_wanted(notify()) && !is_late {
            let stays = about == About::Needs;
            let stands = if stays { Stands::Stays } else { Stands::Done };
            self.of_others.insert(at.clone(), ShownHere { mark, stands });
            self.keeps_what_is_shown().await;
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
        Some(Heard::ShownOf(computer, reply)) => {
          let of_it = self.of_others.iter();
          let of_it = of_it.filter(|(at, shown)| shown.stands == Stands::Stays && at.computer() == Some(&computer));
          let shown = of_it.map(|(at, shown)| ShownNotice {
            chat: at.chat(),
            mark: shown.mark,
          });
          let _ = reply.send(shown.collect());
        }
        Some(Heard::Over { window, shown, reply }) => {
          self.is_elsewhere(&window);
          let holds = |notice: &ShownNotice| {
            let now = self.shown.get(&notice.chat);
            now.is_some_and(|now| now.mark == notice.mark)
          };
          let _ = reply.send(shown.into_iter().filter(|notice| !holds(notice)).collect());
        }
        Some(Heard::NothingMore) | None => break,
      }
    }
    for act in self.board.takes_all_away() {
      self.act(act).await;
    }
    let of_others = self.of_others.iter().filter(|(_, shown)| shown.stands == Stands::Stays);
    let of_others: Vec<_> = of_others.map(|(at, _)| at.clone()).collect();
    for at in of_others {
      self.take_away_of_another(at).await;
    }
    self.keeps_what_is_shown().await;
  }

  async fn begins_with_what_was_kept(&mut self, was_broken_off: &HashMap<ChatId, bool>) {
    self.kept = Kept::read(&self.store).await;
    let Kept {
      last_mark,
      own,
      of_others,
    } = self.kept.clone();
    self.last_mark = last_mark;
    for OfAnother {
      computer,
      chat,
      mark,
      stays,
    } in of_others
    {
      if let Some(at) = Address::on(&computer, chat) {
        let stands = if stays { Stands::Stays } else { Stands::Done };
        self.of_others.insert(at, ShownHere { mark, stands });
      }
    }
    // An older one has kept nothing, and may have told that something in these waits for the person.
    let broken_off = was_broken_off.iter().filter(|(_, was_broken_off)| **was_broken_off);
    let mut over: BTreeSet<ChatId> = broken_off.map(|(chat, _)| *chat).collect();
    for own in own {
      let holds = was_broken_off.get(&own.chat) == Some(&false);
      match own.stop().filter(|_| holds) {
        Some(stop) => {
          self.board.still_shows(own.chat, stop);
          let place = match own.is_elsewhere {
            true => At::Elsewhere(None),
            false => At::Here,
          };
          let (chat, mark) = (own.chat, own.mark);
          let stays = Some(own);
          self.shown.insert(chat, Shown { mark, place, stays });
        }
        None => _ = over.insert(own.chat),
      }
    }
    for chat in over {
      self.take_away(chat.into()).await;
    }
    self.keeps_what_is_shown().await;
  }

  fn is_elsewhere(&mut self, window: &Window<Messages>) {
    self.elsewhere.retain(|other| !other.is(window) && !is_gone(other));
    self.elsewhere.push(window.clone());
  }

  async fn act(&mut self, act: Act) {
    match act {
      Act::TakeAway(chat) => {
        match self.shown.remove(&chat) {
          Some(Shown {
            mark,
            place: At::Elsewhere(_),
            ..
          }) => self.take_back(chat, mark),
          _ => self.take_away(chat.into()).await,
        }
        self.keeps_what_is_shown().await;
      }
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
        let needs_person = what.about() == About::Needs;
        let told = Told {
          what: notice.what.clone(),
          of: notice.of.clone(),
          words: notice.words.clone(),
          needs_person,
        };
        let mark = self.next_mark();
        let used_in = self.used_in.clone();
        // The one from before goes, for it can be at another computer than this one. Where it is to be replaced, it stays until then.
        let before = match self.shown.remove(&chat) {
          Some(Shown {
            mark,
            place: At::Elsewhere(window),
            ..
          }) => Some((mark, window)),
          _ => None,
        };
        let is_replaced =
          matches!((&before, &used_in), (Some((_, Some(before))), Some(now)) if before.is(now) && !is_gone(now));
        if let Some((before, _)) = before.as_ref().filter(|_| !is_replaced) {
          self.take_back(chat, *before);
        }
        let shows = used_in.filter(|window| tells(window, chat, Some(told), mark));
        let stays = needs_person.then(|| Own::new(chat, mark, shows.is_some(), &what));
        let place = match shows.is_some() {
          true => At::Elsewhere(shows),
          false => At::Here,
        };
        let is_here = matches!(place, At::Here);
        self.shown.insert(chat, Shown { mark, place, stays });
        self.keeps_what_is_shown().await;
        if !is_here && before.is_none() {
          self.take_away(chat.into()).await;
        }
        if is_here {
          self.show(notice).await;
        }
      }
    }
  }

  /// Higher than each before it, also if the clock is set back. The clock is for data that were lost.
  fn next_mark(&mut self) -> u64 {
    let now = u64::try_from(self.parts.clock.now().timestamp().as_millisecond()).unwrap_or_default();
    self.last_mark = now.max(self.last_mark + 1);
    self.last_mark
  }

  /// Said to all, for the computer that shows it can have come back with another window since then, or have two.
  fn take_back(&self, chat: ChatId, mark: u64) {
    for window in &self.elsewhere {
      tells(window, chat, None, mark);
    }
  }

  async fn keeps_what_is_shown(&mut self) {
    let own = self.shown.values().filter_map(|shown| shown.stays.clone());
    let of_others = self.of_others.iter().filter(|(_, shown)| shown.stands != Stands::Gone);
    let of_others = of_others.filter_map(|(at, shown)| {
      Some(OfAnother {
        computer: at.computer()?.to_owned(),
        chat: at.chat(),
        mark: shown.mark,
        stays: shown.stands == Stands::Stays,
      })
    });
    let now = Kept {
      last_mark: self.last_mark,
      own: own.collect(),
      of_others: of_others.collect(),
    };
    if now == self.kept {
      return;
    }
    match now.save(&self.store).await {
      Ok(()) => self.kept = now,
      Err(error) => tracing::warn!(%error, "after a crash nobody would know which notices are shown"),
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

  async fn take_away_of_another(&mut self, at: Address) {
    if let Some(shown) = self.of_others.get_mut(&at) {
      shown.stands = Stands::Gone;
    }
    self.take_away(at).await;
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

fn is_gone(window: &Window<Messages>) -> bool {
  window.gone().now_or_never().is_some()
}

fn tells(window: &Window<Messages>, chat: ChatId, notice: Option<Told>, mark: u64) -> bool {
  window.tell(&messages::News::Notice { chat, notice, mark }).is_ok()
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
