//! A file of the project, to be read.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct FileProps {
  pub chat: OpenChat,
  pub path: String,
}

/// With the numbers of its lines, or as a picture.
pub struct File;

impl Component for File {
  type Props = FileProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
