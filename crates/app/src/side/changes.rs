//! The files that were changed, or are to be.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct ChangesProps {
  pub chat: OpenChat,
  /// The chosen one, by its path as the runner has it.
  pub file: Option<String>,
  /// Not what was changed, but what is asked for with this question.
  pub proposed: Option<u64>,
}

/// The files on top, the chosen one below.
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
