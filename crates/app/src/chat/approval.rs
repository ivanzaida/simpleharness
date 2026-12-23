//! What an agent wants to do, to be allowed or denied.

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::Asked;

#[derive(Clone, PartialEq)]
pub struct ApprovalRowProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
}

/// All of it can be read before it can be allowed.
pub struct ApprovalRow;

impl Component for ApprovalRow {
  type Props = ApprovalRowProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
