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
  pub at: usize,
}

pub struct PictureOver;

impl Component for PictureOver {
  type Props = PictureOverProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("picture-over")
  }
}
