use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::mail::{Became, Leads, Message, Name, Pressed};
use simpleharness_ui::step::{State, step};
use simpleharness_ui::theme::Space;

use super::title::TitleNow;
use super::transcript::reading::Reading;
use super::waiting::agent_of;
use crate::desk::Desk;
use crate::known::{Fold, OpenChat};
use crate::place::{Pane, Place};
use crate::story::{Key, Word, Wrote};

const ALL: Dimension = Dimension::Pct(100.0);

pub fn title_or_new(words: &Words, title: &str) -> Arc<str> {
  match title.trim() {
    "" => words.t("words.new_chat"),
    title => title.into(),
  }
}

pub fn turns(reading: Option<&Reading>, element: &ElementRef, was_open: bool) {
  match reading {
    Some(reading) if was_open => reading.stays(element, false),
    Some(reading) => reading.opens(element),
    None => {}
  }
}

#[derive(Clone, PartialEq)]
pub struct WroteLineProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
  pub key: Key,
  pub wrote: Wrote,
}

pub struct WroteLine {
  desk: Desk,
  /// A call can be told before the helper that it goes to is known.
  to: Arc<Mutex<Word>>,
  title: TitleNow,
  leads: Mutex<Option<(Word, Memo<bool>)>>,
  fold: Signal<Fold>,
  element: ElementRef,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
  on_link: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for WroteLine {
  type Props = WroteLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let WroteLineProps { chat, key, wrote, .. } = ctx.props::<WroteLineProps>().clone();
    let (to, fold, element) = (Arc::new(Mutex::new(wrote.to)), chat.fold(key), ElementRef::new());
    let goes_there = {
      let (desk, to) = (desk.clone(), to.clone());
      Arc::new(move || match &*to.lock().unwrap_or_else(PoisonError::into_inner) {
        Word::Chat { chat, .. } => desk.places.go(Place::Chat(*chat)),
        Word::Link { opens, .. } => desk.side.open(opens.clone()),
        _ => {}
      })
    };
    let on_press = {
      let (goes_there, fold, element) = (goes_there.clone(), fold.clone(), element.clone());
      let reading = ctx.use_context::<Reading>();
      Arc::new(move |pressed| match pressed {
        Pressed::To => goes_there(),
        Pressed::Folds => {
          let was_open = fold.get_untracked() == Fold::Open;
          turns(reading.as_ref(), &element, was_open);
          fold.set(if was_open { Fold::Folded } else { Fold::Open });
        }
        Pressed::Writer | Pressed::Tells => {}
      })
    };
    Self {
      desk,
      to,
      title: TitleNow::default(),
      leads: Mutex::default(),
      fold,
      element,
      on_press,
      on_link: Arc::new(move |_| goes_there()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let WroteLineProps {
      chat,
      helper,
      key,
      wrote,
    } = ctx.props::<WroteLineProps>().clone();
    self
      .to
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .clone_from(&wrote.to);
    let words = Words::of(ctx);
    let id = format!("wrote-{key}");
    let message = Message {
      id: id.as_str().into(),
      from: None,
      to: self.reader(&words, &chat, &wrote.to),
      says: wrote.text,
      became: wrote.fate.map(|fate| Became {
        says: fate.says(&words),
        is_a_fault: fate.is_a_fault(),
      }),
      untold: None,
      is_open: self.fold.get() == Fold::Open,
      on_press: self.on_press.clone(),
    };
    let waits = wrote.waits.map(|waits| {
      let is_open = waits.opens.as_ref().is_some_and(|pane| self.desk.side.shows(pane));
      let (did, about) = waits.did.says(&words, &self.desk.clock);
      let step = step(format!("{id}-waits"), State::Running { since: waits.since }, &did)
        .about(about)
        .link_in_pane(is_open)
        .on_link(self.on_link.clone());
      match helper.and_then(|helper| agent_of(&chat, helper)) {
        Some(agent) => step.waits_as(agent),
        None => step,
      }
    });
    Column::new()
      .width(ALL)
      .overflow_visible()
      .spacing(Space::Md)
      .ref_element(self.element.clone())
      .child(Element::from(message))
      .with_children(waits)
  }
}

impl WroteLine {
  fn reader(&self, words: &Words, chat: &OpenChat, to: &Word) -> Name {
    let says = match to {
      Word::Chat { chat, title } => match self.title.get(&self.desk.known, *chat).or_else(|| title.clone()) {
        Some(title) => title_or_new(words, &title),
        None => words.t("steps.what.chat"),
      },
      Word::Link { name, .. } | Word::Plain(name) => name.as_str().into(),
      Word::Text { key } => words.t(key),
      _ => unreachable!("nobody is written to by {to:?}"),
    };
    let leads = match to {
      Word::Chat { .. } | Word::Link { .. } if self.leads(chat, to) => Leads::There,
      // A helper writes to the agent of the chat in which it stands.
      Word::Plain(_) => Leads::Here,
      _ => Leads::Nowhere,
    };
    Name { says, leads }
  }

  /// A memo sees no props, so for another reader it is another one.
  fn leads(&self, chat: &OpenChat, to: &Word) -> bool {
    let mut own = self.leads.lock().unwrap_or_else(PoisonError::into_inner);
    if own.as_ref().is_none_or(|(of, _)| of != to) {
      let (known, helpers, of) = (self.desk.known.clone(), chat.who_helps.clone(), to.clone());
      let leads = Memo::new(move || match &of {
        Word::Chat { chat, .. } => known.leads_to(*chat),
        Word::Link {
          opens: Pane::Helpers { helper: Some(helper) },
          ..
        } => helpers.with(|helpers| helpers.iter().any(|own| own.number == *helper)),
        _ => false,
      });
      *own = Some((to.clone(), leads));
    }
    own.as_ref().is_some_and(|(_, leads)| leads.get())
  }
}
