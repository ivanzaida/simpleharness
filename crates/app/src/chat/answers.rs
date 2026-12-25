use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::question;
use simpleharness_ui::step::{Opens, State, step};

use crate::chat::plan::Folding;
use crate::known::OpenChat;
use crate::story::{Answers, Did, Key};

#[derive(Clone, PartialEq)]
pub struct AnswersLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub answers: Answers,
}

pub struct AnswersLine {
  clock: Clock,
  folding: Folding,
}

impl Component for AnswersLine {
  type Props = AnswersLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      folding: Folding::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AnswersLineProps { chat, key, answers } = ctx.props::<AnswersLineProps>().clone();
    let is_open = self.folding.is_open(&chat, key, answers.works);
    let words = Words::of(ctx);
    let (did, about) = Did::asked(answers.answers.len()).says(&words, &self.clock);
    let dropped = answers.dropped.then(|| words.t("transcript.dropped").to_string());
    let line = step(format!("answers-{key}"), State::Done { after: None }, &did)
      .about(about)
      .result(dropped)
      .opens(Opens::Below { is_open }, self.folding.on_press());
    match is_open {
      true => line.below(question::answers(&Words::of(ctx), &answers.answers)),
      false => line,
    }
  }
}
