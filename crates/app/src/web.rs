pub mod pages;
pub mod rules;
pub mod system;

use std::sync::Arc;

use lurq::core::Signal;
use lurq::node::Element;
use url::Url;

use crate::web::rules::Whose;

/// All but `system` knows only this, so that a test starts no browser.
pub trait Web: Send + Sync + 'static {
  /// Asked while a menu is drawn, and each time anew, for a person can install it meanwhile.
  fn is_installed(&self) -> bool;

  /// `None` where nothing can be started that shows it.
  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>>;

  /// Returns once nothing of it runs any more, if all pages are let go of.
  fn ends(&self);
}

/// Says whether somebody takes the page. It may be called on any thread.
pub type OnWindow = Arc<dyn Fn(Arc<dyn Page>) -> bool + Send + Sync>;

/// It ends when it is let go of. What a person reads and types in it is theirs: of its signals nothing goes into a log, an
/// error or to the runner.
pub trait Page: Send + Sync {
  /// Of one that a person sends somewhere, where it is to go. It is empty for a page that another one writes.
  fn address(&self) -> &Signal<String>;

  fn title(&self) -> &Signal<String>;

  fn loads(&self) -> &Signal<bool>;

  fn can_go_back(&self) -> &Signal<bool>;

  fn can_go_forward(&self) -> &Signal<bool>;

  fn stands(&self) -> &Signal<Stands>;

  fn wants_to_close(&self) -> &Signal<bool>;

  /// What it asks stands over the window and not in its view, so nobody else hears of it.
  fn asks(&self) -> bool;

  /// lurq_browser then asks by itself whether to wait, and nobody hears whether that is answered.
  fn is_stuck(&self) -> bool;

  fn go(&self, address: &Url);

  fn back(&self);

  fn forward(&self);

  fn load_again(&self);

  /// Nothing changes on the screen unless it comes.
  fn tries_again(&self);

  fn stop(&self);

  /// Says whether something filled all of it.
  fn leaves_full_screen(&self) -> bool;

  fn sign_out(&self);

  fn view(&self) -> Element;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  Shown,
  /// It goes on from [`Self::Missing`], and what the browser has drawn there is nothing to see.
  Covered(Missing),
  Missing(Missing),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
  NoInternet,
  NoSuchSite,
  NoAnswer,
  NoBrowser,
  Other,
}
