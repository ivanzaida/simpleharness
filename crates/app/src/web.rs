pub mod keyboard;
pub mod pages;
pub mod rules;
pub mod system;

use std::sync::Arc;

use futures_util::future::BoxFuture;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::browser::{Chosen, Given, Opens, Place, Question};
use url::Url;

use crate::web::rules::Whose;

/// All but `system` knows only this, so that a test starts no browser.
pub trait Web: Send + Sync + 'static {
  /// Asked while a menu is drawn, and each time anew, for a person can install it meanwhile.
  fn is_installed(&self) -> bool;

  /// `None` where nothing can be started that shows it.
  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>>;

  /// Also those that are open.
  fn tells_the_theme(&self, theme: Theme);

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

  /// The first of all that it asks. It waits until somebody answers, also while nobody sees the page.
  fn asks(&self) -> &Signal<Option<Asked>>;

  /// With whether the answer is to last. One that is answered already, or has gone, hears nothing of it.
  fn answers(&self, number: u64, given: Given, lasts: bool);

  /// What it opens beside a field or the pointer. Without the keyboard it can open none.
  fn opens(&self) -> &Signal<Option<Opened>>;

  /// `None` for one that was closed.
  fn chooses(&self, number: u64, chosen: Option<Chosen>);

  fn saves(&self) -> &Signal<Option<Saved>>;

  fn allows_to_save(&self, number: u64, may: bool);

  /// To be told whenever the keyboard comes to it, by a press or in another way, and whenever it leaves.
  fn has_the_keyboard(&self, has: bool);

  /// The key goes through the page. Where that has no more stops, `leaves` is called instead, on any thread.
  fn tab(&self, is_back: bool, leaves: Box<dyn FnOnce() + Send>);

  /// Where nothing in it has the focus yet, it goes to the first stop, or from behind to the last one.
  fn is_come_to_by_tab(&self, is_back: bool);

  /// Many a page keeps what is typed in a field as if it had always stood there.
  fn hears_typing(&self);

  /// By a person, since it was loaded.
  fn is_written_in(&self) -> BoxFuture<'static, bool>;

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

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
  pub number: u64,
  /// Empty for a page that a script has written.
  pub site: Arc<str>,
  pub asks: Question,
  pub can_be_hushed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
  pub number: u64,
  pub at: Place,
  pub opens: Opens,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
  pub number: u64,
  pub site: Arc<str>,
  pub file: Arc<str>,
  pub bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  Shown,
  /// It goes on from [`Self::Missing`], and what the browser has drawn there is nothing to see.
  Covered(Missing),
  Missing(Missing),
  /// A script in it does not end.
  Stuck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
  NoInternet,
  NoSuchSite,
  NoAnswer,
  NoBrowser,
  Other,
}
