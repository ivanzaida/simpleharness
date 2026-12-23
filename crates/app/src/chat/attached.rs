//! The pictures that go with a message.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct AttachedProps {
  pub chat: OpenChat,
}

/// They stand above the text in the message box.
pub struct Attached;

impl Component for Attached {
  type Props = AttachedProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
