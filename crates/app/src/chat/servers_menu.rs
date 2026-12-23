//! The tools that are on, and the switches of the servers.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ServersMenuProps {
  pub chat: OpenChat,
}

/// The button under the message box, with its menu.
pub struct ServersMenu;

impl Component for ServersMenu {
  type Props = ServersMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
