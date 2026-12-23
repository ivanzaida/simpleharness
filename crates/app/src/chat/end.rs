//! How a turn broke off, and what helps.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;
use crate::story::{End, Key};

#[derive(Clone, PartialEq)]
pub struct EndLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub end: End,
}

/// Only that of the last turn has buttons.
pub struct EndLine;

impl Component for EndLine {
  type Props = EndLineProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
