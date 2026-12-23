use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ChangesProps {
  pub chat: OpenChat,
  pub file: Option<String>,
  /// The number of a question: then its change is shown, which is not made yet, and not what was changed.
  pub proposed: Option<u64>,
}

pub struct Changes;

impl Component for Changes {
  type Props = ChangesProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
