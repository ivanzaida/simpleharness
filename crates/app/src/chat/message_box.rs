//! Where a message is written, and sent or stopped.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct MessageBoxProps {
  pub chat: OpenChat,
}

/// It has the focus when a chat is opened.
pub struct MessageBox;

impl Component for MessageBox {
  type Props = MessageBoxProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
