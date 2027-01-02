use std::collections::{BTreeMap, HashMap, VecDeque};
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::future::{BoxFuture, join_all};
use simpleharness::known::SignInTo;
use simpleharness_link::agent::{AccountUsage, Limit};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{ChatId, Entry, Next, Suggestion, Waiting};
use simpleharness_link::crash::Crash;
use simpleharness_link::goal::Goal;
use simpleharness_link::later::Planned;
use simpleharness_link::mail::{HeldFile, NotRead};
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply, Shown};
use simpleharness_link::project::Origin;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, serve_one};
use simpleharness_link::server::{ServerState, ServerStatus};
use simpleharness_link::settings::{Change, Settings};
use simpleharness_link::storage::Storage;
use simpleharness_link::task::Task;
use simpleharness_link::terminal::Wish;
use simpleharness_link::told::Told;
use simpleharness_link::update::Update;
use simpleharness_link::woken::Untold;
use simpleharness_link::worktree::Worktree;
use simpleharness_ui::clock::Clock;
use tokio::sync::{Notify, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, oneshot, watch};
use tokio::task::{AbortHandle, yield_now};
use url::Url;

use super::conversation::Conversation;
use super::stage::{Reach, SIGN_IN_PAGE, lock};
use super::terminals::Terminals;
use super::world::{Answer, World, refused};

const GONE: &str = "The runner is gone.";

const LARGEST_NEWS: usize = 1024 * 1024;

pub(super) type Which = Arc<dyn Fn(&Ask) -> bool + Send + Sync>;
pub(super) type Laid = Arc<dyn Fn(&Ask) -> Option<Answer> + Send + Sync>;

pub(super) enum Rule {
  Answer(Laid),
  Hold(Which, watch::Receiver<bool>),
  HoldReply(Which, watch::Receiver<bool>),
  Break(Which, Breaks),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Breaks {
  First,
  OnceDone,
}

pub(super) struct Here {
  inside: Mutex<Inside>,
  pub asked: Mutex<Vec<Ask>>,
  pub rules: Mutex<Vec<Rule>>,
  pub reach: watch::Sender<Reach>,
  pub silent: watch::Sender<usize>,
  changed: Notify,
  news: Notify,
  clock: Clock,
}

pub(super) struct Inside {
  pub world: World,
  life: u64,
  serving: Vec<AbortHandle>,
  holders: Vec<Window<Messages>>,
  follow: Vec<Window<Messages>>,
  looks: Vec<Look>,
  closed: Vec<Look>,
  queue: Queue,
  sign_ins: HashMap<SignInTo, oneshot::Sender<Answer>>,
  places: HashMap<ChatId, Place>,
}

#[derive(Default)]
struct Place {
  door: Arc<RwLock<()>>,
  stops: u64,
}

#[derive(Clone)]
struct Look {
  window: Window<Messages>,
  chat: ChatId,
  number: u64,
}

impl Look {
  fn is_of(&self, window: &Window<Messages>, chat: ChatId) -> bool {
    self.chat == chat && self.window.is(window)
  }

  fn is(&self, other: &Self) -> bool {
    self.number == other.number && self.is_of(&other.window, other.chat)
  }
}

enum To {
  Window(Window<Messages>),
  Look(Look),
}

enum Item {
  News(To, Box<News>),
  Answer(oneshot::Sender<()>),
}

#[derive(Default)]
struct Queue {
  news: VecDeque<(u64, Item)>,
  last: u64,
}

impl Queue {
  fn add(&mut self, item: Item) {
    self.last += 1;
    self.news.push_back((self.last, item));
  }

  fn put(&mut self, to: To, news: News) {
    self.add(Item::News(to, news.into()));
  }

  fn put_answer(&mut self) -> oneshot::Receiver<()> {
    let (told, wait) = oneshot::channel();
    self.add(Item::Answer(told));
    wait
  }

  fn put_for_all(&mut self, windows: &[Window<Messages>], news: &News) {
    for window in windows {
      self.put(To::Window(window.clone()), news.clone());
    }
  }

  fn put_for_look(&mut self, look: &Look, chat: &Conversation, known: Option<&Known>, after: u64) {
    let (id, number) = (look.chat, look.number);
    if known.is_none_or(|known| known.tasks != chat.tasks) {
      let tasks = chat.tasks.clone();
      let news = News::Tasks {
        chat: id,
        look: number,
        tasks,
      };
      self.put(To::Look(look.clone()), news);
    }
    if known.is_none_or(|known| known.files != chat.files) {
      let files = chat.files.clone();
      let news = News::Changes {
        chat: id,
        look: number,
        files,
      };
      self.put(To::Look(look.clone()), news);
    }
    let point = chat.point(after);
    let back = (point != after).then_some(Next::Back(point));
    let mut entries = pieces(chat.since(point));
    let (waiting, planned) = (chat.waiting(), chat.planned());
    // The real runner tells it in one piece with the messages that an agent has got.
    let waiting = known
      .is_none_or(|known| {
        let told = (&known.waiting, &known.untold, &known.planned);
        let is_same = (&known.goal, &known.suggestion) == (&chat.goal, &chat.suggestion);
        told != (&waiting, &chat.untold, &planned) || !is_same || known.entered != chat.entered.len()
      })
      .then(|| Next::Waiting {
        more: false,
        entered: chat
          .entered
          .iter()
          .copied()
          .filter(|(_, entry)| known.is_none() || *entry > point)
          .collect(),
        takes_messages: true,
        entries: entries.pop().unwrap_or_default(),
        waiting,
        untold: chat.untold.clone(),
        planned,
        goal: chat.goal.clone().map(Box::new),
        suggestion: chat.suggestion.clone(),
      });
    let entries = entries.into_iter().map(Next::Entries);
    for next in back.into_iter().chain(entries).chain(waiting) {
      let news = News::Next {
        chat: id,
        look: number,
        next,
      };
      self.put(To::Look(look.clone()), news);
    }
  }
}

fn pieces(entries: Vec<Entry>) -> Vec<Vec<Entry>> {
  let mut pieces: Vec<Vec<Entry>> = Vec::new();
  let mut size = LARGEST_NEWS;
  for entry in entries {
    if size >= LARGEST_NEWS {
      pieces.push(Vec::new());
      size = 0;
    }
    size += serde_json::to_string(&entry).map_or(0, |json| json.len());
    pieces.last_mut().expect("the first one has made it").push(entry);
  }
  pieces
}

struct Before {
  settings: Settings,
  servers: Vec<ServerStatus>,
  held: Vec<HeldFile>,
  not_read: Vec<NotRead>,
  origins: BTreeMap<String, Option<Origin>>,
  trees: Vec<Worktree>,
  limits: Vec<Limit>,
  usage: Vec<AccountUsage>,
  update: Update,
  storage: Option<Storage>,
  crash: Option<Box<Crash>>,
  terminals: Terminals,
  chats: BTreeMap<ChatId, Known>,
}

struct Known {
  shown: Shown,
  last: u64,
  tasks: Vec<Task>,
  files: Vec<Edited>,
  waiting: Vec<Waiting>,
  untold: Vec<Untold>,
  planned: Vec<Planned>,
  entered: usize,
  goal: Option<Goal>,
  suggestion: Option<Suggestion>,
}

fn trees(world: &World) -> Vec<Worktree> {
  world.trees.iter().map(|tree| tree.worktree.clone()).collect()
}

impl Before {
  fn of(world: &World) -> Self {
    let known = |chat: &Conversation| Known {
      shown: chat.shown(),
      last: chat.last(),
      tasks: chat.tasks.clone(),
      files: chat.files.clone(),
      waiting: chat.waiting(),
      untold: chat.untold.clone(),
      planned: chat.planned(),
      entered: chat.entered.len(),
      goal: chat.goal.clone(),
      suggestion: chat.suggestion.clone(),
    };
    Self {
      settings: world.settings.clone(),
      servers: world.servers.clone(),
      held: world.held.clone(),
      not_read: world.not_read.clone(),
      origins: world.origins.clone(),
      trees: trees(world),
      limits: world.limits.clone(),
      usage: world.usage.clone(),
      update: world.update.clone(),
      storage: world.storage.clone(),
      crash: world.crash.clone(),
      terminals: world.terminals.clone(),
      chats: world.chats.iter().map(|chat| (chat.listed.id, known(chat))).collect(),
    }
  }
}

fn is_same_row(before: &Shown, now: &Shown) -> bool {
  // The real runner does not tell that a chat has only another time.
  let mut before = before.clone();
  before.chat.changed = now.chat.changed;
  before == *now
}

impl Inside {
  pub fn change<T>(&mut self, change: impl FnOnce(&mut World) -> T) -> T {
    let (changed, before) = self.changes(change);
    self.tell_the_list(&before);
    changed
  }

  fn change_and_answer<T>(&mut self, change: impl FnOnce(&mut World) -> T) -> (T, oneshot::Receiver<()>) {
    let (changed, before) = self.changes(change);
    let told = self.queue.put_answer();
    self.tell_the_list(&before);
    (changed, told)
  }

  fn changes<T>(&mut self, change: impl FnOnce(&mut World) -> T) -> (T, Before) {
    self.world.remembers_the_numbers();
    let before = Before::of(&self.world);
    let changed = change(&mut self.world);
    self.tell_what_is_new(&before);
    (changed, before)
  }

  fn tell_what_is_new(&mut self, before: &Before) {
    let Self {
      world,
      follow,
      looks,
      queue,
      ..
    } = self;
    if world.settings != before.settings {
      queue.put_for_all(follow, &News::Settings(world.settings.clone()));
    }
    if world.servers != before.servers {
      queue.put_for_all(follow, &News::Servers(world.servers.clone()));
    }
    if world.held != before.held {
      queue.put_for_all(follow, &News::Held(world.held.clone()));
    }
    if world.not_read != before.not_read {
      queue.put_for_all(follow, &News::NotRead(world.not_read.clone()));
    }
    if world.origins != before.origins {
      queue.put_for_all(follow, &News::Origins(world.origins.clone()));
    }
    if trees(world) != before.trees {
      queue.put_for_all(follow, &News::WorktreesChanged);
    }
    if world.limits != before.limits {
      queue.put_for_all(follow, &News::Limits(world.limits.clone()));
    }
    if world.usage != before.usage {
      queue.put_for_all(follow, &News::Usage(world.usage.clone()));
    }
    if world.update != before.update {
      queue.put_for_all(follow, &News::Update(world.update.clone()));
    }
    if let Some(storage) = &world.storage
      && world.storage != before.storage
    {
      queue.put_for_all(follow, &News::Storage(storage.clone()));
    }
    if world.crash != before.crash {
      queue.put_for_all(follow, &News::Crash(world.crash.clone()));
    }
    for news in world.terminals.since(&before.terminals) {
      queue.put_for_all(follow, &news);
    }
    for chat in &world.chats {
      let known = before.chats.get(&chat.listed.id);
      let last = known.map_or(0, |known| known.last);
      for look in looks.iter().filter(|look| look.chat == chat.listed.id) {
        queue.put_for_look(look, chat, known, last);
      }
    }
  }

  fn tell_the_list(&mut self, before: &Before) {
    let Self {
      world,
      follow,
      looks,
      queue,
      ..
    } = self;
    for chat in &world.chats {
      let known = before.chats.get(&chat.listed.id);
      let shown = chat.shown();
      let mut told = known.map(|known| known.shown.clone());
      if let Some(told) = &mut told
        && (told.chat.now, told.chat.ended) != (shown.chat.now, shown.chat.ended)
      {
        // The real runner tells this at once, and the rest when it is saved.
        (told.chat.now, told.chat.ended) = (shown.chat.now, shown.chat.ended);
        queue.put_for_all(follow, &News::Chat(told.clone()));
      }
      let is_other = told.is_none_or(|told| !is_same_row(&told, &shown));
      if is_other || chat.tells_the_list(known.map_or(0, |known| known.last)) {
        queue.put_for_all(follow, &News::Chat(shown));
      }
    }
    for gone in before.chats.keys().filter(|id| world.chat(**id).is_none()) {
      for look in looks.iter().filter(|look| look.chat == *gone) {
        let news = News::Lost {
          chat: *gone,
          look: look.number,
          why: Told::said("This chat is no longer there."),
        };
        queue.put(To::Look(look.clone()), news);
      }
      queue.put_for_all(follow, &News::Gone(*gone));
    }
  }

  pub fn tell_all(&mut self, news: &News) {
    self.queue.put_for_all(&self.follow, news);
  }

  fn follows(&mut self, window: &Window<Messages>) {
    self.follow.retain(|other| !other.is(window));
    self.follow.push(window.clone());
    let world = &self.world;
    if let Some(storage) = &world.storage {
      self
        .queue
        .put(To::Window(window.clone()), News::Storage(storage.clone()));
    }
    let terminals = world.terminals.all();
    for news in terminals.into_iter().chain([
      News::Settings(world.settings.clone()),
      News::Servers(world.servers.clone()),
      News::Held(world.held.clone()),
      News::NotRead(world.not_read.clone()),
      News::Origins(world.origins.clone()),
      News::Limits(world.limits.clone()),
      News::Usage(world.usage.clone()),
      News::Update(world.update.clone()),
      News::Crash(world.crash.clone()),
      News::Chats(world.chats.iter().map(Conversation::shown).collect()),
    ]) {
      self.queue.put(To::Window(window.clone()), news);
    }
  }

  fn opens(&mut self, window: &Window<Messages>, id: ChatId, after: u64, number: u64) -> Answer {
    let last = self.world.chat_mut(id)?.last();
    // Asks can overtake each other, also an `Open` the `Close` that ends it: what the window wants has the highest number.
    let is_over = |other: &Look| other.is_of(window, id) && other.number >= number;
    if self.looks.iter().any(is_over) || self.closed.iter().any(is_over) {
      return Ok(Reply::Opened(last));
    }
    self.looks.retain(|look| !look.is_of(window, id));
    self.closed.retain(|look| !look.is_of(window, id));
    let look = Look {
      window: window.clone(),
      chat: id,
      number,
    };
    let chat = self.world.chat(id).expect("it was there just now");
    self.queue.put_for_look(&look, chat, None, after);
    self.looks.push(look);
    Ok(Reply::Opened(last))
  }

  fn closes(&mut self, window: &Window<Messages>, id: ChatId, to: u64) {
    if self.looks.iter().any(|look| look.is_of(window, id) && look.number > to) {
      return;
    }
    self.looks.retain(|look| !look.is_of(window, id));
    match self.closed.iter_mut().find(|look| look.is_of(window, id)) {
      Some(closed) => closed.number = closed.number.max(to),
      None => self.closed.push(Look {
        window: window.clone(),
        chat: id,
        number: to,
      }),
    }
  }

  fn holds_planned(&mut self, window: &Window<Messages>, chat: ChatId, planned: u64) -> Answer {
    let known = self.holders.iter().position(|other| other.is(window));
    let number = known.unwrap_or_else(|| {
      self.holders.push(window.clone());
      self.holders.len() - 1
    });
    self.change(|world| Ok(Reply::TookOut(world.chat_mut(chat)?.holds_planned(planned, number))))
  }

  fn tell(&mut self, to: &To, news: &News) {
    let window = match to {
      To::Window(window) => window,
      To::Look(look) if self.looks.iter().any(|open| open.is(look)) => &look.window,
      To::Look(_) => return,
    };
    if window.tell(news).is_err() {
      let stays = |look: &Look| !look.window.is(window);
      self.follow.retain(|other| !other.is(window));
      self.looks.retain(stays);
      self.closed.retain(stays);
    } else if let (To::Look(look), News::Lost { .. }) = (to, news) {
      self.looks.retain(|open| !open.is(look));
    }
  }

  fn gives_up(&mut self, which: impl Fn(&Conversation) -> bool) -> Vec<Arc<RwLock<()>>> {
    let own = self.world.chats.iter().filter(|chat| which(chat));
    let doors = own.map(|chat| {
      let place = self.places.entry(chat.listed.id).or_default();
      place.stops += 1;
      place.door.clone()
    });
    doors.collect()
  }

  fn stops_of(&self, chat: ChatId) -> u64 {
    self.places.get(&chat).map_or(0, |place| place.stops)
  }

  pub fn waiting(&mut self, to: &SignInTo) -> oneshot::Sender<Answer> {
    let waiting = self.sign_ins.remove(to).filter(|waiting| !waiting.is_closed());
    waiting.unwrap_or_else(|| panic!("nobody signs in to {to:?}"))
  }

  fn leave_all(&mut self) {
    for serving in self.serving.drain(..) {
      serving.abort();
    }
    self.follow.clear();
    self.looks.clear();
    self.closed.clear();
    self.queue.news.clear();
  }
}

async fn others_first() {
  // The runtime has one thread, so after a yield all others have done what they can. An answer is through then, unless it
  // waits behind hundreds of others: a task stops now and then by itself, and goes on after the next yield.
  for _ in 0..32 {
    yield_now().await;
  }
}

impl Here {
  pub fn new(world: World, clock: Clock) -> Self {
    Self {
      inside: Mutex::new(Inside {
        world,
        life: 0,
        serving: Vec::new(),
        holders: Vec::new(),
        follow: Vec::new(),
        looks: Vec::new(),
        closed: Vec::new(),
        queue: Queue::default(),
        sign_ins: HashMap::new(),
        places: HashMap::new(),
      }),
      asked: Mutex::default(),
      rules: Mutex::default(),
      reach: watch::Sender::new(Reach::Works),
      silent: watch::Sender::new(0),
      changed: Notify::new(),
      news: Notify::new(),
      clock,
    }
  }

  pub fn inside(&self) -> MutexGuard<'_, Inside> {
    lock(&self.inside)
  }

  pub fn acts<T>(&self, does: impl FnOnce(&mut Inside) -> T) -> T {
    let mut inside = self.inside();
    let done = does(&mut inside);
    drop(inside);
    self.changed.notify_waiters();
    self.news.notify_one();
    done
  }

  fn does<T>(&self, life: u64, does: impl FnOnce(&mut Inside) -> T) -> Result<T, Refusal> {
    self.acts(|inside| match inside.life == life {
      true => Ok(does(inside)),
      false => refused(GONE),
    })
  }

  async fn finds<T>(&self, life: u64, look: impl Fn(&Inside) -> Option<T>) -> Result<T, Refusal> {
    loop {
      let mut changed = pin!(self.changed.notified());
      changed.as_mut().enable();
      {
        let inside = self.inside();
        if inside.life != life {
          return refused(GONE);
        }
        if let Some(found) = look(&inside) {
          return Ok(found);
        }
      }
      changed.await;
    }
  }

  pub async fn tells(self: Arc<Self>) {
    let mut silent = self.silent.subscribe();
    loop {
      self.news.notified().await;
      while let Some(last) = self.last_untold() {
        // The real runner promises no order between an answer and its news. Here the answer is first, so a window that counts
        // on the news fails. What comes in meanwhile waits for the next round, for its answer may just have been given.
        others_first().await;
        loop {
          let _ = silent.wait_for(|by| *by == 0).await;
          let next = self.inside().queue.news.pop_front_if(|(number, _)| *number <= last);
          match next {
            Some((_, Item::News(to, news))) => self.inside().tell(&to, &news),
            Some((_, Item::Answer(asker))) => {
              others_first().await;
              let _ = asker.send(());
              others_first().await;
            }
            None => break,
          }
        }
      }
    }
  }

  fn last_untold(&self) -> Option<u64> {
    self.inside().queue.news.back().map(|(number, ..)| *number)
  }

  async fn is_told(&self, told: oneshot::Receiver<()>) {
    let mut silent = self.silent.subscribe();
    tokio::select! {
      _ = told => {}
      _ = silent.wait_for(|by| *by > 0) => {}
    }
  }

  pub fn crash(&self, loses: impl FnOnce(&mut World)) {
    let now = self.clock.now();
    self.acts(|inside| {
      inside.life += 1;
      inside.leave_all();
      inside.sign_ins.clear();
      inside.places.clear();
      inside.world.remembers_the_numbers();
      loses(&mut inside.world);
      inside.world.breaks_off(now);
    });
  }

  pub fn cut(&self) {
    self.acts(Inside::leave_all);
  }

  fn laid(&self) -> Vec<Laid> {
    let rules = lock(&self.rules);
    let laid = rules.iter().rev().filter_map(|rule| match rule {
      Rule::Answer(laid) => Some(laid.clone()),
      Rule::Hold(..) | Rule::HoldReply(..) | Rule::Break(..) => None,
    });
    laid.collect()
  }

  fn breaks(&self, ask: &Ask) -> Option<Breaks> {
    lock(&self.rules).iter().find_map(|rule| match rule {
      Rule::Break(which, when) if which(ask) => Some(*when),
      _ => None,
    })
  }

  /// What begins in a chat keeps its place at the door with this, and whoever stops the chat waits for it.
  async fn is_held(
    &self,
    life: u64,
    ask: &Ask,
    holds: Vec<watch::Receiver<bool>>,
  ) -> Result<Option<OwnedRwLockReadGuard<()>>, Refusal> {
    let gone = async {
      for mut hold in holds {
        let _ = hold.wait_for(|gone| *gone).await;
      }
    };
    let (chat, has_pictures) = match ask {
      Ask::Steer { chat, message, .. } | Ask::Say { chat, message, .. } | Ask::SayInstead { chat, message, .. } => {
        (*chat, !message.images.is_empty())
      }
      Ask::TryAgain { chat, .. } => (*chat, false),
      _ => {
        gone.await;
        return Ok(None);
      }
    };
    let (door, before) = {
      let mut inside = self.inside();
      let place = inside.places.entry(chat).or_default();
      (place.door.clone(), place.stops)
    };
    let begins = door.read_owned().await;
    let stopped = self.finds(life, |inside| (inside.stops_of(chat) != before).then_some(()));
    tokio::select! {
      biased;
      stopped = stopped => {
        stopped?;
        // The real runner hears it only while it looks at the pictures. Without any, the message is stopped in the chat.
        if has_pictures {
          return refused("The message was stopped before it was in the chat. Send it again if you want an answer.");
        }
      }
      () = gone => {}
    }
    Ok(Some(begins))
  }

  /// First, what is at these doors begins or gives up. Nothing else begins there until the guards are dropped.
  async fn lets_nobody_begin(
    &self,
    life: u64,
    which: impl Fn(&Conversation) -> bool,
  ) -> Result<Vec<OwnedRwLockWriteGuard<()>>, Refusal> {
    let doors = self.does(life, |inside| inside.gives_up(which))?;
    Ok(join_all(doors.into_iter().map(RwLock::write_owned)).await)
  }

  async fn answer(&self, life: u64, window: &Window<Messages>, ask: Ask) -> Answer {
    let (mut holds, mut keeps) = (Vec::new(), Vec::new());
    for rule in lock(&self.rules).iter() {
      match rule {
        Rule::Hold(which, wait) if which(&ask) => holds.push(wait.clone()),
        Rule::HoldReply(which, wait) if which(&ask) => keeps.push(wait.clone()),
        Rule::Hold(..) | Rule::HoldReply(..) | Rule::Break(..) | Rule::Answer(_) => {}
      }
    }
    let begins = self.is_held(life, &ask, holds).await?;
    if self.inside().life != life {
      return refused(GONE);
    }
    let answer = match self.laid().iter().find_map(|answer| answer(&ask)) {
      Some(answer) => answer,
      None => self.really(life, window, ask).await,
    };
    drop(begins);
    for mut keep in keeps {
      let _ = keep.wait_for(|gone| *gone).await;
    }
    answer
  }

  async fn really(&self, life: u64, window: &Window<Messages>, ask: Ask) -> Answer {
    let now = self.clock.now();
    match ask {
      Ask::Follow => self.does(life, |inside| inside.follows(window))?,
      Ask::Open { chat, after, look } => return self.does(life, |inside| inside.opens(window, chat, after, look))?,
      Ask::Close { chat, look } => self.does(life, |inside| inside.closes(window, chat, look))?,
      Ask::HoldPlanned { chat, planned } => {
        return self.does(life, |inside| inside.holds_planned(window, chat, planned))?;
      }
      Ask::Output {
        chat,
        task,
        begun,
        from,
      } => {
        let printed = self.finds(life, |inside| inside.world.printed(chat, (task, begun), from));
        return tokio::select! {
          biased;
          () = window.gone() => refused("The window is gone."),
          printed = printed => printed.map(Reply::Output),
        };
      }

      Ask::Terminal {
        chat,
        wish: Wish::Look(look),
      } => {
        let view = self.finds(life, |inside| inside.world.terminals.looks(chat, look));
        return tokio::select! {
          biased;
          () = window.gone() => refused("The window is gone."),
          view = view => view.map(Reply::Terminal),
        };
      }

      Ask::SignIn(account) | Ask::SignInWith(account, _) => {
        return self.sign_in(life, window, SignInTo::Account(account)).await;
      }
      Ask::SignInToServer(server) => return self.sign_in(life, window, SignInTo::Server(server)).await,
      Ask::CancelSignIn(account) => self.ends_sign_in(life, &SignInTo::Account(account)).await?,
      Ask::CancelSignInToServer(server) => self.ends_sign_in(life, &SignInTo::Server(server)).await?,
      Ask::SignOutOfServer(server) => {
        let to = SignInTo::Server(server);
        self.ends_sign_in(life, &to).await?;
        self.does(life, |inside| inside.signs_out(&to))??;
      }

      // The real runner has usually told the settings before it stops the chats. So a message that this refuses comes
      // back to a project that is gone.
      Ask::Change(Change::RemoveProject(project)) => {
        let remove = Change::RemoveProject(project.clone());
        let (removed, told) = self.does(life, |inside| inside.change_and_answer(|world| world.set(remove)))?;
        removed?;
        self.is_told(told).await;
        let is_own = |chat: &Conversation| chat.listed.project == project;
        let _nobody = self.lets_nobody_begin(life, is_own).await?;
        let stop = |world: &mut World| {
          let own = world.chats.iter_mut().filter(|chat| is_own(chat));
          own.for_each(|chat| chat.stops_all(now));
        };
        let ((), told) = self.does(life, |inside| inside.change_and_answer(stop))?;
        self.is_told(told).await;
        return Ok(Reply::Changed(None));
      }
      Ask::Change(change) => {
        let going = match &change {
          Change::RemoveAccount(account) => Some(SignInTo::Account(account.clone())),
          Change::RemoveServer(server) | Change::ChangeServer { server, .. } => Some(SignInTo::Server(server.clone())),
          _ => None,
        };
        if let Some(going) = going {
          self.ends_sign_in(life, &going).await?;
        }
        return self
          .does(life, |inside| inside.change(|world| world.set(change)))?
          .map(Reply::Changed);
      }
      Ask::Delete(id) | Ask::DeleteWithWorktrees { chat: id, .. } => {
        let _nobody = self.lets_nobody_begin(life, |chat| chat.listed.id == id).await?;
        return self.does(life, |inside| {
          let can_go = inside.world.clone().answer(&ask, now);
          can_go?;
          // The real runner tells the end of what runs there first, so these are two changes.
          inside.change(|world| world.chat_mut(id).map(|chat| chat.stops_all(now)))?;
          inside.change(|world| world.answer(&ask, now))
        })?;
      }

      // The real runner answers these when it is saved. By then it has told an open chat, but often not yet the list.
      Ask::Steer { .. }
      | Ask::Say { .. }
      | Ask::SayInstead { .. }
      | Ask::GoBack { .. }
      | Ask::GoBackWithFiles { .. }
      | Ask::TryAgain { .. }
      | Ask::TakeOut { .. }
      | Ask::LetGo { .. }
      | Ask::PutBack { .. }
      | Ask::PutBackChanged { .. }
      | Ask::Stop(_)
      | Ask::StopAll => {
        let _nobody = match &ask {
          Ask::Stop(id) => self.lets_nobody_begin(life, |chat| chat.listed.id == *id).await?,
          Ask::StopAll => self.lets_nobody_begin(life, |_| true).await?,
          _ => Vec::new(),
        };
        let (answer, told) = self.does(life, |inside| inside.change_and_answer(|world| world.answer(&ask, now)))?;
        self.is_told(told).await;
        return answer;
      }
      ask => return self.does(life, |inside| inside.change(|world| world.answer(&ask, now)))?,
    }
    Ok(Reply::Done)
  }

  async fn sign_in(&self, life: u64, window: &Window<Messages>, to: SignInTo) -> Answer {
    self.ends_sign_in(life, &to).await?;
    let (done, wait) = oneshot::channel();
    self.does(life, |inside| {
      inside.world.has_sign_in(&to)?;
      inside.sign_ins.insert(to.clone(), done);
      let usual = || Url::parse(SIGN_IN_PAGE).expect("it is an address");
      let page = inside.world.sign_in_page.clone().unwrap_or_else(usual);
      inside
        .queue
        .put(To::Window(window.clone()), News::SignInAt { page, to });
      Ok(())
    })??;
    tokio::select! {
      biased;
      done = wait => done.unwrap_or_else(|_| refused("The sign-in was cancelled.")),
      () = window.gone() => refused("The window that wanted to sign in is gone."),
    }
  }

  async fn ends_sign_in(&self, life: u64, to: &SignInTo) -> Result<(), Refusal> {
    if self.does(life, |inside| inside.sign_ins.remove(to).is_some())? {
      others_first().await;
    }
    Ok(())
  }
}

impl Inside {
  pub fn signs_in(&mut self, to: &SignInTo) {
    let waiting = self.waiting(to);
    self.change(|world| world.signs(to, true));
    let _ = waiting.send(Ok(Reply::Done));
    if let SignInTo::Server(name) = to
      && self.world.is_on(name)
    {
      self.change(|world| world.connects(name));
    }
  }

  fn signs_out(&mut self, to: &SignInTo) -> Result<(), Refusal> {
    self.world.has_sign_in(to)?;
    self.change(|world| world.signs(to, false));
    if let SignInTo::Server(name) = to
      && self.world.is_on(name)
    {
      self.change(|world| world.server(name, ServerState::NeedsSignIn));
    }
    Ok(())
  }
}

struct Served {
  here: Arc<Here>,
  life: u64,
}

impl Service for Served {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Answer> {
    Box::pin(async move {
      let here = &*self.here;
      if here.inside().life != self.life {
        return refused(GONE);
      }
      lock(&here.asked).push(ask.clone());
      let breaks = here.breaks(&ask);
      let answer = match breaks {
        Some(Breaks::First) => None,
        _ => Some(here.answer(self.life, window, ask).await),
      };
      // This is caught like a panic of the real runner, but a test does not print it.
      let is_broken = || resume_unwind(Box::new("a fault of the runner"));
      answer.filter(|_| breaks.is_none()).unwrap_or_else(is_broken)
    })
  }

  fn is_large(ask: &Ask) -> bool {
    matches!(ask, Ask::File { .. } | Ask::FileChange { .. } | Ask::Picture { .. })
  }

  fn works(&self) -> bool {
    false
  }
}

pub(super) struct Door {
  pub here: Arc<Here>,
  /// The name of the other computer, if the runner is on one.
  pub elsewhere: Option<&'static str>,
}

impl Runner for Door {
  fn works_in(&self, folder: PathBuf) -> BoxFuture<'_, Result<(), Told>> {
    let is_the_one = |reach: &mut Reach| {
      let is_named = matches!(reach, Reach::NoData(why) if why.sentence.contains(&*folder.to_string_lossy()));
      if is_named {
        *reach = Reach::Works;
      }
      is_named
    };
    let found = match self.here.reach.send_if_modified(is_the_one) {
      true => Ok(()),
      false => Err(Told::said("No data here.")),
    };
    Box::pin(async { found })
  }

  fn name(&self) -> &str {
    self.elsewhere.unwrap_or("This PC")
  }

  fn is_on_this_computer(&self) -> bool {
    self.elsewhere.is_none()
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async move {
      let mut reach = self.here.reach.subscribe();
      let how = reach.wait_for(|reach| *reach != Reach::Waits).await;
      let name = self.name().to_owned();
      match how.as_deref() {
        Ok(Reach::Fails(why)) => {
          let why = Told::said(why);
          return Err(RunnerError::NotStarted { name, why });
        }
        Ok(Reach::NoData(why)) => return Err(RunnerError::NoData { why: why.clone() }),
        Ok(Reach::Older(version)) => {
          let version = version.clone();
          return Err(RunnerError::OtherVersion { name, version });
        }
        Ok(Reach::Newer(version)) => {
          let version = version.clone();
          return Err(RunnerError::NewerVersion { name, version });
        }
        _ => {}
      }
      drop(how);
      let (window, runner) = tokio::io::duplex(1 << 16);
      let mut inside = self.here.inside();
      let served = Served {
        here: self.here.clone(),
        life: inside.life,
      };
      let serving = tokio::spawn(serve_one(way(runner), Arc::new(served)));
      inside.serving.retain(|serving| !serving.is_finished());
      inside.serving.push(serving.abort_handle());
      Ok(way(window))
    })
  }
}

pub(super) fn way(end: tokio::io::DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(end);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}
