//! What an agent asks, above the message box.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct AskingProps {
  pub chat: OpenChat,
}

/// The oldest question of the chat, and then the next. Nothing if there is none.
pub struct Asking;

impl Component for Asking {
  type Props = AskingProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
