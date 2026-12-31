use std::collections::{BTreeMap, HashMap};
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::phone::{self, Account, Agent, Ask, Chat, Model, News, Now, Project, Reply, With};
use simpleharness_link::runner::RunnerError;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::window::Link;
use simpleharness_ui::signals::{Truth, set};
use tokio::sync::{Notify, watch};

use crate::around::Around;
use crate::live::Live;

const PATIENCE: Duration = Duration::from_secs(30);
/// How long until it is tried again, in seconds. The last one is for all that follow.
const AGAIN: [u64; 5] = [1, 2, 5, 10, 30];

pub type Chats = BTreeMap<ChatId, Arc<Chat>>;

/// One of the person's computers, as this iPhone has it.
#[derive(Clone)]
pub struct Computer(Arc<Inner>);

pub struct Inner {
  pub id: String,
  pub name: Signal<String>,
  pub reached: Signal<Reached>,
  /// Whether its list has come since the app was opened.
  pub is_loaded: Signal<bool>,
  pub projects: Signal<Arc<Vec<Project>>>,
  pub accounts: Signal<Arc<Vec<Account>>>,
  /// What was chosen last, for each agent that was used.
  pub last: Signal<Arc<Vec<With>>>,
  pub chats: Signal<Arc<Chats>>,
  /// By the id of the account, once somebody wants them.
  pub models: Signal<BTreeMap<String, Models>>,
  pub(crate) around: Around,
  stands: Truth<Standing, Reached>,
  link: watch::Sender<Option<Link<phone::Phone>>>,
  lives: Mutex<HashMap<ChatId, Arc<Live>>>,
  open: Mutex<Option<Open>>,
  looks: AtomicU64,
  is_here: watch::Sender<bool>,
  wakes: Notify,
}

#[derive(Clone, Copy)]
struct Open {
  chat: ChatId,
  look: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reached {
  Looking,
  There,
  /// Not known since when if it was never there while the app was open.
  Away {
    since: Option<u64>,
  },
  Refused(Told),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Models {
  Loading,
  There(Arc<Vec<Model>>),
  Refused(Told),
}

/// What the relay says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
  Here,
  Away,
  /// The relay itself is not reached yet.
  Nothing,
}

struct Standing {
  said: Said,
  is_linked: bool,
  refused: Option<Told>,
  away_since: Option<u64>,
}

impl Standing {
  fn reached(&self) -> Reached {
    match (self.said, &self.refused) {
      (Said::Away, _) => Reached::Away { since: self.away_since },
      (Said::Nothing, _) => Reached::Looking,
      (Said::Here, _) if self.is_linked => Reached::There,
      (Said::Here, Some(why)) => Reached::Refused(why.clone()),
      (Said::Here, None) => Reached::Looking,
    }
  }
}

impl PartialEq for Computer {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Deref for Computer {
  type Target = Inner;

  fn deref(&self) -> &Inner {
    &self.0
  }
}

impl Computer {
  pub fn new(around: Around, id: String, name: String) -> Self {
    let reached = Signal::new(Reached::Looking);
    let shown = reached.clone();
    let standing = Standing {
      said: Said::Nothing,
      is_linked: false,
      refused: None,
      away_since: None,
    };
    Self(Arc::new(Inner {
      id,
      name: Signal::new(name),
      reached,
      is_loaded: Signal::new(false),
      projects: Signal::new(Default::default()),
      accounts: Signal::new(Default::default()),
      last: Signal::new(Default::default()),
      chats: Signal::new(Default::default()),
      models: Signal::new(Default::default()),
      around,
      stands: Truth::new(standing, Standing::reached, move |reached| set(&shown, reached)),
      link: watch::Sender::new(None),
      lives: Mutex::default(),
      open: Mutex::default(),
      looks: AtomicU64::new(0),
      is_here: watch::Sender::new(false),
      wakes: Notify::new(),
    }))
  }

  pub fn is_said_to_be(&self, said: Said) {
    let now = self.around.clock.now();
    self.stands.change(|standing| {
      if said == Said::Away && standing.said == Said::Here {
        standing.away_since = Some(now);
      }
      standing.said = said;
    });
    self.is_here.send_if_modified(|is_here| {
      let was = std::mem::replace(is_here, said == Said::Here);
      was != *is_here
    });
  }

  pub fn is_away(&self) -> bool {
    matches!(self.reached.get(), Reached::Away { .. } | Reached::Refused(_))
  }

  pub fn is_there(&self) -> bool {
    self.reached.with(|reached| *reached == Reached::There)
  }

  /// Without waiting for the next attempt.
  pub fn tries_again(&self) {
    self.wakes.notify_one();
  }

  /// Goes on until it is dropped.
  pub async fn keeps_in_touch(self) {
    let mut is_here = self.is_here.subscribe();
    let mut tries = 0;
    loop {
      if is_here.wait_for(|is_here| *is_here).await.is_err() {
        return;
      }
      let ended = tokio::select! {
        _ = is_here.wait_for(|is_here| !*is_here) => None,
        why = self.talks() => Some(why),
      };
      self.link.send_replace(None);
      let was_there = self.stands.change(|standing| {
        standing.refused = match &ended {
          Some(RunnerError::NotStarted { why, .. }) => Some(why.clone()),
          Some(why @ (RunnerError::NewerVersion { .. } | RunnerError::OtherVersion { .. })) => Some(why.told()),
          _ => None,
        };
        std::mem::take(&mut standing.is_linked)
      });
      let Some(why) = ended else {
        tries = 0;
        continue;
      };
      tracing::info!(%why, "a computer is not reached");
      tries = if was_there { 0 } else { tries + 1 };
      let waits = Duration::from_secs(AGAIN[tries.min(AGAIN.len() - 1)]);
      tokio::select! {
        () = self.around.clock.after(waits) => {}
        () = self.wakes.notified() => tries = 0,
        _ = is_here.wait_for(|is_here| !*is_here) => tries = 0,
      }
    }
  }

  async fn talks(&self) -> RunnerError {
    let name = self.name.get_untracked();
    let runner = self.around.reaches.to(&self.id, &name);
    let (link, mut heard) = match Link::<phone::Phone>::open(&*runner).await {
      Ok(opened) => opened,
      Err(error) => return error,
    };
    match link.ask(Ask::Follow).await {
      Ok(Ok(_)) => {}
      Ok(Err(why)) => {
        let why = Told::said(why);
        return RunnerError::NotStarted { name, why };
      }
      Err(error) => return error,
    }
    self.models.set(BTreeMap::new());
    self.link.send_replace(Some(link));
    self.stands.change(|standing| {
      standing.is_linked = true;
      standing.refused = None;
    });
    let open = *self.open();
    if let Some(Open { chat, .. }) = open {
      self.opens(chat);
    }
    loop {
      match heard.next().await {
        Ok(news) => self.hears(news),
        Err(error) => return error,
      }
    }
  }

  fn hears(&self, news: News) {
    match news {
      News::Projects { all } => self.projects.set(Arc::new(all)),
      News::Accounts { all, last } => {
        self.accounts.set(Arc::new(all));
        self.last.set(Arc::new(last));
      }
      News::Chats { all } => {
        let all: Chats = all.into_iter().map(|chat| (chat.id, Arc::new(chat))).collect();
        self
          .around
          .kept
          .has(&self.id, &all.values().map(|chat| (chat.id, chat.changed)).collect());
        for (id, live) in &*self.lives() {
          live.is_now(all.get(id).cloned());
        }
        self.chats.set(Arc::new(all));
        set(&self.is_loaded, true);
        self.looks_at_the_open();
      }
      News::Chat(chat) => {
        let chat = Arc::new(*chat);
        self.changes(|chats| drop(chats.insert(chat.id, chat.clone())));
        if let Some(live) = self.lives().get(&chat.id) {
          live.is_now(Some(chat.clone()));
        }
        self.looks_at_the_open();
      }
      News::Gone { chat } => {
        self.changes(|chats| drop(chats.remove(&chat)));
        if let Some(live) = self.lives().get(&chat) {
          live.is_now(None);
        }
      }
      News::Talk(talked) => {
        if let Some(live) = self.looked_at(talked.look) {
          live.hears(talked);
        }
      }
      News::Stands(stands) => {
        if let Some(live) = self.looked_at(stands.look) {
          live.stands_so(*stands);
        }
      }
      News::Lost { look, why } => {
        if let Some(live) = self.looked_at(look) {
          set(&live.lost, Some(why));
        }
      }
      News::Unknown => {}
    }
  }

  fn changes(&self, how: impl FnOnce(&mut Chats)) {
    let mut chats = self.chats.get_untracked();
    how(Arc::make_mut(&mut chats));
    self.chats.set(chats);
  }

  fn lives(&self) -> MutexGuard<'_, HashMap<ChatId, Arc<Live>>> {
    self.lives.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn open(&self) -> MutexGuard<'_, Option<Open>> {
    self.open.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// What comes for an older look is late.
  fn looked_at(&self, look: u64) -> Option<Arc<Live>> {
    let open = self.open().filter(|open| open.look == look)?;
    Some(self.live(open.chat))
  }

  pub fn live(&self, chat: ChatId) -> Arc<Live> {
    let mut lives = self.lives();
    let live = lives.entry(chat).or_insert_with(|| {
      let known = self.chats.with_untracked(|chats| chats.get(&chat).cloned());
      Arc::new(Live::new(chat, known))
    });
    live.clone()
  }

  fn looks_at_the_open(&self) {
    let Some(Open { chat, .. }) = *self.open() else { return };
    let chat = self.chats.with_untracked(|chats| chats.get(&chat).cloned());
    if let Some(chat) = chat.filter(|chat| chat.now == Now::Done) {
      self.around.kept.looks_at(&self.id, chat.id, chat.changed);
    }
  }

  pub fn opens(&self, chat: ChatId) {
    let look = self.looks.fetch_add(1, Ordering::Relaxed) + 1;
    *self.open() = Some(Open { chat, look });
    self.looks_at_the_open();
    let live = self.live(chat);
    live.looks_again();
    let own = self.clone();
    self.around.spawn(async move {
      // Without a link it is asked again as soon as there is one.
      let Some(link) = own.link.borrow().clone() else { return };
      if let Ok(Err(why)) = link.ask(Ask::Open { chat, look }).await {
        set(&live.lost, Some(why));
      }
    });
  }

  pub fn has_open(&self, chat: ChatId) -> bool {
    self.open().is_some_and(|open| open.chat == chat)
  }

  /// Unless another one was opened meanwhile.
  pub fn closes(&self, chat: ChatId) {
    let closed = self.open().take_if(|open| open.chat == chat);
    if let Some(Open { look, .. }) = closed {
      self.tells(Ask::Close { look });
    }
  }

  pub fn shows_older(&self, chat: ChatId) {
    let open = self.open().filter(|open| open.chat == chat);
    if let Some(Open { look, .. }) = open {
      self.tells(Ask::Older { look });
    }
  }

  /// Nobody waits for what comes of it, and without a link it is not needed.
  fn tells(&self, ask: Ask) {
    let link = self.link.borrow().clone();
    if let Some(link) = link {
      self.around.spawn(async move { drop(link.ask(ask).await) });
    }
  }

  /// Waits a while for a computer that is only just being reached.
  pub async fn ask(&self, ask: Ask) -> Result<Reply, Told> {
    let link = {
      let mut link = self.link.subscribe();
      let is_there = async { link.wait_for(Option::is_some).await.ok().and_then(|link| link.clone()) };
      tokio::select! {
        biased;
        link = is_there => link,
        () = self.is_given_up() => None,
      }
    };
    let link = link.ok_or_else(|| told!("device.offline"))?;
    match link.ask(ask).await {
      Ok(reply) => reply.map_err(Told::said),
      Err(error) => Err(error.told()),
    }
  }

  async fn is_given_up(&self) {
    let is_away = self
      .reached
      .with_untracked(|reached| *reached != Reached::Looking && *reached != Reached::There);
    if !is_away {
      self.around.clock.after(PATIENCE).await;
    }
  }

  /// Once for each account, until the computer is reached anew.
  pub fn wants_models(&self, account: &str) {
    if self.models.with_untracked(|models| models.contains_key(account)) {
      return;
    }
    let (own, account) = (self.clone(), account.to_owned());
    own
      .models
      .update(|all| drop(all.insert(account.clone(), Models::Loading)));
    self.around.spawn(async move {
      let asked = own
        .ask(Ask::Models {
          account: account.clone(),
        })
        .await;
      let models = match asked {
        Ok(Reply::Models { all }) => Models::There(Arc::new(all)),
        Ok(_) => Models::There(Arc::default()),
        Err(why) => Models::Refused(why),
      };
      own.models.update(|all| drop(all.insert(account, models)));
    });
  }

  /// Those that were refused are asked for again.
  pub fn forgets_what_was_refused(&self) {
    let is_refused = |models: &Models| matches!(models, Models::Refused(_));
    if self.models.with_untracked(|all| all.values().any(is_refused)) {
      self.models.update(|all| all.retain(|_, models| !is_refused(models)));
    }
  }

  pub fn account(&self, id: &str) -> Option<Account> {
    self
      .accounts
      .with(|all| all.iter().find(|account| account.id == id).cloned())
  }

  pub fn project(&self, id: &str) -> Option<Project> {
    self
      .projects
      .with(|all| all.iter().find(|project| project.id == id).cloned())
  }

  pub fn agent_named(&self, name: &str) -> Agent {
    let of = |all: &Arc<Vec<Account>>| all.iter().find(|of| of.agent_name == name).map(|of| of.agent);
    self.accounts.with(of).unwrap_or_default()
  }

  /// Whose account it was is not said of a turn that is over.
  pub fn name_of_model(&self, id: &str) -> String {
    let named = self.models.with(|by_account| {
      let mut all = by_account.values().filter_map(|models| match models {
        Models::There(all) => all.iter().find(|model| model.id == id),
        Models::Loading | Models::Refused(_) => None,
      });
      all.next().map(|model| model.name.clone())
    });
    named.unwrap_or_else(|| id.to_owned())
  }
}
