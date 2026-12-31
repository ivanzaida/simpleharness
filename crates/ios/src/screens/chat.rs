use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ScrollState;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::agent::{AgentSheet, Chosen};
use super::asks::AskSheet;
use super::chat_menu::{Bar, OverTheChat};
use super::delete_chat::DeleteSheet;
use super::held::{Held, HeldMessage};
use super::photos::{Photos, Seen};
use super::step::{Looked, StepSheet};
use crate::look::{BAR, MARGIN};
use crate::made_up::{Chat, Photo, Project};
use crate::parts::ALL;
use crate::parts::bar::screen;
use crate::parts::card::Card;
use crate::parts::message_box::{AT_REST, MessageBox};
use crate::parts::talk::Talk;
use crate::parts::waiting::WaitingMessages;
use crate::phone::{Now, Phone};

const UNDER: f32 = 6.0;
const OVER_THE_KEYBOARD: f32 = 10.0;

#[derive(Clone, PartialEq)]
pub struct Shown {
  pub phone: Phone,
  pub id: String,
}

impl Shown {
  #[track_caller]
  pub fn chat(&self) -> (&Project, &Chat) {
    self
      .phone
      .world
      .chat(&self.id)
      .expect("only a chat that is there is opened")
  }
}

/// A chat, and what is open over it.
#[derive(Clone)]
pub struct Opened {
  pub shown: Shown,
  pub menu: Signal<bool>,
  pub renames: Signal<bool>,
  pub deletes: Signal<bool>,
  pub agents: Signal<bool>,
  pub asks: Signal<bool>,
  pub looked: Looked,
  pub held: Signal<Option<Held>>,
  pub seen: Signal<Option<(Vec<Photo>, usize)>>,
}

impl Opened {
  fn new(shown: &Shown) -> Self {
    let [menu, renames, deletes, agents] = std::array::from_fn(|_| Signal::new(false));
    let (_, chat) = shown.chat();
    let is_there = shown.phone.offline_since(&chat.computer).is_none();
    Self {
      asks: Signal::new(is_there && shown.phone.now(chat).needs_the_person()),
      shown: shown.clone(),
      menu,
      renames,
      deletes,
      agents,
      looked: Looked::default(),
      held: Signal::new(None),
      seen: Signal::new(None),
    }
  }
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    self.shown == other.shown && self.menu.id() == other.menu.id()
  }
}

pub struct ChatScreen {
  scrolled: ScrollState,
  bottom: ElementRef,
  covered: Signal<f32>,
  opened: Opened,
}

impl Component for ChatScreen {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let scrolled = ScrollState::new();
    scrolled.set_sticks_to_end(true);
    let shown = ctx.props::<Shown>().clone();
    let opened = Opened::new(&shown);
    let (talk, follows) = (shown.phone.live(&shown.id).talk.clone(), scrolled.clone());
    ctx.on_effect(move || {
      talk.with(|_| ());
      follows.scroll_to_bottom_pending();
    });
    let bottom = ElementRef::new();
    let covered = Signal::new(AT_REST + UNDER);
    let (tells, follows) = (covered.clone(), scrolled.clone());
    bottom.observe_rect_before_paint(move |rect| {
      if tells.get_untracked() != rect.height {
        // A talk that was shorter than the screen does not stick to its end by itself.
        follows.stick_to_bottom_if_near_end(1.0);
        tells.set(rect.height);
      }
    });
    Self {
      scrolled,
      bottom,
      covered,
      opened,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let safe = ctx.safe_area();
    let opened = &self.opened;
    let talk = Column::new()
      .width(ALL)
      .padding_top(safe.top + BAR + MARGIN)
      .padding_horizontal(MARGIN)
      .child(ctx.mount::<Talk>(opened.clone()))
      .child(ctx.mount::<Room>(Covered(self.covered.clone())));
    let talk = ScrollVertical::new(talk)
      .with_scroll_state(self.scrolled.clone())
      .id("talk")
      .size(ALL, ALL);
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
      .child(ctx.mount::<Photos>(Seen(opened.seen.clone())));
    let live = shown.phone.live(&shown.id);
    let agents = Chosen {
      phone: shown.phone.clone(),
      open: opened.agents.clone(),
      choice: live.choice.clone(),
      mode: Some(live.mode.clone()),
    };
    Column::new()
      .size(ALL, ALL)
      .child(both)
      .child(ctx.mount::<AskSheet>(opened.clone()))
      .child(ctx.mount::<StepSheet>(opened.looked.clone()))
      .child(ctx.mount::<AgentSheet>(agents))
      .child(ctx.mount::<DeleteSheet>(opened.clone()))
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
    let shown = &opened.shown;
    // The name that is changed has the keyboard, and the box would stand above it.
    let is_covered = opened.renames.get();
    if is_covered {
      return Column::new().width(ALL).height(safe.bottom);
    }
    let words = Words::of(ctx);
    let card = card(&words, &opened);
    let waiting = ctx.mount::<WaitingMessages>(shown.clone());
    let has_waiting = shown.phone.live(&shown.id).waiting.with(|waiting| !waiting.is_empty());
    let under = if safe.keyboard > 0.0 { OVER_THE_KEYBOARD } else { UNDER };
    Column::new()
      .width(ALL)
      .padding_horizontal(MARGIN)
      .padding_bottom(safe.bottom + under)
      .overflow_visible()
      .spacing(12.0)
      .with_children(card)
      .with_children(has_waiting.then_some(waiting))
      .child(ctx.mount::<MessageBox>(opened))
  }
}

fn card(words: &Words, opened: &Opened) -> Option<Element> {
  let shown = &opened.shown;
  let (_, chat) = shown.chat();
  let mut card = Card {
    id: "waits",
    says: "",
    shade: Shade::Attention,
    is_in_a_sheet: false,
  };
  if let Some(since) = shown.phone.offline_since(&chat.computer) {
    let of = [("computer", &*chat.computer), ("time", &*since)];
    let says = words.t_args("talk.offline_since", of);
    card.says = &says;
    let shown = shown.clone();
    return Some(card.offers("try-again", &words.t("talk.again"), move || {
      shown.phone.finds(&shown.chat().1.computer);
    }));
  }
  let agent = [("agent", &*shown.phone.world.agent(&chat.agent).name)];
  let (says, label) = match shown.phone.now(chat) {
    Now::WantsCommand => (words.t_args("talk.wants_command", agent), "talk.review"),
    Now::WantsChange => (words.t_args("talk.wants_change", agent), "talk.review"),
    Now::HasQuestion => (words.t_args("talk.has_question", agent), "talk.answer"),
    Now::HasPlan => (words.t_args("talk.has_plan", agent), "talk.review"),
    _ => return None,
  };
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
