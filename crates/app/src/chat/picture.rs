//! A picture over the window, with the others that belong to it.

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;
use crate::place::Seen;

#[derive(Clone, PartialEq)]
pub struct PictureOverProps {
  pub opened: Opened,
  pub pictures: Arc<[Seen]>,
  /// Which of them it begins with.
  pub at: usize,
}

/// Esc, the cross and a press beside it close it.
pub struct PictureOver;

impl Component for PictureOver {
  type Props = PictureOverProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
