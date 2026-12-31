use std::sync::Arc;

use lurq::components::Text;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{self as drawn, State, Word, step};
use simpleharness_ui::theme::Type;
use simpleharness_ui::words::address;
use url::Url;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Pane;
use crate::story::{Did, InBrowser, Opens, Step};
use crate::web::pages::Use;

pub struct InPage {
  /// `None` if another window has the page.
  used: Option<(Use, String)>,
  is_shown: bool,
  asks: Option<Arc<str>>,
}

fn asks(step: &Step) -> Option<&InBrowser> {
  match &step.opens {
    Opens::Used { asks, .. } => asks.as_ref(),
    _ => None,
  }
}

/// One that works only with hidden pages has nothing to do with the page that was used before in the same turn.
fn is_running_there(step: &Step) -> bool {
  let is_there = matches!(&step.opens, Opens::Used { script, is_computer: false, .. } if ["browser.show(", "browser.shown("].iter().any(|calls| script.contains(calls)));
  is_there && matches!(step.state, State::Running { .. })
}

fn found(used: &[Use], chat: &OpenChat, helper: Option<u32>) -> Option<Use> {
  let own = used
    .iter()
    .filter(|used| used.chat_in_this_window == chat.identity && used.who.helper == helper);
  let at_it = own.clone().find(|used| used.is_at_it);
  at_it.or(own.max_by_key(|used| used.page)).cloned()
}

pub fn is_beside(desk: &Desk, chat: &OpenChat, helper: Option<u32>, step: &Step) -> Option<Use> {
  let used = desk.pages.used().get_untracked();
  found(&used, chat, helper).filter(|_| is_running_there(step))
}

impl InPage {
  /// Whoever calls this in `render` renders again when it changes.
  pub fn of(desk: &Desk, chat: &OpenChat, helper: Option<u32>, step: &Step) -> Option<Self> {
    if !is_running_there(step) {
      return None;
    }
    let used = found(&desk.pages.used().get(), chat, helper);
    let of = desk.pages.of(chat);
    let is_shown = |used: &Use| desk.side.is_open(&Pane::Browser) && of.front().get() == used.tab;
    let is_shown = used.as_ref().is_some_and(is_shown);
    let used = used.map(|used| {
      let tabs = of.tabs().get();
      let page = tabs
        .iter()
        .find(|tab| tab.number == used.tab)
        .and_then(|tab| tab.page.clone());
      let at = page.and_then(|page| Url::parse(&page.address().get()).ok());
      (used, at.as_ref().map(address).unwrap_or_default())
    });
    let asks = asks(step).map(|asks| asks.words.clone());
    (used.is_some() || asks.is_some()).then_some(Self { used, is_shown, asks })
  }

  pub fn opens(&self) -> drawn::Opens {
    match &self.used {
      Some(_) => drawn::Opens::Pane { is_open: self.is_shown },
      None => drawn::Opens::Nothing,
    }
  }

  fn waits_for_page(&self) -> bool {
    self.used.as_ref().is_some_and(|(used, _)| used.is_out && used.is_at_it)
  }

  pub fn counts(&self) -> bool {
    !self.waits_for_page() && self.asks.is_none()
  }

  pub fn says(&self, of: &Step, words: &Words, clock: &Clock) -> (String, Vec<Word>, Option<String>) {
    let did = match self.waits_for_page() && self.asks.is_none() {
      true => &Did::waits_for_page(),
      false => &of.did,
    };
    let (did, about) = did.says(words, clock);
    // Who is asked to sign in looks for the site, and not for all that stands behind it.
    let at = self.used.as_ref().map(|(_, address)| address.clone());
    let at = at.filter(|at| self.asks.is_none() && !at.is_empty());
    (did, about, at.or_else(|| of.result(words)))
  }

  pub fn step(
    self,
    id: &str,
    of: &Step,
    words: &Words,
    clock: &Clock,
    on_press: Arc<dyn Fn() + Send + Sync>,
  ) -> drawn::Step {
    let (did, about, result) = self.says(of, words, clock);
    let mut shown = step(id, of.state, &did)
      .about(about)
      .result(result)
      .opens(self.opens(), on_press);
    if !self.counts() {
      shown = shown.counts(false);
    }
    match self.asks {
      Some(asks) => shown.below(
        Text::new(&asks)
          .variant(Type::Body)
          .id(format!("{id}-asks"))
          .selectable(true),
      ),
      None => shown,
    }
  }
}
