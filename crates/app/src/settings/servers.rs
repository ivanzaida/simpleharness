//! The MCP servers, and the built-in tools.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

/// What each server is at, and what it offers.
pub struct ServersPage;

impl Component for ServersPage {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct RemoveServerProps {
  pub opened: Opened,
  /// By its name.
  pub server: String,
}

/// The question before a server is removed.
pub struct RemoveServer;

impl Component for RemoveServer {
  type Props = RemoveServerProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
