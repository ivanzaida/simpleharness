use std::collections::VecDeque;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use futures_util::future::BoxFuture;
use lurq::app::Tree;
use lurq::app::window::WindowHandle;
use lurq::files::DroppedFile;
use simpleharness::desk::Desk;
use simpleharness::devices::{Another, Devices};
use simpleharness::known::{SignInTo, WindowPlace};
use simpleharness::outside::Outside;
use simpleharness::web::Web;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, News};
use simpleharness_link::told::Told;
use simpleharness_link::window::{Heard, Link};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::screen::Backstage;
use tokio::sync::{oneshot, watch};
use url::Url;

use super::conversation::Conversation;
use super::keeper::Keeper;
use super::runner::{Breaks, Door, Here, Rule};
use super::scene;
use super::web::Played;
use super::world::{Answer, World, refusal};

pub const SIGN_IN_PAGE: &str = "https://example.com/sign-in";

pub struct Stage {
  here: Arc<Here>,
  outside: Arc<System>,
  web: Arc<Played>,
  pub keeper: Keeper,
  elsewhere: OnceLock<&'static str>,
  pub backstage: Arc<Backstage>,
}

impl Deref for Stage {
  type Target = Backstage;

  fn deref(&self) -> &Backstage {
    &self.backstage
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
  Works,
  Waits,
  Fails(String),
  /// Until the folder that it names is chosen.
  NoData(Told),
  Older(String),
  Newer(String),
}

impl Stage {
  pub fn new() -> Self {
    Self::with(World::first())
  }

  pub fn drawn() -> Self {
    Self::with(scene::world())
  }

  pub fn with(world: World) -> Self {
    let clock = Clock::standing(scene::now(), scene::zone());
    let here = Arc::new(Here::new(world, clock.clone()));
    let asked = here.clone();
    let backstage = Backstage::with(clock, move || last_asked(&asked));
    Self::of(here, Arc::new(backstage))
  }

  /// Another computer that the same window works with. Its screen is that of the first.
  pub fn beside(first: &Self, name: &'static str, world: World) -> Self {
    let here = Arc::new(Here::new(world, first.clock.clone()));
    let own = Self::of(here, first.backstage.clone());
    own.is_on(name);
    own
  }

  fn of(here: Arc<Here>, backstage: Arc<Backstage>) -> Self {
    backstage.runtime().spawn(here.clone().tells());
    Self {
      here,
      outside: Arc::new(System::new(&backstage)),
      web: Arc::new(Played::new(backstage.clock.clone(), backstage.runtime())),
      keeper: Keeper::new(),
      elsewhere: OnceLock::new(),
      backstage,
    }
  }

  /// Its windows work with the runner of that computer.
  pub fn is_on(&self, computer: &'static str) {
    self.elsewhere.set(computer).expect("it is on one computer");
  }

  pub fn asked<T>(&self, take: impl Fn(&Ask) -> Option<T>) -> Vec<T> {
    lock(&self.here.asked).iter().filter_map(take).collect()
  }

  pub fn forget_asked(&self) {
    lock(&self.here.asked).clear();
  }

  pub fn answers(&self, answer: impl Fn(&Ask) -> Option<Answer> + Send + Sync + 'static) {
    lock(&self.here.rules).push(Rule::Answer(Arc::new(answer)));
  }

  pub fn refuses(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static, sentence: &str) {
    let refusal = refusal(sentence);
    self.answers(move |ask| which(ask).then(|| Err(refusal.clone())));
  }

  pub fn obeys(&self) {
    lock(&self.here.rules).retain(|rule| !matches!(rule, Rule::Answer(_) | Rule::Break(..)));
  }

  pub fn breaks(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) {
    lock(&self.here.rules).push(Rule::Break(Arc::new(which), Breaks::First));
  }

  pub fn breaks_once_done(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) {
    lock(&self.here.rules).push(Rule::Break(Arc::new(which), Breaks::OnceDone));
  }

  pub fn holds(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) -> Held {
    let (held, wait) = Held::new();
    lock(&self.here.rules).push(Rule::Hold(Arc::new(which), wait));
    held
  }

  pub fn holds_replies(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) -> Held {
    let (held, wait) = Held::new();
    lock(&self.here.rules).push(Rule::HoldReply(Arc::new(which), wait));
    held
  }

  pub fn holds_news(&self) -> Held {
    self.here.silent.send_modify(|by| *by += 1);
    let here = self.here.clone();
    Held(Some(Box::new(move || here.silent.send_modify(|by| *by -= 1))))
  }

  pub fn tells(&self, news: &News) {
    self.here.acts(|inside| inside.tell_all(news));
  }

  pub fn world<T>(&self, look: impl FnOnce(&World) -> T) -> T {
    look(&self.here.inside().world)
  }

  pub fn change<T>(&self, change: impl FnOnce(&mut World) -> T) -> T {
    self.here.acts(|inside| inside.change(change))
  }

  pub fn chat<T>(&self, id: ChatId, change: impl FnOnce(&mut Conversation) -> T) -> T {
    let now = self.clock.now();
    self.change(|world| {
      let chat = world.chat_mut(id).unwrap_or_else(|_| panic!("there is no chat {id}"));
      chat.at = now;
      change(chat)
    })
  }

  pub fn signs_in(&self, to: &SignInTo) {
    self.rests();
    self.here.acts(|inside| inside.signs_in(to));
  }

  pub fn sign_in_fails(&self, to: &SignInTo, sentence: &str) {
    self.rests();
    self.here.acts(|inside| {
      let _ = inside.waiting(to).send(Err(refusal(sentence)));
    });
  }

  /// The servers stay as they are, while a real runner would connect them anew.
  pub fn crash(&self) {
    self.here.crash(|_| {});
  }

  pub fn crash_losing(&self, id: ChatId, after: u64) {
    self.here.crash(|world| {
      let chat = world.chat_mut(id).unwrap_or_else(|_| panic!("there is no chat {id}"));
      chat.forget_after(after);
    });
  }

  pub fn cut(&self) {
    self.here.cut();
  }

  pub fn reach(&self, how: Reach) {
    self.here.reach.send_replace(how);
  }

  pub fn is_reached(&self) -> bool {
    *self.here.reach.borrow() == Reach::Works
  }

  pub fn line(&self) -> (Link<Messages>, Heard<Messages>) {
    let door = self.door();
    self
      .block_on(Link::open(&door))
      .unwrap_or_else(|error| panic!("the runner cannot be reached: {error}"))
  }

  pub fn picks(&self, folder: &str) {
    self.outside.picks(folder);
  }

  pub fn picks_pictures(&self, pictures: impl IntoIterator<Item = PathBuf>) {
    let _ = self.picks_pictures_later().send(pictures.into_iter().collect());
  }

  pub fn picks_pictures_later(&self) -> oneshot::Sender<Vec<PathBuf>> {
    let (picked, pictures) = oneshot::channel();
    lock(&self.outside.pictures).push_back(pictures);
    picked
  }

  /// Without a word from lurq, as while a window is minimized.
  pub fn is_in_front(&self, is_in_front: bool) {
    self.outside.is_in_front.store(is_in_front, Ordering::Relaxed);
  }

  pub fn opened_folders(&self) -> Vec<String> {
    lock(&self.outside.opened).clone()
  }

  pub fn came_to_front(&self) -> usize {
    self.outside.fronts.load(Ordering::Relaxed)
  }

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
    self.desk_with(window, self.web.clone())
  }

  pub(super) fn door(&self) -> Door {
    Door {
      here: self.here.clone(),
      elsewhere: self.elsewhere.get().copied(),
    }
  }

  pub fn desk_with(&self, window: WindowHandle, web: Arc<dyn Web>) -> Desk {
    let is_here = self.elsewhere.get().is_none();
    Desk::new(
      Arc::new(self.door()),
      is_here.then(|| Devices::new(Arc::new(self.keeper.clone()), self.clock.clone())),
      self.clock.clone(),
      self.outside.clone(),
      web,
      window,
      self.runtime(),
    )
  }

  pub fn opened_computers(&self) -> Vec<Another> {
    lock(&self.outside.computers).clone()
  }

  pub(super) fn own_web(&self) -> Arc<Played> {
    self.web.clone()
  }

  pub fn web(&self) -> &Played {
    &self.web
  }
}

fn last_asked(here: &Here) -> String {
  let asked = lock(&here.asked);
  let last = asked.iter().skip(asked.len().saturating_sub(12));
  let last = last.map(|ask| {
    let mut ask = format!("{ask:?}");
    if ask.len() > 200 {
      ask.truncate(ask.floor_char_boundary(200));
      ask.push('…');
    }
    format!("\n  {ask}")
  });
  format!("\nThe runner was asked:{}", last.collect::<String>())
}

#[must_use = "it waits only as long as this is kept"]
pub struct Held(Option<Box<dyn FnOnce() + Send>>);

impl Held {
  fn new() -> (Self, watch::Receiver<bool>) {
    let (go, wait) = watch::channel(false);
    let held = Self(Some(Box::new(move || {
      go.send_replace(true);
    })));
    (held, wait)
  }

  pub fn go(self) {}
}

impl Drop for Held {
  fn drop(&mut self) {
    if let Some(go) = self.0.take() {
      go();
    }
  }
}

pub struct System {
  browser: Box<dyn Fn(&str) + Send + Sync>,
  folders: Mutex<VecDeque<PathBuf>>,
  pictures: Mutex<VecDeque<oneshot::Receiver<Vec<PathBuf>>>>,
  is_in_front: AtomicBool,
  fronts: AtomicUsize,
  opened: Mutex<Vec<String>>,
  computers: Mutex<Vec<Another>>,
}

impl System {
  pub fn new(backstage: &Backstage) -> Self {
    Self {
      browser: Box::new(backstage.browser()),
      folders: Mutex::default(),
      pictures: Mutex::default(),
      is_in_front: AtomicBool::new(true),
      fronts: AtomicUsize::new(0),
      opened: Mutex::default(),
      computers: Mutex::default(),
    }
  }

  pub fn picks(&self, folder: impl Into<PathBuf>) {
    lock(&self.folders).push_back(folder.into());
  }
}

impl Outside for System {
  fn show(&self, url: &Url) {
    (self.browser)(url.as_str());
  }

  fn folder(&self, _: &str, _: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
    let folder = lock(&self.folders).pop_front();
    Box::pin(async { folder })
  }

  fn pictures(&self, _: &Words, _: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    let pictures = lock(&self.pictures).pop_front();
    Box::pin(async {
      let Some(pictures) = pictures else { return Vec::new() };
      let picked = pictures.await.unwrap_or_default();
      picked.into_iter().map(DroppedFile::from_path).collect()
    })
  }

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
    (0..2560).contains(&place.x) && (0..1440).contains(&place.y)
  }

  fn is_in_front(&self, _: &WindowHandle) -> bool {
    self.is_in_front.load(Ordering::Relaxed)
  }

  fn to_front(&self, _: &WindowHandle) {
    self.fronts.fetch_add(1, Ordering::Relaxed);
  }

  fn edit_script(&self, file: &str) {
    self.open_folder(file)
  }
  fn open_folder(&self, folder: &str) {
    lock(&self.opened).push(folder.to_owned());
  }

  fn open_computer(&self, another: &Another) {
    lock(&self.computers).push(another.clone());
  }
}

pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
