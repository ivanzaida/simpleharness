//! How much an agent may do without asking.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ModeMenuProps {
  pub chat: OpenChat,
}

/// The button under the message box, with its menu.
pub struct ModeMenu;

impl Component for ModeMenu {
  type Props = ModeMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
