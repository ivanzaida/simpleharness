use std::ops::Deref;
use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::core::{Effect, Memo, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::runner::Runner;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::window::Around;
use tokio::runtime::Handle;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use crate::chat::asking;
use crate::crashed::Faults;
use crate::devices::Devices;
use crate::known::{Connection, Known, Mend, SignInTo};
use crate::outside::Outside;
use crate::place::{Dialog, Dialogs, Pane, Place, Places, Side};
use crate::settings::choice::Choices;
use crate::web::Web;
use crate::web::pages::Pages;
use crate::web::rules::is_web;

#[derive(Clone)]
pub struct Desk(Arc<Inner>);

pub struct Inner {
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
  pub window: WindowHandle,
  wanted: Signal<Option<ChatId>>,
  runtime: Handle,
  _ticking: AbortOnDropHandle<()>,
  _rules: Vec<Effect>,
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
    let (side, dialogs) = (Side::default(), Dialogs::default());
    let known = Known::new(
      runner,
      clock.clone(),
      outside.clone(),
      places.clone(),
      side.clone(),
      runtime.clone(),
    );
    let ticking = {
      let clock = clock.clone();
      runtime.spawn(async move { clock.tick().await })
    };
    known.is_looked_at_in(window.clone());
    let wanted = Signal::new(None);
    let opened = opens_what_is_wanted(known.clone(), places.clone(), wanted.clone());
    let keys = Keys::new(dialogs.clone(), places.in_front().clone());
    let pages = Pages::new(web, &known, (&side, &places), &keys, clock.clone(), runtime.clone());
    let proposed = asking::follows_what_is_proposed(known.clone(), side.clone(), pages.clone());
    Self(Arc::new(Inner {
      known,
      devices,
      keys,
      places,
      side,
      dialogs,
      choices: Choices::default(),
      faults: Faults::default(),
      clock,
      outside,
      pages,
      window,
      wanted,
      runtime,
      _ticking: AbortOnDropHandle::new(ticking),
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

  /// Also from the settings: the chat that was shown last is still known there.
  pub fn new_chat(&self) {
    let settings = self.known.settings().get_untracked();
    let last = || self.known.shown().get_untracked().project.get_untracked();
    let project = self.known.project_of_draft().or_else(last);
    let project = project.filter(|folder| settings.project(folder).is_some());
    let first = || settings.projects.first().map(|first| first.folder.clone());
    let Some(project) = project.or_else(first) else {
      return;
    };
    let new = Place::NewChat { project: Some(project) };
    let now = self.places.now().get_untracked();
    // The page that the window begins with shows this one already, so there would be a step back to the same.
    if now == (Place::NewChat { project: None }) {
      self.places.becomes(&now, &new);
    }
    self.places.go(new);
  }

  /// As soon as the runner has told which chats there are. If it is not among them, the window stays as it is.
  pub fn opens(&self, chat: ChatId) {
    self.wanted.set(Some(chat));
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

fn opens_what_is_wanted(known: Known, places: Places, wanted: Signal<Option<ChatId>>) -> Effect {
  Effect::new(move || {
    let is_there = known.connection().with(|connection| *connection == Connection::There);
    let Some(chat) = wanted.get().filter(|_| is_there) else {
      return;
    };
    wanted.set(None);
    let place = Place::Chat(chat);
    if known.has(&place) {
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
