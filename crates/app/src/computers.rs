use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::devices::Stands;
use simpleharness_link::runner::Runner;
use tokio::task::JoinSet;

use crate::desk::Desk;
use crate::devices::{Another, Following};
use crate::way::{Computer, Way};
use crate::web::Web;

/// The numbers of chats begin anew on each computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatAt {
  pub on: Computer,
  pub chat: ChatId,
}

impl ChatAt {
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
  numbers: Mutex<BTreeMap<String, Computer>>,
  rules: Mutex<Vec<Effect>>,
  following: Mutex<Option<Following>>,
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
          computers.are(&others(&stands), &reaches);
        }
      })
    };
    computers.keeps(comes);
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
      numbers: Mutex::default(),
      rules: Mutex::default(),
      following: Mutex::default(),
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

  pub fn all(&self) -> Vec<Desk> {
    let others = self.0.others.get();
    [&self.0.here].into_iter().chain(&*others).cloned().collect()
  }

  pub fn of(&self, computer: Computer) -> Option<Desk> {
    self.all().into_iter().find(|desk| desk.computer == computer)
  }

  fn of_untracked(&self, computer: Computer) -> Option<Desk> {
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
    self.0.others.set(now.into());
    for desk in gone {
      self.way().goes_without(desk.computer);
      desk.pages.end();
    }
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
