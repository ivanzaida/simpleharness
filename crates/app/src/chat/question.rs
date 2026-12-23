//! What an agent wants to know, to be answered.

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::Asked;

#[derive(Clone, PartialEq)]
pub struct QuestionCardProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
}

/// What is half answered stays when one looks at another chat.
pub struct QuestionCard;

impl Component for QuestionCard {
  type Props = QuestionCardProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
