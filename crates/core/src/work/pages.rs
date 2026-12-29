use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Messages, News};
use simpleharness_link::pages::{AllowedPage, Does, PageAnswer, PersonHas};
use simpleharness_link::question::Who;
use simpleharness_link::serve::{Untold, Window};
use tokio::sync::mpsc;

pub struct Pages(Mutex<Inner>);

struct Inner {
  /// The one that the person has turned to last is the last.
  windows: Vec<Place>,
  last_window: u64,
  calls: HashMap<u64, Open>,
  last_call: u64,
}

struct Place {
  number: u64,
  window: Window<Messages>,
  looks_at: Option<ChatId>,
}

struct Open {
  window: u64,
  heard: mpsc::UnboundedSender<Heard>,
}

#[derive(Clone, Copy)]
pub struct Asking<'a> {
  pub chat: ChatId,
  pub who: &'a Who,
  pub turn: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Heard {
  Says(Box<PageAnswer>),
  Waits { for_person: bool, until: Option<PersonHas> },
}

/// Dropped without an answer, it is given up in the window as well.
pub struct Call {
  pub number: u64,
  pages: Arc<Pages>,
  window: Window<Messages>,
  heard: mpsc::UnboundedReceiver<Heard>,
}

impl Default for Pages {
  fn default() -> Self {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Self(Mutex::new(Inner {
      windows: Vec::new(),
      last_window: 0,
      calls: HashMap::new(),
      // A window can still answer what a runner before this one has asked.
      last_call: now.as_millis() as u64,
    }))
  }
}

impl Pages {
  fn inner(&self) -> MutexGuard<'_, Inner> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn comes(self: &Arc<Self>, window: &Window<Messages>) {
    let number = {
      let mut inner = self.inner();
      if inner.windows.iter().any(|place| place.window.is(window)) {
        return;
      }
      inner.last_window += 1;
      let number = inner.last_window;
      inner.windows.push(Place {
        number,
        window: window.clone(),
        looks_at: None,
      });
      number
    };
    let (pages, window) = (Arc::downgrade(self), window.clone());
    tokio::spawn(async move {
      window.gone().await;
      if let Some(pages) = pages.upgrade() {
        let mut inner = pages.inner();
        inner.windows.retain(|place| place.number != number);
        inner.calls.retain(|_, call| call.window != number);
      }
    });
  }

  pub fn looks_at(self: &Arc<Self>, window: &Window<Messages>, chat: Option<ChatId>) {
    self.comes(window);
    let mut inner = self.inner();
    let Some(at) = inner.windows.iter().position(|place| place.window.is(window)) else {
      return;
    };
    inner.windows[at].looks_at = chat;
    if chat.is_some() {
      let place = inner.windows.remove(at);
      inner.windows.push(place);
    }
  }

  pub fn says(&self, window: &Window<Messages>, call: u64, answer: PageAnswer) {
    let mut inner = self.inner();
    if inner.is_asked(window, call)
      && let Some(open) = inner.calls.remove(&call)
    {
      let _ = open.heard.send(Heard::Says(answer.into()));
    }
  }

  pub fn waits(&self, window: &Window<Messages>, call: u64, for_person: bool, until: Option<PersonHas>) {
    let inner = self.inner();
    if inner.is_asked(window, call) {
      let _ = inner.calls[&call].heard.send(Heard::Waits { for_person, until });
    }
  }

  pub fn choose(&self, chat: ChatId, has_pages: &[u64]) -> Option<u64> {
    let inner = self.inner();
    let mut newest_first = inner.windows.iter().rev();
    let first = newest_first.clone().next();
    let has = newest_first.clone().find(|place| has_pages.contains(&place.number));
    let chosen = has.or_else(|| newest_first.find(|place| place.looks_at == Some(chat)));
    chosen.or(first).map(|place| place.number)
  }

  /// `false` if there is no window.
  pub async fn tell(&self, chat: ChatId, news: &News) -> bool {
    let window = self.choose(chat, &[]);
    let window = {
      let inner = self.inner();
      let place = inner.windows.iter().find(|place| Some(place.number) == window);
      place.map(|place| place.window.clone())
    };
    match window {
      Some(window) => window.tell_at_its_pace(news).await.is_ok(),
      None => false,
    }
  }

  pub fn all(&self) -> Vec<u64> {
    self.inner().windows.iter().map(|place| place.number).collect()
  }

  /// `None` if the window is gone.
  pub async fn ask(
    self: &Arc<Self>,
    window: u64,
    Asking { chat, who, turn }: Asking<'_>,
    page: Option<AllowedPage>,
    does: Does,
  ) -> Option<Call> {
    let (sender, heard) = mpsc::unbounded_channel();
    let call = {
      let mut inner = self.inner();
      let place = inner.windows.iter().find(|place| place.number == window)?;
      let asked = place.window.clone();
      inner.last_call += 1;
      let number = inner.last_call;
      let open = Open { window, heard: sender };
      inner.calls.insert(number, open);
      Call {
        number,
        pages: self.clone(),
        window: asked,
        heard,
      }
    };
    let news = News::InPage {
      call: call.number,
      chat,
      who: who.clone(),
      turn,
      page,
      does,
    };
    match call.window.tell_at_its_pace(&news).await {
      Ok(()) => Some(call),
      Err(error) => {
        if let Untold::NotSent(_) = error {
          tracing::error!(%error, "a window was not asked for something in a page");
        }
        None
      }
    }
  }
}

impl Inner {
  fn is_asked(&self, window: &Window<Messages>, call: u64) -> bool {
    let asked = self.calls.get(&call).map(|call| call.window);
    let asked = asked.and_then(|asked| self.windows.iter().find(|place| place.number == asked));
    asked.is_some_and(|place| place.window.is(window))
  }
}

impl Call {
  /// `None` once the window is gone. After an answer nothing more comes.
  pub async fn next(&mut self) -> Option<Heard> {
    self.heard.recv().await
  }
}

impl Drop for Call {
  fn drop(&mut self) {
    let was_open = self.pages.inner().calls.remove(&self.number).is_some();
    if was_open {
      let _ = self.window.tell(&News::LeavePage(self.number));
    }
  }
}

#[cfg(test)]
pub mod played;

#[cfg(test)]
mod tests {
  use simpleharness_link::messages::Ask;
  use simpleharness_link::pages::{Said, WhyNot};

  use super::played::{Played, soon, there};
  use super::*;

  const CHAT: ChatId = 7;

  async fn lists(pages: &Arc<Pages>, window: u64) -> Option<Call> {
    let who = Who {
      agent: "Codex".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let codex = Asking {
      chat: CHAT,
      who: &who,
      turn: Some(12),
    };
    pages.ask(window, codex, None, Does::List).await
  }

  fn closed() -> PageAnswer {
    Ok(Said::Closed)
  }

  async fn asks(pages: &Arc<Pages>, window: u64) -> Call {
    lists(pages, window).await.unwrap()
  }

  async fn until(is_so: impl Fn() -> bool) {
    let waits = async {
      while !is_so() {
        tokio::task::yield_now().await;
      }
    };
    soon(waits).await;
  }

  #[tokio::test]
  async fn pages_take_the_window_that_has_some_then_the_one_that_shows_the_chat_then_any() {
    let pages = Arc::new(Pages::default());
    assert_eq!(pages.choose(CHAT, &[]), None);
    let (first, second, third) = (
      Played::opens(&pages).await,
      Played::opens(&pages).await,
      Played::opens(&pages).await,
    );
    assert_eq!(pages.all(), [1, 2, 3]);
    assert_eq!(pages.choose(CHAT, &[]), Some(3));
    first.tells(Ask::LooksAt(Some(9))).await;
    assert_eq!(pages.choose(CHAT, &[]), Some(1), "the person is in this one");
    second.tells(Ask::LooksAt(Some(CHAT))).await;
    first.tells(Ask::LooksAt(Some(9))).await;
    assert_eq!(pages.choose(CHAT, &[]), Some(2));
    assert_eq!(pages.choose(CHAT, &[3]), Some(3));
    second.tells(Ask::LooksAt(None)).await;
    assert_eq!(pages.choose(CHAT, &[]), Some(1));
    drop(third);
    until(|| pages.all().len() == 2).await;
    assert_eq!(pages.choose(CHAT, &[3]), Some(1));
    drop((first, second));
    until(|| pages.all().is_empty()).await;
    assert!(lists(&pages, 1).await.is_none());
  }

  #[tokio::test]
  async fn pages_hear_one_answer_and_only_of_the_window_that_was_asked() {
    let pages = Arc::new(Pages::default());
    let mut asked = Played::opens(&pages).await;
    let other = Played::opens(&pages).await;
    let mut call = asks(&pages, 1).await;
    let number = asked.is_asked().await.call;
    assert_eq!(number, call.number);
    other.says(number, closed()).await;
    other.waits(number, true).await;
    asked.waits(number, true).await;
    asked.says(number, Err(WhyNot::Closed)).await;
    asked.says(number, closed()).await;
    asked.waits(number, false).await;
    let waits = Heard::Waits {
      for_person: true,
      until: None,
    };
    assert_eq!(soon(call.next()).await, Some(waits));
    assert_eq!(soon(call.next()).await, Some(Heard::Says(Err(WhyNot::Closed).into())));
    assert_eq!(soon(call.next()).await, None);
    drop(call);

    let given_up = asks(&pages, 1).await;
    let number = asked.is_asked().await.call;
    drop(given_up);
    assert_eq!(
      asked.hears().await,
      News::LeavePage(number),
      "and not of the one before"
    );
    asked.says(number, Ok(Said::Done(there(1, "http://localhost/")))).await;
    let mut next = asks(&pages, 1).await;
    asked.says(number, closed()).await;
    let number = asked.is_asked().await.call;
    asked.says(number, Err(WhyNot::TooLate)).await;
    assert_eq!(soon(next.next()).await, Some(Heard::Says(Err(WhyNot::TooLate).into())));
  }

  #[tokio::test]
  async fn pages_end_every_call_of_a_window_that_goes() {
    let pages = Arc::new(Pages::default());
    let (mut goes, mut stays) = (Played::opens(&pages).await, Played::opens(&pages).await);
    let mut calls = [asks(&pages, 1).await, asks(&pages, 1).await];
    let mut other = asks(&pages, 2).await;
    let first = goes.is_asked().await.call;
    goes.says(first, closed()).await;
    drop(goes);
    assert_eq!(soon(calls[0].next()).await, Some(Heard::Says(closed().into())));
    for call in &mut calls {
      assert_eq!(soon(call.next()).await, None);
    }
    let number = stays.is_asked().await.call;
    stays.says(number, closed()).await;
    assert_eq!(soon(other.next()).await, Some(Heard::Says(closed().into())));
  }

  #[tokio::test]
  async fn pages_never_give_the_number_of_a_call_twice() {
    let before = Arc::new(Pages::default());
    let mut window = Played::opens(&before).await;
    drop(asks(&before, 1).await);
    let last = window.is_asked().await.call;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let next = Arc::new(Pages::default());
    let mut window = Played::opens(&next).await;
    drop(asks(&next, 1).await);
    assert!(window.is_asked().await.call > last);
  }
}
