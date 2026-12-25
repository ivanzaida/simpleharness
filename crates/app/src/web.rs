pub mod pages;
pub mod rules;
pub mod system;

use std::sync::Arc;

use lurq::core::Signal;
use lurq::node::Element;
use url::Url;

use crate::web::rules::Whose;

/// The pages that people look at in the side pane. All but `system` knows only this, so that a test starts no browser.
pub trait Web: Send + Sync + 'static {
  /// `None` where nothing can be started that shows it.
  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>>;

  /// Returns once nothing of it runs any more, if all pages are let go of.
  fn ends(&self);
}

/// Is given a page that a page has opened, and says whether somebody takes it. It may be called on any thread.
pub type OnWindow = Arc<dyn Fn(Arc<dyn Page>) -> bool + Send + Sync>;

/// It ends when it is let go of. What a person reads and types in it is theirs: of its signals nothing goes into a log, an
/// error or to the runner.
pub trait Page: Send + Sync {
  /// Where it goes, or is. Empty for one without an address.
  fn address(&self) -> &Signal<String>;

  fn title(&self) -> &Signal<String>;

  fn loads(&self) -> &Signal<bool>;

  fn can_go_back(&self) -> &Signal<bool>;

  fn can_go_forward(&self) -> &Signal<bool>;

  fn stands(&self) -> &Signal<Stands>;

  /// One of its scripts has closed it, as a sign-in does that is done.
  fn wants_to_close(&self) -> &Signal<bool>;

  fn go(&self, address: &Url);

  fn back(&self);

  fn forward(&self);

  fn load_again(&self);

  /// For one that stands [`Stands::Missing`], by itself. Nothing changes on the screen unless it comes.
  fn tries_again(&self);

  fn stop(&self);

  /// Says whether something in it filled all of it, which it then does no longer.
  fn leaves_full_screen(&self) -> bool;

  /// Forgets what the site keeps on this PC, whoever put it there, and loads the page again.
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
  Other,
}
