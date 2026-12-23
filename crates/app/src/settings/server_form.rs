use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct ServerFormProps {
  pub opened: Opened,
  pub server: Option<String>,
}

pub struct ServerForm;

impl Component for ServerForm {
  type Props = ServerFormProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("server-form")
  }
}
