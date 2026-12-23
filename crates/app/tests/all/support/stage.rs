//! A runner for tests. It is reached over the real link and has its settings and chats in memory. What it does by itself is
//! in `world.rs`; a test can have it answer something else, refuse, or keep the window waiting.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lurq::app::Tree;
use lurq::app::window::WindowHandle;
use lurq::files::DroppedFile;
use simpleharness::clock::Clock;
use simpleharness::desk::Desk;
use simpleharness::known::{SignInTo, WindowPlace};
use simpleharness::outside::Outside;
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{ChatId, Entry, Next, What};
use simpleharness_link::messages::{Ask, Messages, News, Reply, Shown};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::server::ServerState;
use simpleharness_link::task::{Printed, Task};
use simpleharness_link::turn::{Helped, HelperNews, Step};
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::{Notify, oneshot, watch};
use tokio::task::AbortHandle;
use url::Url;

use super::scene;
use super::world::{Answer, Conversation, World, refusal};

/// How long a test waits for something that comes by itself. Other tests and builds run at the same time.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// The page that a sign-in shows in the browser.
pub const SIGN_IN_PAGE: &str = "https://example.com/sign-in";

/// The runner, the clock and the system of one test.
pub struct Stage {
  here: Arc<Here>,
  pub clock: Clock,
  outside: Arc<System>,
  /// What the timers of lurq count from. It moves only with the clock.
  moment: Mutex<Instant>,
  runtime: Option<Runtime>,
}

/// What happens when a window wants to reach the runner.
#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
  Works,
  /// It is on its way until this changes.
  Waits,
  /// The runner cannot be started, and this is why.
  Fails(String),
}

impl Stage {
  /// A runner that nobody has used yet: no project, no chat, and the two sign-ins that are on the computer.
  pub fn new() -> Self {
    Self::with(World::first())
  }

  /// The world of the drawings.
  pub fn drawn() -> Self {
    Self::with(scene::world())
  }

  pub fn with(world: World) -> Self {
    let runtime = Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let clock = Clock::standing(scene::now(), scene::zone());
    Self {
      here: Arc::new(Here {
        world: Mutex::new(world),
        asked: Mutex::default(),
        rules: Mutex::default(),
        windows: Mutex::default(),
        sign_ins: Mutex::default(),
        serving: Mutex::default(),
        reach: watch::Sender::new(Reach::Works),
        changed: Notify::new(),
        moved: Mutex::new(Instant::now()),
        clock: clock.clone(),
      }),
      clock,
      outside: Arc::default(),
      moment: Mutex::new(Instant::now()),
      runtime: Some(runtime.unwrap()),
    }
  }

  // What the window has asked, and what it is told.

  /// Everything the runner was asked so far that this takes something from, in its order:
  /// `stage.asked(|ask| match ask { Ask::Rename { title, .. } => Some(title.clone()), _ => None })`.
  pub fn asked<T>(&self, take: impl Fn(&Ask) -> Option<T>) -> Vec<T> {
    lock(&self.here.asked).iter().filter_map(take).collect()
  }

  /// Forgets what it was asked until now.
  pub fn forget_asked(&self) {
    lock(&self.here.asked).clear();
  }

  /// Answers in place of the runner wherever this has an answer. What was laid down last is asked first.
  pub fn answers(&self, answer: impl Fn(&Ask) -> Option<Answer> + Send + Sync + 'static) {
    lock(&self.here.rules).push(Rule::Answer(Arc::new(answer)));
  }

  /// Refuses these with a sentence, until `obeys`.
  pub fn refuses(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static, sentence: &str) {
    let refusal = refusal(sentence);
    self.answers(move |ask| which(ask).then(|| Err(refusal.clone())));
  }

  /// Takes away all that was laid down with `answers` and `refuses`.
  pub fn obeys(&self) {
    lock(&self.here.rules).retain(|rule| !matches!(rule, Rule::Answer(_)));
  }

  /// Lets these wait until the result is dropped, or `go` is called. Then they are answered as ever.
  #[must_use = "they wait only as long as this is kept"]
  pub fn holds(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) -> Held {
    let (go, wait) = watch::channel(false);
    lock(&self.here.rules).push(Rule::Hold(Arc::new(which), wait));
    Held(go)
  }

  /// Tells every window something, whatever the world says.
  pub fn tells(&self, news: &News) {
    lock(&self.here.windows).tell(news);
    self.here.moves();
  }

  // What is there.

  /// Looks at what there is.
  pub fn world<T>(&self, look: impl FnOnce(&World) -> T) -> T {
    look(&lock(&self.here.world))
  }

  /// Changes what there is, and tells the windows what is different.
  pub fn change<T>(&self, change: impl FnOnce(&mut World) -> T) -> T {
    self.here.change(change)
  }

  /// The same for one chat: `stage.chat(scene::CSV, |chat| chat.text("I’ll look at it."))`. What is added happens now.
  pub fn chat<T>(&self, id: ChatId, change: impl FnOnce(&mut Conversation) -> T) -> T {
    let now = self.clock.now();
    self.change(|world| {
      let chat = world.chat_mut(id).unwrap_or_else(|_| panic!("there is no chat {id}"));
      chat.at = now;
      change(chat)
    })
  }

  /// The person has signed in in their browser. Whoever waits for it is told.
  pub fn signs_in(&self, to: &SignInTo) {
    self.change(|world| match to {
      SignInTo::Account(id) => {
        if world.standings.get(id).is_some_and(Result::is_err) {
          world.standings.remove(id);
        }
      }
      SignInTo::Server(name) => {
        let ready = ServerState::Ready {
          tools: Vec::new(),
          left_out: None,
        };
        world.server(name, ready);
        for status in world.servers.iter_mut().filter(|status| status.name == *name) {
          status.signed_in = true;
        }
      }
    });
    self.end_sign_in(to, Ok(Reply::Done));
  }

  pub fn sign_in_fails(&self, to: &SignInTo, sentence: &str) {
    self.end_sign_in(to, Err(refusal(sentence)));
  }

  fn end_sign_in(&self, to: &SignInTo, how: Answer) {
    let waiting = lock(&self.here.sign_ins).remove(to);
    let waiting = waiting.unwrap_or_else(|| panic!("nobody signs in to {to:?}"));
    let _ = waiting.send(how);
  }

  // The connection.

  /// The runner is gone, as after a crash. A window that reaches for it finds another one, which has what is in the world.
  pub fn crash(&self) {
    for serving in lock(&self.here.serving).drain(..) {
      serving.abort();
    }
    *lock(&self.here.windows) = Windows::default();
    lock(&self.here.sign_ins).clear();
    self.here.moves();
  }

  /// What happens from now on when a window wants to reach the runner.
  pub fn reach(&self, how: Reach) {
    self.here.reach.send_replace(how);
  }

  pub fn is_reached(&self) -> bool {
    *self.here.reach.borrow() == Reach::Works
  }

  // The time.

  /// Sets the clock: `stage.at("2026-03-12 23:59")`, in the zone of the drawings.
  pub fn at(&self, time: &str) {
    self.clock.set(scene::time(time), scene::zone());
  }

  /// Moves the clock on, and with it what waits for it: `Clock::after`, and at the next pass of a screen the timers of lurq.
  pub fn wait(&self, time: Duration) {
    self.clock.pass(time);
    *lock(&self.moment) += time;
  }

  pub fn moment(&self) -> Instant {
    *lock(&self.moment)
  }

  // The system.

  /// The person chooses this folder in the next dialog for folders. Without this they close it.
  pub fn picks(&self, folder: &str) {
    lock(&self.outside.folders).push_back(PathBuf::from(folder));
  }

  /// The same for the next dialog for pictures.
  pub fn picks_pictures(&self, pictures: impl IntoIterator<Item = PathBuf>) {
    lock(&self.outside.pictures).push_back(pictures.into_iter().collect());
  }

  /// The addresses that were to be shown in the browser.
  pub fn shown(&self) -> Vec<String> {
    lock(&self.outside.shown).clone()
  }

  /// Takes what lurq itself would show there.
  pub fn browser(&self) -> impl Fn(&str) + Send + Sync + 'static {
    let outside = self.outside.clone();
    move |url| lock(&outside.shown).push(url.to_owned())
  }

  // Without a screen.

  /// The desk of a window that nobody sees and that draws nothing, for a test of what the window knows. If the runner can be
  /// reached, it has told all that it tells by itself. To see how that begins, let it wait before: `reach(Reach::Waits)`.
  pub fn desk(&self) -> Desk {
    let desk = self.desk_of(Tree::new().window().handle());
    if self.is_reached() {
      self.until("the runner has told what there is", || {
        desk.known.has_begun().get_untracked() && desk.known.remembered().is_read.get_untracked()
      });
    }
    desk
  }

  pub fn desk_of(&self, window: WindowHandle) -> Desk {
    let door = Arc::new(Door(self.here.clone()));
    Desk::new(door, self.clock.clone(), self.outside.clone(), window, self.runtime())
  }

  pub fn runtime(&self) -> Handle {
    let runtime = self.runtime.as_ref().expect("it is there until the stage is dropped");
    runtime.handle().clone()
  }

  /// Runs something to its end that waits, such as `desk.known.ask(..)`.
  pub fn block_on<T>(&self, what: impl Future<Output = T>) -> T {
    self.runtime().block_on(async {
      tokio::time::timeout(PATIENCE, what)
        .await
        .unwrap_or_else(|_| panic!("it has not ended after {PATIENCE:?}"))
    })
  }

  /// Waits until something holds that comes by itself. For what is on a screen there is `Screen::until`.
  pub fn until(&self, what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();
    while !holds() {
      let asked = self.last_asked();
      assert!(
        began.elapsed() < PATIENCE,
        "still not after {PATIENCE:?}: {what}\nThe runner was asked: {asked}"
      );
      thread::sleep(Duration::from_millis(1));
    }
  }

  /// Waits until nothing has been asked, answered or told for a moment: for a test that something does not happen.
  pub fn settle(&self) {
    self.until("nothing happens any more", || self.is_quiet());
  }

  pub fn is_quiet(&self) -> bool {
    lock(&self.here.moved).elapsed() > Duration::from_millis(60)
  }

  /// The last things that the runner was asked, for a test that has failed.
  pub fn last_asked(&self) -> String {
    let asked = lock(&self.here.asked);
    let last = asked.iter().skip(asked.len().saturating_sub(12));
    last
      .map(|ask| {
        let mut ask = format!("{ask:?}");
        if ask.len() > 200 {
          ask.truncate(ask.floor_char_boundary(200));
          ask.push('…');
        }
        format!("\n  {ask}")
      })
      .collect()
  }
}

impl Drop for Stage {
  fn drop(&mut self) {
    if let Some(runtime) = self.runtime.take() {
      runtime.shutdown_background();
    }
  }
}

/// Asks that wait until this is dropped.
pub struct Held(watch::Sender<bool>);

impl Held {
  pub fn go(self) {}
}

impl Drop for Held {
  fn drop(&mut self) {
    self.0.send_replace(true);
  }
}

type Which = Arc<dyn Fn(&Ask) -> bool + Send + Sync>;
type Laid = Arc<dyn Fn(&Ask) -> Option<Answer> + Send + Sync>;

enum Rule {
  Answer(Laid),
  Hold(Which, watch::Receiver<bool>),
}

/// The runner itself.
struct Here {
  world: Mutex<World>,
  asked: Mutex<Vec<Ask>>,
  rules: Mutex<Vec<Rule>>,
  windows: Mutex<Windows>,
  sign_ins: Mutex<HashMap<SignInTo, oneshot::Sender<Answer>>>,
  serving: Mutex<Vec<AbortHandle>>,
  reach: watch::Sender<Reach>,
  /// The world is not as it was.
  changed: Notify,
  /// When something was last asked, answered or told.
  moved: Mutex<Instant>,
  clock: Clock,
}

/// Who is told what.
#[derive(Default)]
struct Windows {
  /// Those that follow.
  follow: Vec<Window<Messages>>,
  /// Those that have a chat open, with the number of that look.
  look: Vec<(Window<Messages>, ChatId, u64)>,
}

impl Windows {
  fn tell(&mut self, news: &News) {
    self.follow.retain(|window| window.tell(news).is_ok());
  }

  fn tell_of(&mut self, chat: ChatId, news: impl Fn(u64) -> News) {
    self
      .look
      .retain(|(window, id, look)| *id != chat || window.tell(&news(*look)).is_ok());
  }
}

/// What a window knows of a chat, to find out what is new.
struct Known {
  shown: Shown,
  last: u64,
  tasks: Vec<Task>,
  files: Vec<Edited>,
}

impl Known {
  fn of(chat: &Conversation) -> Self {
    Self {
      shown: chat.shown(),
      last: chat.last(),
      tasks: chat.tasks.clone(),
      files: chat.files.clone(),
    }
  }
}

impl Here {
  fn moves(&self) {
    *lock(&self.moved) = Instant::now();
    self.changed.notify_waiters();
  }

  fn change<T>(&self, change: impl FnOnce(&mut World) -> T) -> T {
    let mut world = lock(&self.world);
    let before = (world.settings.clone(), world.servers.clone(), world.limits.clone());
    let chats: HashMap<ChatId, Known> = world
      .chats
      .iter()
      .map(|chat| (chat.listed.id, Known::of(chat)))
      .collect();
    let changed = change(&mut world);

    let mut windows = lock(&self.windows);
    let (settings, servers, limits) = before;
    if world.settings != settings {
      windows.tell(&News::Settings(world.settings.clone()));
    }
    if world.servers != servers {
      windows.tell(&News::Servers(world.servers.clone()));
    }
    if world.limits != limits {
      windows.tell(&News::Limits(world.limits.clone()));
    }
    for chat in &world.chats {
      let id = chat.listed.id;
      let before = chats.get(&id);
      let last = before.map_or(0, |before| before.last);
      if chat.last() < last {
        let back = chat.last();
        windows.tell_of(id, |look| News::Next {
          chat: id,
          look,
          next: Next::Back(back),
        });
      }
      let new = after(&chat.entries, last);
      if !new.is_empty() {
        windows.tell_of(id, |look| News::Next {
          chat: id,
          look,
          next: Next::Entries(new.clone()),
        });
      }
      if before.is_none_or(|before| before.tasks != chat.tasks) {
        windows.tell_of(id, |look| News::Tasks {
          chat: id,
          look,
          tasks: chat.tasks.clone(),
        });
      }
      if before.is_none_or(|before| before.files != chat.files) {
        windows.tell_of(id, |look| News::Changes {
          chat: id,
          look,
          files: chat.files.clone(),
        });
      }
      let shown = chat.shown();
      if before.is_none_or(|before| before.shown != shown) {
        windows.tell(&News::Chat(shown));
      }
    }
    for gone in chats.keys().filter(|id| world.chat(**id).is_none()) {
      windows.tell(&News::Gone(*gone));
      windows.look.retain(|(_, chat, _)| chat != gone);
    }
    drop((windows, world));
    self.moves();
    changed
  }

  fn follow(&self, window: &Window<Messages>) {
    let world = lock(&self.world);
    let mut windows = lock(&self.windows);
    windows.follow.retain(|other| !other.is(window));
    windows.follow.push(window.clone());
    for news in [
      News::Settings(world.settings.clone()),
      News::Servers(world.servers.clone()),
      News::Limits(world.limits.clone()),
      News::Chats(world.chats.iter().map(Conversation::shown).collect()),
    ] {
      let _ = window.tell(&news);
    }
  }

  fn open(&self, window: &Window<Messages>, id: ChatId, from: u64, look: u64) -> Answer {
    let mut world = lock(&self.world);
    let chat = world.chat_mut(id)?;
    let mut windows = lock(&self.windows);
    windows.look.retain(|(other, chat, _)| *chat != id || !other.is(window));
    windows.look.push((window.clone(), id, look));
    let last = chat.last();
    if from > last {
      let next = Next::Back(last);
      let _ = window.tell(&News::Next { chat: id, look, next });
    }
    let new = after(&chat.entries, from);
    if !new.is_empty() {
      let next = Next::Entries(new);
      let _ = window.tell(&News::Next { chat: id, look, next });
    }
    let tasks = chat.tasks.clone();
    let _ = window.tell(&News::Tasks { chat: id, look, tasks });
    let files = chat.files.clone();
    let _ = window.tell(&News::Changes { chat: id, look, files });
    Ok(Reply::Opened(last))
  }

  /// The next piece of what a command prints, once there is one.
  async fn output(&self, chat: ChatId, task: u32, from: u64) -> Answer {
    loop {
      let mut changed = std::pin::pin!(self.changed.notified());
      changed.as_mut().enable();
      let printed = {
        let mut world = lock(&self.world);
        let chat = world.chat_mut(chat)?;
        let Some(own) = chat.tasks.iter().find(|own| own.id == task) else {
          return Ok(Reply::Output(None));
        };
        let all = chat.printed.get(&task).map_or("", String::as_str);
        let begins = usize::try_from(from).unwrap_or(usize::MAX).min(all.len());
        Printed {
          from: begins as u64,
          text: all[begins..].to_owned(),
          next: all.len() as u64,
          total: all.len() as u64,
          over: own.state.is_over(),
        }
      };
      if printed.over || !printed.text.is_empty() {
        return Ok(Reply::Output(Some(printed)));
      }
      changed.await;
    }
  }

  async fn sign_in(&self, window: &Window<Messages>, to: SignInTo) -> Answer {
    let (done, wait) = oneshot::channel();
    lock(&self.sign_ins).insert(to, done);
    let page = Url::parse(SIGN_IN_PAGE).unwrap();
    let _ = window.tell(&News::Show(page));
    wait.await.unwrap_or_else(|_| Err(refusal("The sign-in was given up.")))
  }

  /// What the runner does by itself.
  async fn really(&self, window: &Window<Messages>, ask: Ask) -> Answer {
    match ask {
      Ask::Follow => self.follow(window),
      Ask::Open { chat, after, look } => return self.open(window, chat, after, look),
      Ask::Close { chat, look } => {
        let is_it = |other: &Window<Messages>, id, number| other.is(window) && id == chat && number <= look;
        let mut windows = lock(&self.windows);
        windows.look.retain(|(other, id, number)| !is_it(other, *id, *number));
      }
      Ask::Output { chat, task, from } => return self.output(chat, task, from).await,
      Ask::SignIn(account) => return self.sign_in(window, SignInTo::Account(account)).await,
      Ask::SignInToServer(server) => return self.sign_in(window, SignInTo::Server(server)).await,
      Ask::CancelSignIn(account) => drop(lock(&self.sign_ins).remove(&SignInTo::Account(account))),
      Ask::CancelSignInToServer(server) => drop(lock(&self.sign_ins).remove(&SignInTo::Server(server))),
      ask => {
        let now = self.clock.now();
        return self.change(|world| world.answer(&ask, now));
      }
    }
    Ok(Reply::Done)
  }
}

/// What somebody has not got yet who has everything up to this number.
fn after(entries: &[Entry], last: u64) -> Vec<Entry> {
  let new = entries.partition_point(|entry| entry.number <= last);
  let mut new = entries[new..].to_vec();
  if let Some(first) = new.first_mut() {
    let many = usize::try_from(first.number - last).unwrap_or(usize::MAX);
    if let What::Step(Step::Text(text))
    | What::Helped(Helped {
      what: HelperNews::Step(Step::Text(text)),
      ..
    }) = &mut first.what
    {
      text.drain(..text.len().saturating_sub(many));
    }
  }
  new
}

impl Service for Here {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Answer> {
    Box::pin(async move {
      lock(&self.asked).push(ask.clone());
      self.moves();
      let (mut holds, mut laid) = (Vec::new(), Vec::new());
      for rule in lock(&self.rules).iter().rev() {
        match rule {
          Rule::Answer(answer) => laid.push(answer.clone()),
          Rule::Hold(which, wait) if which(&ask) => holds.push(wait.clone()),
          Rule::Hold(..) => {}
        }
      }
      for mut wait in holds {
        let _ = wait.wait_for(|go| *go).await;
      }
      let answer = match laid.iter().find_map(|answer| answer(&ask)) {
        Some(answer) => answer,
        None => self.really(window, ask).await,
      };
      self.moves();
      answer
    })
  }

  fn works(&self) -> bool {
    false
  }
}

/// The way to the runner, as the window has it.
struct Door(Arc<Here>);

impl Runner for Door {
  fn name(&self) -> &str {
    "This PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async move {
      let mut reach = self.0.reach.subscribe();
      let how = reach.wait_for(|reach| *reach != Reach::Waits).await;
      if let Ok(Reach::Fails(why)) = how.as_deref() {
        return Err(RunnerError::NotStarted {
          name: self.name().to_owned(),
          why: why.clone(),
        });
      }
      drop(how);
      let (window, runner) = tokio::io::duplex(1 << 16);
      let serving = tokio::spawn(serve_one(way(runner), self.0.clone()));
      lock(&self.0.serving).push(serving.abort_handle());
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

/// The browser, and the dialogs for files and folders.
#[derive(Default)]
struct System {
  shown: Mutex<Vec<String>>,
  folders: Mutex<VecDeque<PathBuf>>,
  pictures: Mutex<VecDeque<Vec<PathBuf>>>,
}

impl Outside for System {
  fn show(&self, url: &Url) {
    lock(&self.shown).push(url.to_string());
  }

  fn folder(&self, _: &str, _: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
    let folder = lock(&self.folders).pop_front();
    Box::pin(async { folder })
  }

  fn pictures(&self, _: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    let pictures = lock(&self.pictures).pop_front().unwrap_or_default();
    Box::pin(async { pictures.into_iter().map(DroppedFile::from_path).collect() })
  }

  /// There is one screen, as large as this.
  fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
    (0..2560).contains(&place.x) && (0..1440).contains(&place.y)
  }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
