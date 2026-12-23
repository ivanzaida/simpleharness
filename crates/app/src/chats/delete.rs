//! The question before a chat is deleted.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct DeleteChatProps {
  pub opened: Opened,
  pub chat: ChatId,
}

/// It says what still runs there and is stopped.
pub struct DeleteChat;

impl Component for DeleteChat {
  type Props = DeleteChatProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
