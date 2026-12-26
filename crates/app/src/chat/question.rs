use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{self, Reply};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::told::Told;
use simpleharness_ui::controls::focus;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::question::{End, Press, Question, Round};
use simpleharness_ui::theme::{NOT_NOW, Radius};

use crate::chat::asking::asked_by;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::{Asked, Key};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct QuestionCardProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
  pub waiting_behind: usize,
}

pub struct QuestionCard;

impl Component for QuestionCard {
  type Props = QuestionCardProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<QuestionCardProps>().clone();
    // Questions of two chats can have the same number.
    let key = format!("{}-{}", props.chat.identity, props.asked.number);
    ctx.mount_keyed::<Answering>(&key, props)
  }
}

#[derive(Default)]
enum Sending {
  #[default]
  NotYet,
  /// Also once the runner has taken it: the question goes only with the news of that.
  OnItsWay,
  Refused(Refusal),
}

impl Sending {
  fn is_on_its_way(&self) -> bool {
    matches!(self, Self::OnItsWay)
  }

  fn refused(&self) -> Option<&Told> {
    match self {
      Self::Refused(refusal) => Some(&refusal.told),
      Self::NotYet | Self::OnItsWay => None,
    }
  }
}

struct Answering {
  desk: Desk,
  round: Signal<Option<Round>>,
  sending: Signal<Sending>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  card: ElementRef,
  begins: ElementRef,
  is_in_card: Arc<AtomicBool>,
  was_busy: AtomicBool,
  _answers: Listening,
}

impl Component for Answering {
  type Props = QuestionCardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let QuestionCardProps { chat, asked, .. } = ctx.props::<QuestionCardProps>().clone();
    let key = Key::Entry(asked.number);
    let (round, sending) = (chat.own::<Option<Round>>(key), chat.own::<Sending>(key));
    if let chat::Question::Choices(choices) = &asked.question
      && !choices.is_empty()
      && round.with_untracked(Option::is_none)
    {
      round.set(Some(Round::new(choices)));
    }
    let press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (desk, round, sending) = (desk.clone(), round.clone(), sending.clone());
      Arc::new(move |press| {
        if sending.with_untracked(Sending::is_on_its_way) || desk.known.is_away() {
          return;
        }
        let mut end = None;
        round.update(|round| end = round.as_mut().and_then(|round| round.press(press)));
        let reply = match end {
          Some(End::Answered(picked)) => Reply::Picked(picked),
          Some(End::Closed) => Reply::Dropped,
          None => return,
        };
        if let Some(chat) = chat.number.get_untracked() {
          let question = asked.number;
          send(&desk, &sending, Ask::Answer { chat, question, reply });
        }
      })
    };
    let answers = {
      let press = press.clone();
      keys::on_page(ctx, "Ctrl+Enter", move || {
        press(Press::Answer);
        true
      })
    };
    let is_in_card = Arc::new(AtomicBool::new(false));
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let is_in_card = is_in_card.clone();
      Arc::new(move |pressed| {
        is_in_card.store(true, Ordering::Relaxed);
        press(pressed);
      })
    };
    Self {
      desk,
      round,
      sending,
      on_press,
      card: ElementRef::new(),
      begins: ElementRef::new(),
      is_in_card,
      was_busy: AtomicBool::new(false),
      _answers: answers,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let QuestionCardProps {
      chat,
      asked,
      waiting_behind,
    } = ctx.props::<QuestionCardProps>().clone();
    let words = Words::of(ctx);
    let (is_busy, refused) = self.sending.with(|sending| {
      let refused = sending.refused().map(|told| words.told(told).to_string());
      (sending.is_on_its_way(), refused)
    });
    let is_away = self.desk.known.is_away();
    self.keeps_the_focus(ctx, is_busy);
    let question = self.round.with(|round| {
      let round = round.as_ref()?;
      Some(round.question("question", &asked.who.agent, self.on_press.clone()))
    });
    let question = question.map(|question| Question {
      asked_by: asked_by(&words, &chat, &asked.who),
      waiting_behind,
      is_busy,
      refused,
      begins: Some(self.begins.clone()),
      ..question
    });
    let is_in_card = self.is_in_card.clone();
    Column::new()
      .ref_element(self.card.clone())
      .width(ALL)
      .rounded(Radius::Xl)
      .focusable(is_busy)
      .focus_visible(|style| style.outline(focus()))
      .on_key_down(move |event: KeyboardEvent| is_in_card.store(event.focus_within, Ordering::Relaxed))
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .with_children(question)
  }

  fn on_unmounted(&self) {
    // If the question went without an answer of theirs, somebody may be writing here, and their Enter would send the rest.
    if self.sending.with_untracked(Sending::is_on_its_way) && self.has_focus() {
      self.desk.places.to_message_box();
    }
  }
}

impl Answering {
  /// lurq takes the focus from what is disabled, and that is all in the card while the answer is on its way.
  fn keeps_the_focus(&self, ctx: &Ctx, is_busy: bool) {
    if self.was_busy.load(Ordering::Relaxed) != is_busy && self.has_focus() {
      ctx.focus(if is_busy { &self.card } else { &self.begins });
    }
    self.was_busy.store(is_busy, Ordering::Relaxed);
  }

  /// An `on_focus` around the card keeps `focus_visible_within` false for all in it: the next question would get no focus and its
  /// buttons no tooltip. The last key or press tells as well, for nothing else sends an answer.
  fn has_focus(&self) -> bool {
    match self.was_busy.load(Ordering::Relaxed) {
      true => self.card.focus_signal().get_untracked(),
      false => self.is_in_card.load(Ordering::Relaxed),
    }
  }
}

fn send(desk: &Desk, sending: &Signal<Sending>, answer: Ask) {
  sending.set(Sending::OnItsWay);
  let (known, sending) = (desk.known.clone(), sending.clone());
  desk.spawn(async move {
    if let Err(refusal) = known.ask(answer).await {
      sending.set(Sending::Refused(refusal));
    }
  });
}
