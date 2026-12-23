//! The project of a chat, to choose in a new one.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ProjectMenuProps {
  pub chat: OpenChat,
}

/// The button under the message box, with its menu.
pub struct ProjectMenu;

impl Component for ProjectMenu {
  type Props = ProjectMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
