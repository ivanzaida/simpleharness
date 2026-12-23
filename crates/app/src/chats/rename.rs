//! The field in which a chat gets another name.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;

use crate::place::NamedAt;

#[derive(Clone, PartialEq)]
pub struct NameFieldProps {
  pub chat: ChatId,
  pub at: NamedAt,
}

/// It stands in place of the name for as long as `Places::renaming` names this chat and this place.
pub struct NameField;

impl Component for NameField {
  type Props = NameFieldProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
