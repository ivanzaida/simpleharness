//! What an agent has asked, and what was answered.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::{Answers, Key};

#[derive(Clone, PartialEq)]
pub struct AnswersLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub answers: Answers,
}

/// It is open while its turn goes on, and then folds to one line.
pub struct AnswersLine;

impl Component for AnswersLine {
  type Props = AnswersLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
