//! The page of a chat that has not begun.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct NewChatProps {
  pub chat: OpenChat,
}

/// It has the message box in it, and what stands under that.
pub struct NewChat;

impl Component for NewChat {
  type Props = NewChatProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
