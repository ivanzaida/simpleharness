//! What one wants to know about a chat, a card for each thing.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct DetailsProps {
  pub chat: OpenChat,
}

/// A card is there only when it has something to show.
pub struct Details;

impl Component for Details {
  type Props = DetailsProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
