//! The commands in the background, and what one of them prints.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct TasksProps {
  pub chat: OpenChat,
  /// The chosen one.
  pub task: Option<u32>,
}

/// The commands on top, the chosen one below.
pub struct Tasks;

impl Component for Tasks {
  type Props = TasksProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
