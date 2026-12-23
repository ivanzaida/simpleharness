//! A model that does not answer.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::{Key, Unanswered};

#[derive(Clone, PartialEq)]
pub struct UnansweredLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub unanswered: Unanswered,
}

/// It stands in place of the step at work.
pub struct UnansweredLine;

impl Component for UnansweredLine {
  type Props = UnansweredLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
