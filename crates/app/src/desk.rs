//! What every part of the window has at hand.

use std::ops::Deref;
use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::app::window::WindowHandle;
use lurq::core::Effect;
use simpleharness_link::runner::Runner;
use tokio::runtime::Handle;
use tokio_util::task::AbortOnDropHandle;
use url::Url;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::words;

use crate::known::{Known, Mend, SignInTo};
use crate::outside::Outside;
use crate::place::{Dialog, Dialogs, Place, Places, Side};

/// All of it. There is one for a window, and `Desk::of(ctx)` gives it to a component, in `create`.
#[derive(Clone)]
pub struct Desk(Arc<Inner>);

pub struct Inner {
  /// What the runner has said, and asking it.
  pub known: Known,
  /// Which page is shown.
  pub places: Places,
  /// What stands beside it.
  pub side: Side,
  /// What lies over it.
  pub dialogs: Dialogs,
  pub clock: Clock,
  pub keys: Keys,
  pub outside: Arc<dyn Outside>,
  pub window: WindowHandle,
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
  /// Begins to reach the runner at once.
  pub fn new(
    runner: Arc<dyn Runner>,
    clock: Clock,
    outside: Arc<dyn Outside>,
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
    let answered = {
      let (known, side) = (known.clone(), side.clone());
      Effect::new(move || {
        let asked = known.shown().get().asked.get();
        side.asked(|question| asked.iter().any(|asked| asked.number == question));
      })
    };
    Self(Arc::new(Inner {
      known,
      keys: Keys::new(dialogs.clone(), places.in_front().clone()),
      places,
      side,
      dialogs,
      clock,
      outside,
      window,
      runtime,
      _ticking: AbortOnDropHandle::new(ticking),
      _rules: vec![answered],
    }))
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides the desk")
  }

  /// Does something that takes a while, from a handler: `desk.spawn(async move { .. })`. A window that is closed meanwhile
  /// waits for it, but not for long.
  pub fn spawn(&self, what: impl Future<Output = ()> + Send + 'static) {
    self.known.spawn(what);
  }

  /// For what has to be ended before it is done.
  pub(crate) fn runtime(&self) -> &Handle {
    &self.runtime
  }

  /// Does what helps an account: signs in, opens the dialog for its key, or shows the page that says how its agent is
  /// installed.
  pub fn help(&self, account: &str, mend: Mend) {
    match mend {
      Mend::SignIn => self.known.sign_in(SignInTo::Account(account.to_owned())),
      Mend::ReplaceKey | Mend::AddKey => self.dialogs.open(Dialog::Key {
        account: account.to_owned(),
      }),
      Mend::Install => {
        let settings = self.known.settings().get_untracked();
        let page = settings
          .account(account)
          .and_then(|account| words::how_to_install(&account.agent));
        if let Some(page) = page.and_then(|page| Url::parse(page).ok()) {
          self.show(&page);
        }
      }
    }
  }

  /// Shows a page of the web in the browser, and nothing else: an address can come from a stranger, and other kinds of it
  /// start programs.
  pub fn show(&self, url: &Url) {
    show(&*self.outside, url);
  }
}

pub(crate) fn show(outside: &dyn Outside, url: &Url) {
  if matches!(url.scheme(), "http" | "https") {
    outside.show(url);
  } else {
    tracing::warn!("an address that is no web page is not opened");
  }
}
