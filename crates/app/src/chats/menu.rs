//! The menu of a chat: rename, archive, delete.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::menu::Handle;

use crate::place::NamedAt;

#[derive(Clone, PartialEq)]
pub struct ChatMenuProps {
  pub chat: ChatId,
  /// Of the button that it stands at, or of the row for a press with the right button.
  pub handle: Handle,
  /// Where the name is changed if the person wants to.
  pub at: NamedAt,
}

/// It is the same wherever it is opened.
pub struct ChatMenu;

impl Component for ChatMenu {
  type Props = ChatMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
