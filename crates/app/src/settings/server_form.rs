//! Adding and changing an MCP server.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct ServerFormProps {
  pub opened: Opened,
  /// By its name. Without one it is a new one.
  pub server: Option<String>,
}

/// A server on the web, or a program on this computer.
pub struct ServerForm;

impl Component for ServerForm {
  type Props = ServerFormProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
