use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::question;
use simpleharness_ui::step::{Opens, State, Word, step};
use simpleharness_ui::words;

use crate::chat::plan::Folding;
use crate::known::OpenChat;
use crate::story::{Answers, Key};

#[derive(Clone, PartialEq)]
pub struct AnswersLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub answers: Answers,
}

pub struct AnswersLine {
  folding: Folding,
}

impl Component for AnswersLine {
  type Props = AnswersLineProps;

  fn create(_: &mut Ctx) -> Self {
    Self {
      folding: Folding::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AnswersLineProps { chat, key, answers } = ctx.props::<AnswersLineProps>().clone();
    let is_open = self.folding.is_open(&chat, key, answers.works);
    let many = words::count(answers.answers.len(), "question", "questions");
    let line = step(format!("answers-{key}"), State::Done { after: None }, "Asked")
      .about([Word::Plain(many)])
      .result(answers.dropped.then(|| "closed without an answer".to_owned()))
      .opens(Opens::Below { is_open }, self.folding.on_press());
    match is_open {
      true => line.below(question::answers(&Words::of(ctx), &answers.answers)),
      false => line,
    }
  }
}
