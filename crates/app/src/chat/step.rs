//! A step with what stands below it when it is open.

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
  /// One that says a step.
  pub line: Arc<Line>,
}

/// It opens and folds, and follows what a command prints while it is open.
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
