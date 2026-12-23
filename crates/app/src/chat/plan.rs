//! The plan of an agent.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::{Key, Plan};

#[derive(Clone, PartialEq)]
pub struct PlanLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub plan: Plan,
}

/// It is open while its agent works, and then folds to one line.
pub struct PlanLine;

impl Component for PlanLine {
  type Props = PlanLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
