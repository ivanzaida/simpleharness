use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{self, Reply};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::question::{Choice, ChoiceOption};
use simpleharness_link::scripts::{ScriptAnswer, ScriptAsks};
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
  has_focus: Arc<AtomicBool>,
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
    if round.with_untracked(Option::is_none) {
      let questions = match &asked.question {
        chat::Question::Choices(choices) => choices.clone(),
        chat::Question::OfScript(asks) => vec![from_script(&Words::of(ctx), asks)],
        _ => vec![],
      };
      if !questions.is_empty() {
        round.set(Some(Round::new(&questions)));
      }
    }
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (desk, round, sending) = (desk.clone(), round.clone(), sending.clone());
      Arc::new(move |press| {
        if sending.with_untracked(Sending::is_on_its_way) || desk.known.is_away() {
          return;
        }
        let mut end = None;
        round.update(|round| end = round.as_mut().and_then(|round| round.press(press)));
        let reply = match end {
          Some(End::Answered(picked)) => match &asked.question {
            chat::Question::OfScript(asks) => {
              let chosen = round.with_untracked(|r| r.as_ref()?.chosen());
              Reply::OfScript(match asks {
                ScriptAsks::Words { .. } => {
                  ScriptAnswer::Words(picked.into_iter().next().and_then(|p| p.words).unwrap_or_default())
                }
                ScriptAsks::Choice { .. } => ScriptAnswer::Chosen(chosen.expect("a choice has been picked")),
                ScriptAsks::Confirm { .. } => ScriptAnswer::Confirmed(chosen == Some(0)),
              })
            }
            _ => Reply::Picked(picked),
          },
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
      let answer = on_press.clone();
      keys::on_page(ctx, "Ctrl+Enter", move || {
        answer(Press::Answer);
        true
      })
    };
    Self {
      desk,
      round,
      sending,
      on_press,
      card: ElementRef::new(),
      begins: ElementRef::new(),
      has_focus: Arc::default(),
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
      placeholder: match &asked.question {
        chat::Question::OfScript(ScriptAsks::Words { placeholder, .. }) => Some(placeholder.clone()),
        chat::Question::OfScript(_) => Some(String::new()),
        _ => None,
      },
      asked_by: asked_by(&words, &chat, &asked.who),
      waiting_behind,
      is_busy,
      refused,
      begins: Some(self.begins.clone()),
      ..question
    });
    let [comes, goes] = [(); 2].map(|()| self.has_focus.clone());
    Column::new()
      .ref_element(self.card.clone())
      .width(ALL)
      .rounded(Radius::Xl)
      .focusable(is_busy)
      .focus_visible(|style| style.outline(focus()))
      .on_focus(move || comes.store(true, Ordering::Relaxed))
      .on_blur(move || goes.store(false, Ordering::Relaxed))
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .with_children(question)
  }

  fn on_unmounted(&self) {
    // If the question went without an answer of theirs, somebody may be writing here, and their Enter would send the rest.
    if self.sending.with_untracked(Sending::is_on_its_way) && self.has_focus.load(Ordering::Relaxed) {
      self.desk.places.to_message_box();
    }
  }
}

impl Answering {
  /// lurq takes the focus from what is disabled, and that is all in the card while the answer is on its way.
  fn keeps_the_focus(&self, ctx: &Ctx, is_busy: bool) {
    let was_busy = self.was_busy.swap(is_busy, Ordering::Relaxed);
    if was_busy != is_busy && self.has_focus.load(Ordering::Relaxed) {
      ctx.focus(if is_busy { &self.card } else { &self.begins });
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

fn from_script(words: &Words, asks: &ScriptAsks) -> Choice {
  let (question, options) = match asks {
    ScriptAsks::Words { question, .. } => (question, vec![]),
    ScriptAsks::Choice { question, options } => (question, options.clone()),
    ScriptAsks::Confirm { question, yes, no } => {
      let option = |label: &Option<String>, key: &str| ChoiceOption {
        label: label.clone().unwrap_or_else(|| words.t(key).to_string()),
        description: String::new(),
      };
      (question, vec![option(yes, "scripts.yes"), option(no, "scripts.no")])
    }
  };
  Choice {
    question: question.clone(),
    options,
    several: false,
  }
}
