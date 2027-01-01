use std::hint;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lurq::app::window::WindowHandle;
use lurq::files::DroppedFile;
use simpleharness::desk::Desk;
use simpleharness::devices::Another;
use simpleharness::known::{Opening, SignInTo, WindowPlace};
use simpleharness::outside::Outside;
use simpleharness::place::Place;
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::{ChatId, Entry, Next, What};
use simpleharness_link::messages::{Ask, Messages, News, Reply, Shown};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::settings::{Account, Change, NewAccount, Settings, deepseek};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use tokio::runtime::{Builder, Handle};
use tokio::task::yield_now;
use url::Url;

use super::{hidden_window, listed, said};
use crate::support::conversation::Conversation;
use crate::support::scene::{self, FERRY_TIMES, NOTES_SITE};
use crate::support::stage::Stage;
use crate::support::web;
use crate::support::world::Answer;

const TIMES: u64 = 1000;
/// Each tries it for itself: a window takes the news of its runner at most sixty times a second.
const WINDOWS: u64 = 8;

/// Unlike that of the stage it has several threads, and so has its window.
#[derive(Clone, Default)]
struct Played(Arc<Inner>);

#[derive(Default)]
struct Inner {
  window: Mutex<Option<Window<Messages>>>,
  accounts: AtomicU64,
  shown: AtomicU64,
}

fn spin(time: Duration) {
  let began = Instant::now();
  while began.elapsed() < time {
    hint::spin_loop();
  }
}

impl Played {
  fn tell(&self, news: News) {
    let window = self.0.window.lock().unwrap().clone();
    window.unwrap().tell(&news).unwrap();
  }

  async fn until_it_takes(&self, news: impl IntoIterator<Item = News>) {
    // While the window still gathers after the first, the others come together: first the page, which one can see, and then
    // the news.
    let before = self.0.shown.load(Ordering::Acquire);
    let limit = |account: u64| Limit {
      account: account.to_string(),
      model: None,
      ran_as: Vec::new(),
      until: None,
    };
    self.tell(News::Limits(vec![limit(before)]));
    self.tell(News::SignInAt {
      page: Url::parse("https://example.com").unwrap(),
      to: SignInTo::Account("codex".to_owned()),
    });
    news.into_iter().for_each(|news| self.tell(news));
    let began = Instant::now();
    while self.0.shown.load(Ordering::Acquire) == before {
      assert!(began.elapsed() < PATIENCE, "the page is not shown");
      yield_now().await;
    }
  }
}

impl Service for Played {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Answer> {
    Box::pin(async move {
      Ok(match ask {
        Ask::Follow => {
          *self.0.window.lock().unwrap() = Some(window.clone());
          self.tell(News::Settings(Settings::default()));
          self.tell(News::Chats(Vec::new()));
          Reply::Done
        }
        Ask::Remembered => Reply::Remembered(None),
        Ask::Change(Change::AddAccount(_)) => {
          let number = self.0.accounts.fetch_add(1, Ordering::Relaxed);
          Reply::Changed(Some(number.to_string()))
        }
        Ask::Open { chat, look, .. } => {
          self
            .until_it_takes([1, 2].map(|number| entry(chat, look, number)))
            .await;
          Reply::Opened(1)
        }
        _ => Reply::Done,
      })
    })
  }

  fn works(&self) -> bool {
    false
  }
}

fn entry(chat: ChatId, look: u64, number: u64) -> News {
  let entry = Entry {
    thinking_since: None,
    number,
    at: 0,
    what: What::Said(number.to_string()),
    pictures: Vec::new(),
    planned_by: None,
    was_planned: false,
    command: None,
    device: None,
  };
  let next = Next::Entries(vec![entry]);
  News::Next { chat, look, next }
}

impl Runner for Played {
  fn name(&self) -> &str {
    "This PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let (window, runner) = tokio::io::duplex(1 << 16);
      tokio::spawn(serve_one(way(runner), Arc::new(self.clone())));
      Ok(way(window))
    })
  }
}

fn way(end: tokio::io::DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(end);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

impl Outside for Played {
  fn show(&self, _: &Url) {
    let before = self.0.shown.fetch_add(1, Ordering::Release);
    // Nobody knows how long the other thread takes to come, so each time this one is a little later.
    spin(Duration::from_micros(before % 125));
  }

  fn folder(&self, _: &str, _: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
    Box::pin(async { None })
  }

  fn pictures(&self, _: &Words, _: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    Box::pin(async { Vec::new() })
  }

  fn is_on_a_screen(&self, _: &WindowPlace) -> bool {
    false
  }

  fn is_in_front(&self, _: &WindowHandle) -> bool {
    true
  }

  fn to_front(&self, _: &WindowHandle) {}

  fn edit_script(&self, file: &str) {
    self.open_folder(file)
  }
  fn open_folder(&self, _: &str) {}
  fn open_computer(&self, _: &Another) {}
}

const PATIENCE: Duration = Duration::from_secs(20);

#[track_caller]
fn until(what: &str, mut holds: impl FnMut() -> bool) {
  let began = Instant::now();
  while !holds() {
    assert!(began.elapsed() < PATIENCE, "still not: {what}");
    thread::sleep(Duration::from_micros(200));
  }
}

fn a_thousand_times(does: impl Fn(&Handle, &Desk, &Played, u64) + Sync) {
  let runtime = Builder::new_multi_thread()
    .worker_threads(4)
    .enable_all()
    .build()
    .unwrap();
  let does = &does;
  thread::scope(|scope| {
    for _ in 0..WINDOWS {
      let runtime: Handle = runtime.handle().clone();
      scope.spawn(move || {
        let played = Played::default();
        let clock = Clock::standing(scene::now(), scene::zone());
        let (runner, outside) = (Arc::new(played.clone()), Arc::new(played.clone()));
        let web = Arc::new(web::Played::new(clock.clone(), runtime.clone()));
        let desk = Desk::new(runner, None, clock, outside, web, hidden_window(), runtime.clone());
        until("the runner is there", || desk.known.is_there());
        (1..=TIMES / WINDOWS).for_each(|round| does(&runtime, &desk, &played, round));
      });
    }
  });
  runtime.shutdown_background();
}

#[test]
fn known_chat_shows_what_comes_while_it_is_being_opened() {
  a_thousand_times(|_, desk, _, round| {
    desk.places.go(Place::Chat(round));
    let chat = desk.known.shown().get_untracked();
    assert_eq!(chat.number.get_untracked(), Some(round));
    let began = Instant::now();
    while said(&chat) != ["1", "2"] || chat.opening.get_untracked() != Opening::There {
      assert!(began.elapsed() < PATIENCE, "still only {:?}", said(&chat));
      // Who writes has to wait for who reads. Both that write then stand side by side.
      chat.lines.with_untracked(|_| spin(Duration::from_micros(50)));
    }
  });
}

#[test]
fn known_chat_is_as_in_the_list_also_if_it_changes_while_it_is_opened() {
  let shown = |id, project: &str, title: &str| -> Shown { Conversation::new(id, project, title, 0).shown() };
  a_thousand_times(|runtime, desk, played, id| {
    played.tell(News::Chat(shown(id, FERRY_TIMES, "Before")));
    until("it is there", || listed(desk, id).is_some());
    let now = shown(id, NOTES_SITE, "Now");
    runtime.block_on(played.until_it_takes([News::Chat(now.clone())]));
    desk.places.go(Place::Chat(id));
    let chat = desk.known.shown().get_untracked();
    until("it is as in the list", || {
      let own = chat.listed.get_untracked();
      own.is_some_and(|own| *own == now)
        && listed(desk, id).is_some_and(|own| *own == now)
        && chat.project.get_untracked().as_deref() == Some(NOTES_SITE)
    });
  });
}

#[test]
fn known_account_is_in_the_settings_also_if_they_change_while_it_is_kept() {
  a_thousand_times(|runtime, desk, played, round| {
    let trying = desk.known.try_account(NewAccount {
      name: "Tried".to_owned(),
      agent: deepseek(),
      key: None,
      model: None,
      effort: None,
    });
    let trying = runtime.block_on(trying).ok().unwrap();
    let id = trying.account().to_owned();
    let account = |id: String, name: &str| Account {
      id,
      name: name.to_owned(),
      agent: deepseek(),
      key: None,
      model: None,
      effort: None,
    };
    // Many, for as long as they are compared nobody has written them yet.
    let others = (0..100).map(|number| account(format!("other-{number}"), "Other"));
    let mut settings = Settings {
      accounts: others.collect(),
      ..Settings::default()
    };
    settings.accounts.push(account(id, "Tried"));
    played.tell(News::Settings(settings.clone()));
    settings
      .accounts
      .push(account("last".to_owned(), &format!("Round {round}")));
    runtime.block_on(played.until_it_takes([News::Settings(settings.clone())]));
    trying.keep();
    until("both are there", || *desk.known.settings().get_untracked() == settings);
  });
}

#[test]
fn known_waits_for_every_browser_it_was_told_to_and_for_no_other() {
  const KEPT: u64 = 100;
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.refuses(|ask| matches!(ask, Ask::SignInToServer(_)), "No.");
  let to = |number: u64| SignInTo::Server(format!("server-{number}"));
  for number in 0..TIMES {
    desk.known.sign_in(to(number));
    if number >= KEPT {
      desk.known.cancel(&to(number - KEPT));
    }
  }
  stage.until("all have ended", || {
    let all = desk.known.signing_in().get_untracked();
    all.iter().all(|own| own.refused.is_some())
  });
  stage.settle();
  let all = desk.known.signing_in().get_untracked();
  let left: Vec<SignInTo> = all.iter().map(|own| own.to.clone()).collect();
  assert_eq!(left, (TIMES - KEPT..TIMES).map(to).collect::<Vec<_>>());
}
