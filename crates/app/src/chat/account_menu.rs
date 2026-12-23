//! Which account the next message goes with.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct AccountMenuProps {
  pub chat: OpenChat,
}

/// The button under the message box, with its menu.
pub struct AccountMenu;

impl Component for AccountMenu {
  type Props = AccountMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
