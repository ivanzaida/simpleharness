//! The panes beside a chat, in the frame that all of them have.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct PanesProps {
  pub chat: OpenChat,
}

/// One, or two if one is pinned.
pub struct Panes;

impl Component for Panes {
  type Props = PanesProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
