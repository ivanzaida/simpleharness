use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::Line;

#[derive(Clone, PartialEq)]
pub struct StepLineProps {
  pub chat: OpenChat,
  pub line: Arc<Line>,
}

pub struct StepLine;

impl Component for StepLine {
  type Props = StepLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
