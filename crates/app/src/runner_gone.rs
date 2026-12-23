//! What is said while there is no runner.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct RunnerLineProps {
  pub chat: OpenChat,
}

/// A line above the message box, once it takes long to start the runner again or it cannot be started.
pub struct RunnerLine;

impl Component for RunnerLine {
  type Props = RunnerLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

/// The reason alone in the middle, when the window was opened and there is no runner that it can start.
pub struct RunnerPage;

impl Component for RunnerPage {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
