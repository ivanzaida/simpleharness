//! What stands under the message box: project, account, mode and tools.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct UnderBoxProps {
  pub chat: OpenChat,
}

/// One row, which gets shorter before anything in it is cut.
pub struct UnderBox;

impl Component for UnderBox {
  type Props = UnderBoxProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
