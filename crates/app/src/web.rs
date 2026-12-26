pub mod agent;
pub mod pages;
pub mod rules;
pub mod system;

use std::sync::Arc;

use futures_util::future::BoxFuture;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::pages::{On, Shot};
use simpleharness_link::turn::Image;
use url::Url;

use crate::web::agent::hands::Hands;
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

  /// The page tells them where it goes and what happens there.
  fn hands(&self) -> &Arc<Hands>;

  /// It changes nothing but how far the page is scrolled.
  fn finds(&self, aim: Aim) -> Working<Spot>;

  /// Once it has begun it is done to its end, also if nobody waits for that any more.
  fn does(&self, act: Act) -> Working<()>;

  fn reads(&self, what: Reading) -> Working<Read>;

  /// From the last act, or from now on.
  fn comes_to_rest(&self) -> Working<()>;
}

pub type Working<T> = BoxFuture<'static, Result<T, NotDone>>;

/// In words for an agent. They can hold what the page says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotDone {
  /// Whatever shows the page knows that the person is in it, or has it to themselves.
  ByPerson,
  /// It may be otherwise in a moment.
  NotYet(String),
  Never(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
  Press(On),
  Field(On),
  Focus(On),
  List(On),
  Middle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
  /// Of the element there. It is that of [`On::Number`], and no other one gets it later.
  pub number: u64,
  /// In pixels of CSS from the corner of what is in sight, which are those of the window.
  pub at: (f32, f32),
  /// A field for a date or a slider would only open something then.
  pub is_pressed_before: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
  Press {
    spot: Spot,
    twice: bool,
  },
  Write {
    number: u64,
    text: String,
  },
  /// Without a number where the page has the focus.
  Key {
    on: Option<u64>,
    keys: String,
  },
  Choose {
    number: u64,
    choice: String,
  },
  Scroll {
    spot: Spot,
    right: f64,
    down: f64,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
  WhereItIs,
  Look(Option<On>),
  Is { text: String, there: bool },
  Picture(Shot),
}

/// All of it is of one and the same document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
  pub address: String,
  pub title: String,
  pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
  Nothing,
  Text(String),
  Is(bool),
  Picture { picture: Image, is_cut: bool },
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
