//! What counts for one project.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

#[derive(Clone, PartialEq)]
pub struct ProjectPageProps {
  /// It names the project.
  pub folder: String,
}

/// Each change counts at once.
pub struct ProjectPage;

impl Component for ProjectPage {
  type Props = ProjectPageProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
