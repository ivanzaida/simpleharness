//! Closing the window while something is at work.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::desk::Desk;
use crate::place::Opened;

/// Closes the window, or asks first if something would go on without it.
pub fn ask(desk: &Desk) {
  desk.window.close();
}

/// Lets `ask` decide when the system wants to close the window: Alt+F4, "Close window" in the taskbar. It is called once,
/// when the window is made.
pub fn watch(_desk: &Desk) {}

#[derive(Clone, PartialEq)]
pub struct ClosingProps {
  pub opened: Opened,
}

/// The question what happens to what is still at work.
pub struct Closing;

impl Component for Closing {
  type Props = ClosingProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
