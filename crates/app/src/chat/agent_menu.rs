//! Which agent, model and effort the next message goes with.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct AgentMenuProps {
  pub chat: OpenChat,
}

/// The button in the message box, with its menu.
pub struct AgentMenu;

impl Component for AgentMenu {
  type Props = AgentMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
