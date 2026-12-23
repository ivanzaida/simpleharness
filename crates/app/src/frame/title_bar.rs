//! The bar on top: the way back, the chat with its menu, changes and details, and the buttons of the window.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

/// It is 44 high, and one drags the window by it.
pub struct TitleBar;

impl Component for TitleBar {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("title-bar")
  }
}
