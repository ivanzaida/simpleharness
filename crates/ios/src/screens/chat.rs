use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use simpleharness_link::phone::Now;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::agent::{AgentSheet, Chosen, Moded};
use super::asks::AskSheet;
use super::chat_menu::{Bar, OverTheChat};
use super::delete_chat::DeleteSheet;
use super::held::{Held, HeldMessage};
use super::photos::{Photos, Seen};
use super::step::{Looked, StepSheet};
use crate::live::{Here, needs_the_person};
use crate::look::{BAR, MARGIN};
use crate::parts::ALL;
use crate::parts::bar::screen;
use crate::parts::card::Card;
use crate::parts::message_box::{AT_REST, MessageBox};
use crate::parts::talk::Talk;
use crate::parts::waiting::WaitingMessages;
use crate::says;

const UNDER: f32 = 6.0;
const OVER_THE_KEYBOARD: f32 = 10.0;

/// A chat, and what is open over it.
#[derive(Clone)]
pub struct Opened {
  pub here: Here,
  pub menu: Signal<bool>,
  pub renames: Signal<bool>,
  pub deletes: Signal<bool>,
  pub agents: Signal<bool>,
  pub asks: Signal<bool>,
  pub looked: Looked,
  pub held: Signal<Option<Held>>,
  pub seen: Seen,
}

impl Opened {
  fn new(here: &Here) -> Self {
    let [menu, renames, deletes, agents, asks] = std::array::from_fn(|_| Signal::new(false));
    Self {
      here: here.clone(),
      menu,
      renames,
      deletes,
      agents,
      asks,
      looked: Looked::of(here),
      held: Signal::new(None),
      seen: Seen::of(here),
    }
  }
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    self.here == other.here && self.menu.id() == other.menu.id()
  }
}

pub struct ChatScreen {
  scrolled: ScrollState,
  bottom: ElementRef,
  covered: Signal<f32>,
  opened: Opened,
}

impl Component for ChatScreen {
  type Props = Here;

  fn create(ctx: &mut Ctx) -> Self {
    let here = ctx.props::<Here>().clone();
    here.computer.opens(here.live.id);
    let scrolled = ScrollState::new();
    scrolled.set_sticks_to_end(true);
    follows(ctx, &here, &scrolled);
    let of = here.clone();
    ctx.on_effect(move || {
      // They are forgotten with each new connection.
      of.computer.models.with(|_| ());
      if let Some(with) = of.live.with() {
        of.computer.wants_models(&with.account);
      }
    });
    let bottom = ElementRef::new();
    let covered = Signal::new(AT_REST + UNDER);
    let (tells, follows) = (covered.clone(), scrolled.clone());
    bottom.observe_rect_before_paint(move |rect| {
      if tells.get_untracked() != rect.height {
        follows.stick_to_bottom_if_near_end(1.0);
        tells.set(rect.height);
      }
    });
    Self {
      scrolled,
      bottom,
      covered,
      opened: Opened::new(&here),
    }
  }

  fn on_unmounted(&self) {
    let here = &self.opened.here;
    here.computer.closes(here.live.id);
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let safe = ctx.safe_area();
    let opened = &self.opened;
    let here = &opened.here;
    let talk = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .child(ctx.mount::<Talk>(opened.clone()))
      .child(ctx.mount::<Room>(Covered(self.covered.clone())));
    let older = here.clone();
    let talk = ScrollVertical::new(talk)
      .with_scroll_state(self.scrolled.clone())
      .id("talk")
      .size(ALL, ALL)
      .on_scroll_reach_top(move |_| shows_older(&older));
    let top = ctx.mount::<Bar>(opened.clone());
    let bottom = Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.bottom.clone())
      .child(ctx.mount::<Bottom>(opened.clone()));
    let both = Stack::new()
      .size(ALL, ALL)
      .child(screen(Shade::Panel, talk, top, Some(bottom.into())))
      .child(ctx.mount::<OverTheChat>(opened.clone()))
      .child(ctx.mount::<HeldMessage>(opened.clone()))
      .child(ctx.mount::<Photos>(opened.seen.clone()));
    Column::new()
      .size(ALL, ALL)
      .child(both)
      .child(ctx.mount::<AskSheet>(opened.clone()))
      .child(ctx.mount::<StepSheet>(opened.looked.clone()))
      .child(ctx.mount::<AgentSheet>(chosen(opened)))
      .child(ctx.mount::<DeleteSheet>(opened.clone()))
  }
}

/// The first of the lines that come begin at the end, and those that are put before them move nothing that is seen.
fn follows(ctx: &mut Ctx, here: &Here, scrolled: &ScrollState) {
  let (talk, scrolled) = (here.live.talk.clone(), scrolled.clone());
  let from = Signal::new(None);
  ctx.on_effect(move || {
    let (before, is_empty) = talk.with(|talk| (talk.before, talk.lines.is_empty()));
    if is_empty {
      return;
    }
    match from.get_untracked() {
      None => scrolled.scroll_to_bottom_pending(),
      Some(from) if before < from => scrolled.preserve_prepend_anchor_pending(),
      // A talk that was shorter than the screen does not stick to its end by itself.
      Some(_) => {
        scrolled.stick_to_bottom_if_near_end(1.0);
      }
    }
    from.set(Some(before));
  });
}

pub fn shows_older(here: &Here) {
  if here.live.talk.with_untracked(|talk| talk.before > 0) {
    here.computer.shows_older(here.live.id);
  }
}

fn chosen(opened: &Opened) -> Chosen {
  let here = &opened.here;
  let (now, takes, moded, sets) = (here.live.clone(), here.live.clone(), here.live.clone(), here.clone());
  let computer = here.computer.clone();
  Chosen {
    open: opened.agents.clone(),
    computer: Arc::new(move || Some(computer.clone())),
    now: Arc::new(move || now.with()),
    takes: Arc::new(move |with| takes.choice.set(Some(with))),
    mode: Some(Moded {
      now: Arc::new(move || {
        moded
          .chat
          .with(|chat| chat.as_ref().map(|chat| chat.mode).unwrap_or_default())
      }),
      takes: Arc::new(move |mode| {
        sets.does(simpleharness_link::phone::Ask::Mode {
          chat: sets.live.id,
          mode,
        });
      }),
    }),
  }
}

/// The message box, and above it what the agent waits for.
struct Bottom;

impl Component for Bottom {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let safe = ctx.safe_area();
    // The name that is changed has the keyboard, and the box would stand above it.
    let is_covered = opened.renames.get();
    if is_covered {
      return Column::new().width(ALL).height(safe.bottom);
    }
    let words = Words::of(ctx);
    let cards = [trouble(&words, &opened), card(&words, &opened)];
    let waiting = ctx.mount::<WaitingMessages>(opened.here.clone());
    let under = if safe.keyboard > 0.0 { OVER_THE_KEYBOARD } else { UNDER };
    Column::new()
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + under)
      .overflow_visible()
      .spacing(12.0)
      .with_children(cards.into_iter().flatten())
      .child(waiting)
      .child(ctx.mount::<MessageBox>(opened))
  }
}

fn trouble(words: &Words, opened: &Opened) -> Option<Element> {
  let trouble = opened.here.live.trouble.clone();
  let why = trouble.get()?;
  let card = Card {
    id: "trouble",
    says: &words.told(&why),
    shade: Shade::Attention,
    is_in_a_sheet: false,
  };
  Some(card.offers("trouble-away", &words.t("talk.understood"), move || trouble.set(None)))
}

fn card(words: &Words, opened: &Opened) -> Option<Element> {
  let here = &opened.here;
  let mut card = Card {
    id: "waits",
    says: "",
    shade: Shade::Attention,
    is_in_a_sheet: false,
  };
  if let Some(why) = here.live.lost.get() {
    card.says = &why;
    return Some(card.only_says());
  }
  if here.computer.is_loaded.get() && here.live.chat.with(Option::is_none) {
    let says = words.t("talk.gone");
    card.says = &says;
    return Some(card.only_says());
  }
  if let Some(says) = says::away(words, &here.computer) {
    card.says = &says;
    let here = here.clone();
    return Some(card.offers("try-again", &words.t("talk.again"), move || here.phone.tries_again()));
  }
  let agent = here
    .live
    .chat
    .with(|chat| chat.as_ref().map(|chat| chat.agent_name.clone()))?;
  let agent = [("agent", &*agent)];
  let now = here.live.now();
  let (says, label) = match now {
    Now::WantsCommand => (words.t_args("talk.wants_command", agent), "talk.review"),
    Now::WantsChange => (words.t_args("talk.wants_change", agent), "talk.review"),
    Now::HasQuestion => (words.t_args("talk.has_question", agent), "talk.answer"),
    Now::HasPlan => (words.t_args("talk.has_plan", agent), "talk.review"),
    Now::Wants => (words.t_args("talk.wants", agent), "talk.review"),
    _ => return None,
  };
  // The answer is on its way.
  if !needs_the_person(now) || here.live.asks().is_none() {
    return None;
  }
  card.says = &says;
  let opens = opened.asks.clone();
  Some(card.offers("review", &words.t(label), move || opens.set(true)))
}

#[derive(Clone)]
struct Covered(Signal<f32>);

impl PartialEq for Covered {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

/// Below the talk, so that its end comes out from under the message box however high that is.
struct Room;

impl Component for Room {
  type Props = Covered;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let covered = ctx.props::<Covered>().0.get();
    Row::new().id("room").height(covered + MARGIN)
  }
}
