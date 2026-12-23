//! Finding a chat by its name.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct SearchProps {
  pub opened: Opened,
}

/// The small box over the window.
pub struct Search;

impl Component for Search {
  type Props = SearchProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
