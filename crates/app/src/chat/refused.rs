//! What the runner has refused in a chat.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct RefusedProps {
  pub chat: OpenChat,
}

/// It stands above the message box until the person closes it.
pub struct Refused;

impl Component for Refused {
  type Props = RefusedProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
