use std::ops::Deref;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::core::{Effect, Memo, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::runner::Runner;
use simpleharness_link::settings::Settings;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::window::Around;
use tokio::runtime::Handle;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use crate::chat::asking;
use crate::crashed::Faults;
use crate::devices::Devices;
use crate::known::{Connection, KeptWith, Known, Mend, SignInTo};
use crate::outside::Outside;
use crate::place::{Dialog, Dialogs, Pane, Place, Places, Side};
use crate::projects;
use crate::settings::choice::Choices;
use crate::side::terminal::Terminals;
use crate::way::Computer;
use crate::web::Web;
use crate::web::pages::Pages;
use crate::web::rules::is_web;

/// The window is not to leave by itself what somebody writes by then.
const WAITS_FOR: u64 = Duration::from_secs(60).as_millis() as u64;

#[derive(Clone)]
pub struct Desk(Arc<Inner>);

pub struct Inner {
  pub computer: Computer,
  /// As the relay names it. `None` for this one.
  pub device: Option<Arc<str>>,
  pub known: Known,
  /// `None` in a window that works with another computer: the devices are those of this one.
  pub devices: Option<Devices>,
  pub places: Places,
  pub side: Side,
  pub dialogs: Dialogs,
  pub choices: Choices,
  pub faults: Faults,
  pub clock: Clock,
  pub keys: Keys,
  pub outside: Arc<dyn Outside>,
  pub pages: Pages,
  pub terminals: Terminals,
  pub window: WindowHandle,
  /// Of the projects in its settings, and the same while anything else in there changes.
  pub folders: Memo<Arc<[String]>>,
  wanted: Signal<Option<Wanted<ChatId>>>,
  runtime: Handle,
  all: All,
  _ticking: Option<AbortOnDropHandle<()>>,
  _rules: Vec<Effect>,
}

type All = Arc<OnceLock<Box<dyn Fn() -> Vec<Desk> + Send + Sync>>>;

struct Parts {
  all: All,
  computer: Computer,
  device: Option<Arc<str>>,
  kept_with: KeptWith,
  runner: Arc<dyn Runner>,
  web: Arc<dyn Web>,
  devices: Option<Devices>,
  places: Places,
  side: Side,
  dialogs: Dialogs,
  keys: Keys,
  choices: Choices,
  faults: Faults,
  clock: Clock,
  outside: Arc<dyn Outside>,
  window: WindowHandle,
  runtime: Handle,
  ticking: Option<AbortOnDropHandle<()>>,
}

impl Deref for Desk {
  type Target = Inner;

  fn deref(&self) -> &Inner {
    &self.0
  }
}

impl PartialEq for Desk {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Desk {
  pub fn new(
    runner: Arc<dyn Runner>,
    devices: Option<Devices>,
    clock: Clock,
    outside: Arc<dyn Outside>,
    web: Arc<dyn Web>,
    window: WindowHandle,
    runtime: Handle,
  ) -> Self {
    let places = Places::new(Place::NewChat { project: None });
    let dialogs = Dialogs::default();
    let ticking = {
      let clock = clock.clone();
      runtime.spawn(async move { clock.tick().await })
    };
    let kept_with = match runner.is_on_this_computer() {
      true => KeptWith::ItsRunner,
      false => KeptWith::Nobody,
    };
    Self::with(Parts {
      all: All::default(),
      computer: Computer::THIS,
      device: None,
      kept_with,
      runner,
      web,
      devices,
      keys: Keys::new(dialogs.clone(), places.way().is_window_in_front().clone()),
      places,
      side: Side::default(),
      dialogs,
      choices: Choices::default(),
      faults: Faults::default(),
      clock,
      outside,
      window,
      runtime,
      ticking: Some(AbortOnDropHandle::new(ticking)),
    })
  }

  /// For another computer in the same window.
  pub(crate) fn beside(&self, computer: Computer, device: &str, runner: Arc<dyn Runner>, web: Arc<dyn Web>) -> Self {
    let own: Arc<OnceLock<Weak<Inner>>> = Arc::default();
    let dialogs = {
      let own = own.clone();
      let provides = move |ctx: &mut Ctx| {
        if let Some(desk) = own.get().and_then(Weak::upgrade) {
          ctx.provide(Self(desk));
        }
      };
      self.dialogs.within(computer.0.into(), provides)
    };
    let desk = Self::with(Parts {
      all: self.all.clone(),
      computer,
      device: Some(device.into()),
      kept_with: KeptWith::RunnerHere {
        here: self.known.clone(),
        computer: device.into(),
      },
      runner,
      web,
      devices: None,
      places: self.places.beside(computer),
      side: self.side.beside(),
      dialogs,
      keys: self.keys.clone(),
      choices: Choices::default(),
      faults: Faults::default(),
      clock: self.clock.clone(),
      outside: self.outside.clone(),
      window: self.window.clone(),
      runtime: self.runtime.clone(),
      ticking: None,
    });
    let _ = own.set(Arc::downgrade(&desk.0));
    desk
  }

  fn with(parts: Parts) -> Self {
    let Parts {
      all,
      computer,
      device,
      kept_with,
      runner,
      web,
      devices,
      places,
      side,
      dialogs,
      keys,
      choices,
      faults,
      clock,
      outside,
      window,
      runtime,
      ticking,
    } = parts;
    let known = Known::new(
      runner,
      clock.clone(),
      outside.clone(),
      places.clone(),
      side.clone(),
      runtime.clone(),
      kept_with,
    );
    known.is_looked_at_in(window.clone());
    let wanted = Signal::new(None);
    let opened = opens_what_is_wanted(known.clone(), places.clone(), wanted.clone());
    let pages = Pages::new(web, &known, (&side, &places), &keys, clock.clone(), runtime.clone());
    let terminals = Terminals::new(
      &known,
      (&side, &places, &dialogs),
      &keys,
      clock.clone(),
      runtime.clone(),
    );
    let folders = {
      let settings = known.settings().clone();
      Memo::new(move || {
        let of = |settings: &Settings| settings.projects.iter().map(|own| own.folder.clone()).collect();
        settings.with(|settings| of(settings))
      })
    };
    let proposed = asking::follows_what_is_proposed(known.clone(), side.clone(), pages.clone());
    Self(Arc::new(Inner {
      all,
      computer,
      device,
      known,
      devices,
      keys,
      places,
      side,
      dialogs,
      choices,
      faults,
      clock,
      outside,
      pages,
      terminals,
      window,
      folders,
      wanted,
      runtime,
      _ticking: ticking,
      _rules: vec![proposed, opened],
    }))
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides the desk")
  }

  pub fn around(&self) -> Around<Dialog> {
    let settings = self.known.settings().clone();
    Around {
      clock: self.clock.clone(),
      keys: self.keys.clone(),
      dialogs: self.dialogs.clone(),
      theme: Memo::new(move || settings.with(|settings| settings.general.theme)),
    }
  }

  pub fn new_chat(&self) {
    projects::new_chat(self);
  }

  /// With those of the other computers in the same window. This computer is the first.
  pub fn all(&self) -> Vec<Self> {
    let all = self.all.get().map(|all| all()).unwrap_or_default();
    if all.is_empty() { vec![self.clone()] } else { all }
  }

  pub(crate) fn stands_among(&self, all: impl Fn() -> Vec<Self> + Send + Sync + 'static) {
    let _ = self.all.set(Box::new(all));
  }

  /// As soon as the runner has told which chats there are. If it is not among them, the window stays as it is.
  pub fn opens(&self, chat: ChatId) {
    self.opens_what_is(self.wants(chat));
  }

  pub(crate) fn opens_what_is(&self, wanted: Wanted<ChatId>) {
    self.wanted.set(Some(wanted));
  }

  pub(crate) fn wants<T>(&self, what: T) -> Wanted<T> {
    let since = self.known.clock().now();
    Wanted { what, since }
  }

  pub fn comes_to_front(&self) {
    self.outside.to_front(&self.window);
  }

  /// A window that is closed waits for it, but not for long.
  pub fn spawn(&self, what: impl Future<Output = ()> + Send + 'static) {
    self.known.spawn(what);
  }

  /// For what does not end by itself: a closing window would wait for it after `spawn`.
  pub(crate) fn runtime(&self) -> &Handle {
    &self.runtime
  }

  pub fn help(&self, account: &str, mend: Mend) {
    match mend {
      Mend::SignIn => self.known.sign_in(SignInTo::Account(account.to_owned())),
      Mend::ReplaceKey | Mend::AddKey => self.dialogs.open(Dialog::Key {
        account: account.to_owned(),
      }),
      Mend::Install => self.instructions(account, false),
    }
  }

  pub fn instructions(&self, account: &str, update: bool) {
    let settings = self.known.settings().get_untracked();
    if let Some(account) = settings.account(account)
      && !matches!(account.agent, simpleharness_link::settings::AgentKind::Api { .. })
    {
      self.dialogs.open(Dialog::Install {
        agent: account.agent.clone(),
        update,
      });
    }
  }

  /// Only web pages: an address can come from a stranger, and other kinds of it start programs.
  pub fn show(&self, url: &Url) {
    show(&*self.outside, url);
  }

  pub fn show_beside(&self, url: &Url) {
    if is_web(url) {
      let chat = self.known.shown().get_untracked();
      self.pages.open(&chat, url);
      self.side.open(Pane::Browser);
    }
  }
}

/// By a press of the person, who does something else if nothing comes of it for long.
#[derive(Clone)]
pub(crate) struct Wanted<T> {
  pub what: T,
  since: u64,
}

impl<T> Wanted<T> {
  pub fn map<U>(self, other: impl FnOnce(T) -> U) -> Wanted<U> {
    Wanted {
      what: other(self.what),
      since: self.since,
    }
  }
}

fn opens_what_is_wanted(known: Known, places: Places, wanted: Signal<Option<Wanted<ChatId>>>) -> Effect {
  Effect::new(move || {
    let is_there = known.connection().with(|connection| *connection == Connection::There);
    let Some(Wanted { what, since }) = wanted.get().filter(|_| is_there) else {
      return;
    };
    wanted.set(None);
    let place = Place::Chat(what);
    let is_still_wanted = known.clock().now().saturating_sub(since) < WAITS_FOR;
    if is_still_wanted && known.has(&place) {
      places.go(place);
    }
  })
}

pub(crate) fn show(outside: &dyn Outside, url: &Url) {
  if matches!(url.scheme(), "http" | "https") {
    outside.show(url);
  } else {
    tracing::warn!("an address that is no web page is not opened");
  }
}
