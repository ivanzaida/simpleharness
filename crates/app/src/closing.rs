use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::desk::Desk;
use crate::place::Opened;

pub fn ask(desk: &Desk) {
  desk.window.close();
}

pub fn watch(_desk: &Desk) {}

#[derive(Clone, PartialEq)]
pub struct ClosingProps {
  pub opened: Opened,
}

pub struct Closing;

impl Component for Closing {
  type Props = ClosingProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("closing")
  }
}
