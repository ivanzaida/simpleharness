pub mod names;

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use simpleharness_link::address::Address;
use simpleharness_link::chat::ChatId;
use simpleharness_link::devices::Stands;
use simpleharness_link::runner::Runner;
use simpleharness_ui::signals::set;
use tokio::task::JoinSet;

use crate::desk::{Desk, Wanted};
use crate::devices::{Another, Following};
use crate::other_version::updates_the_older;
use crate::place::Place;
use crate::projects::all::{Project, of_all};
use crate::way::{Computer, Stop, Way};
use crate::web::Web;

const ROOM_FOR_CHATS: u32 = 40;
/// How often the computers hear that somebody uses this window.
const USED: Duration = Duration::from_secs(20);

/// The numbers of chats begin anew on each computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatAt {
  pub on: Computer,
  pub chat: ChatId,
}

impl ChatAt {
  /// As one number, by which a list tells its rows apart. That of this computer is the chat's own.
  pub fn row(self) -> u64 {
    u64::from(self.on.0) << ROOM_FOR_CHATS | self.chat
  }

  pub fn of_row(row: u64) -> Self {
    Self {
      on: Computer((row >> ROOM_FOR_CHATS) as u32),
      chat: row & ((1 << ROOM_FOR_CHATS) - 1),
    }
  }

  pub fn read(id: &str) -> Option<Self> {
    let (on, chat) = id.split_once('-').unwrap_or(("0", id));
    Some(Self {
      on: Computer(on.parse().ok()?),
      chat: chat.parse().ok()?,
    })
  }

  pub fn of(stop: &Stop) -> Option<Self> {
    match stop.place {
      Place::Chat(chat) => Some(Self { on: stop.at, chat }),
      _ => None,
    }
  }

  pub fn place(self) -> Stop {
    Stop {
      at: self.on,
      place: Place::Chat(self.chat),
    }
  }

  pub fn id(self) -> String {
    match self.on {
      Computer::THIS => self.chat.to_string(),
      Computer(on) => format!("{on}-{}", self.chat),
    }
  }
}

pub trait Reaches: Send + Sync {
  fn reach(&self, another: &Another) -> (Arc<dyn Runner>, Arc<dyn Web>);
}

/// All that one window works with. This computer is always among them, and the others come and go with the relay.
#[derive(Clone)]
pub struct Computers(Arc<Inner>);

struct Inner {
  here: Desk,
  others: Signal<Arc<[Desk]>>,
  front: Signal<Desk>,
  projects: Signal<Arc<[Project]>>,
  numbers: Mutex<BTreeMap<String, Computer>>,
  rules: Mutex<Vec<Effect>>,
  following: Mutex<Option<Following>>,
  used: Mutex<Option<Instant>>,
  was_removed: Signal<bool>,
  /// Of a computer that is not in the list yet.
  wanted: Signal<Option<Wanted<Address>>>,
}

impl PartialEq for Computers {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl From<Desk> for Computers {
  fn from(here: Desk) -> Self {
    Self::new(here)
  }
}

impl Computers {
  /// `has_a_relay` as the window begins. Without one nothing asks for other computers until the person has connected this one.
  pub fn with_others(here: Desk, has_a_relay: bool, reaches: impl Reaches + 'static) -> Self {
    let computers = Self::from(here);
    if has_a_relay {
      computers.follows();
    }
    let comes = {
      let computers = Arc::downgrade(&computers.0);
      let has_forgotten = AtomicBool::new(false);
      Effect::new(move || {
        let Some(computers) = computers.upgrade().map(Self) else {
          return;
        };
        let stands = computers
          .0
          .here
          .devices
          .as_ref()
          .and_then(|devices| devices.stands().get());
        if let Some(stands) = stands {
          if stands.relay.is_some() {
            computers.follows();
          }
          let is_elsewhere = computers.way().front().get_untracked() != Computer::THIS;
          computers.are(&others(&stands), &reaches);
          if is_elsewhere && stands.removed_from.is_some() {
            set(&computers.0.was_removed, true);
          }
          if stands.relay.is_some() {
            set(&computers.0.was_removed, false);
          }
          for desk in &*computers.0.others.get_untracked() {
            desk.known.is_used_from(&stands.name);
          }
          let is_alone = stands.relay.is_none();
          if is_alone && !has_forgotten.load(Ordering::Relaxed) {
            computers.here().known.forgets_others();
          }
          has_forgotten.store(is_alone, Ordering::Relaxed);
        }
      })
    };
    computers.keeps(comes);
    let others = Arc::downgrade(&computers.0);
    let others = move || {
      others
        .upgrade()
        .map_or_else(Vec::new, |computers| computers.others.get().to_vec())
    };
    if let Some(updates) = updates_the_older(&computers.0.here, others) {
      computers.keeps(updates);
    }
    computers
  }

  fn follows(&self) {
    let here = &self.0.here;
    let mut following = self.0.following.lock().unwrap_or_else(PoisonError::into_inner);
    if following.is_none() {
      *following = here.devices.as_ref().map(|devices| devices.follow(here.runtime()));
    }
  }

  fn new(here: Desk) -> Self {
    let computers = Self(Arc::new(Inner {
      others: Signal::new(Arc::default()),
      front: Signal::new(here.clone()),
      projects: Signal::new(Arc::default()),
      numbers: Mutex::default(),
      rules: Mutex::default(),
      following: Mutex::default(),
      used: Mutex::default(),
      was_removed: Signal::new(false),
      wanted: Signal::new(None),
      here,
    }));
    let turns = {
      let (computers, way) = (Arc::downgrade(&computers.0), computers.way().clone());
      Effect::new(move || {
        let front = way.front().get();
        if let Some(computers) = computers.upgrade().map(Self)
          && let Some(desk) = computers.of_untracked(front)
          && computers.0.front.with_untracked(|before| *before != desk)
        {
          computers.0.front.set(desk);
        }
      })
    };
    computers.keeps(turns);
    let all = Arc::downgrade(&computers.0);
    computers.here().stands_among(move || {
      all
        .upgrade()
        .map(Self)
        .map_or_else(Vec::new, |computers| computers.all())
    });
    // No memo: that would follow only the computers that were there at first.
    let projects = {
      let computers = Arc::downgrade(&computers.0);
      Effect::new(move || {
        if let Some(computers) = computers.upgrade().map(Self) {
          set(&computers.0.projects, of_all(&computers.all()).into());
        }
      })
    };
    computers.keeps(projects);
    let opens = {
      let computers = Arc::downgrade(&computers.0);
      Effect::new(move || {
        let Some(computers) = computers.upgrade().map(Self) else {
          return;
        };
        let (others, wanted) = (computers.0.others.get(), computers.0.wanted.get());
        let device = wanted.as_ref().and_then(|wanted| wanted.what.computer());
        let desk = others.iter().find(|desk| desk.device.as_deref() == device);
        if let Some((desk, wanted)) = desk.zip(wanted.clone()) {
          computers.0.wanted.set(None);
          desk.opens_what_is(wanted.map(|chat| chat.chat()));
        }
      })
    };
    computers.keeps(opens);
    let goes_on = {
      let computers = Arc::downgrade(&computers.0);
      Effect::new(move || {
        let Some(computers) = computers.upgrade().map(Self) else {
          return;
        };
        let places = &computers.here().places;
        let _ = (places.now().get(), places.asks().get(), places.message_box().get());
        set(&computers.0.was_removed, false);
      })
    };
    computers.keeps(goes_on);
    computers
  }

  fn keeps(&self, rule: Effect) {
    self.0.rules.lock().unwrap_or_else(PoisonError::into_inner).push(rule);
  }

  pub fn of_window(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides the computers")
  }

  /// By another device, while the window showed something of one. Until the person goes anywhere.
  pub fn was_removed(&self) -> &Signal<bool> {
    &self.0.was_removed
  }

  pub fn here(&self) -> &Desk {
    &self.0.here
  }

  pub fn way(&self) -> &Way {
    self.0.here.places.way()
  }

  pub fn others(&self) -> &Signal<Arc<[Desk]>> {
    &self.0.others
  }

  /// Of which the window shows a page.
  pub fn front(&self) -> &Signal<Desk> {
    &self.0.front
  }

  /// Of all computers, each once.
  pub fn projects(&self) -> &Signal<Arc<[Project]>> {
    &self.0.projects
  }

  pub fn all(&self) -> Vec<Desk> {
    let others = self.0.others.get();
    [&self.0.here].into_iter().chain(&*others).cloned().collect()
  }

  pub fn of(&self, computer: Computer) -> Option<Desk> {
    self.all().into_iter().find(|desk| desk.computer == computer)
  }

  pub fn of_untracked(&self, computer: Computer) -> Option<Desk> {
    let others = self.0.others.get_untracked();
    let mut all = [&self.0.here].into_iter().chain(&*others);
    all.find(|desk| desk.computer == computer).cloned()
  }

  /// Those that are there already stay as they are, with all that is written in them.
  pub fn are(&self, others: &[Another], reaches: &dyn Reaches) {
    let before = self.0.others.get_untracked();
    let mut now = Vec::new();
    for another in others {
      let is_it = |desk: &&Desk| desk.device.as_deref() == Some(&another.id);
      let there = before.iter().find(is_it).cloned();
      now.push(there.unwrap_or_else(|| {
        let (runner, web) = reaches.reach(another);
        self.0.here.beside(self.number(&another.id), &another.id, runner, web)
      }));
    }
    let gone: Vec<Desk> = before.iter().filter(|desk| !now.contains(desk)).cloned().collect();
    if gone.is_empty() && now.len() == before.len() {
      return;
    }
    if !now.is_empty() {
      self.0.here.known.is_one_of_several();
    }
    self.0.others.set(now.into());
    for desk in gone {
      self.way().goes_without(desk.computer);
      desk.pages.end();
      desk.known.is_forgotten();
    }
  }

  pub fn opens(&self, chat: Address) {
    match chat.computer() {
      None => self.0.here.opens(chat.chat()),
      Some(_) => self.0.wanted.set(Some(self.0.here.wants(chat))),
    }
  }

  /// By the person, just now. Notices come where this was so last.
  pub fn is_used(&self) {
    let others = self.0.others.get_untracked();
    let mut used = self.0.used.lock().unwrap_or_else(PoisonError::into_inner);
    if others.is_empty() || used.is_some_and(|used| used.elapsed() < USED) {
      return;
    }
    *used = Some(Instant::now());
    drop(used);
    [&self.0.here]
      .into_iter()
      .chain(&*others)
      .for_each(|desk| desk.known.is_used());
  }

  fn number(&self, device: &str) -> Computer {
    let mut numbers = self.0.numbers.lock().unwrap_or_else(PoisonError::into_inner);
    let next = Computer(numbers.len() as u32 + 1);
    *numbers.entry(device.to_owned()).or_insert(next)
  }

  pub async fn leave(&self) {
    let mut leaving = JoinSet::new();
    for desk in self.all() {
      leaving.spawn(async move { desk.known.leave().await });
    }
    leaving.join_all().await;
  }
}

fn others(stands: &Stands) -> Vec<Another> {
  let computers = stands.devices.iter().filter(|_| stands.relay.is_some());
  let computers = computers.filter(|device| device.is_known && !device.is_phone && !device.name.is_empty());
  let computers = computers.map(|device| Another {
    id: device.id.clone(),
    name: device.name.clone(),
  });
  computers.collect()
}

pub struct OnDesk<C>(PhantomData<fn() -> C>);

#[derive(Clone)]
pub struct OnDeskProps<P> {
  pub desk: Desk,
  pub props: P,
}

impl<P: PartialEq> PartialEq for OnDeskProps<P> {
  fn eq(&self, other: &Self) -> bool {
    self.desk == other.desk && self.props == other.props
  }
}

/// Everything in `C` finds this desk instead of the one of this computer. Its key has to hold the computer, for the desk
/// stays what it was at first.
impl<C: Component<Props: Clone + Sync>> Component for OnDesk<C> {
  type Props = OnDeskProps<C::Props>;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = ctx.props::<Self::Props>().desk.clone();
    ctx.provide(desk);
    Self(PhantomData)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<Self::Props>().props.clone();
    ctx.mount::<C>(props)
  }
}

pub fn key_on(desk: &Desk, key: &str) -> String {
  match desk.computer {
    Computer::THIS => key.to_owned(),
    Computer(on) => format!("{key}-on-{on}"),
  }
}

pub fn mount_on<C: Component<Props: Clone + Sync>>(ctx: &mut Ctx, key: &str, desk: &Desk, props: C::Props) -> Element {
  mount_on_offstage::<C>(ctx, key, desk, props, true)
}

pub fn mount_on_offstage<C: Component<Props: Clone + Sync>>(
  ctx: &mut Ctx,
  key: &str,
  desk: &Desk,
  props: C::Props,
  is_shown: bool,
) -> Element {
  let desk = desk.clone();
  ctx.mount_keyed_offstage::<OnDesk<C>>(&key_on(&desk, key), OnDeskProps { desk, props }, is_shown)
}
