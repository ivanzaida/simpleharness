use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::messages::With;
use simpleharness_ui::menu::Handle;


#[derive(Clone)]
pub struct ModelMenuProps {
  pub handle: Handle,
  pub chosen: With,
  /// Made once, in `create`: a new one in each `render` would render the menu each time.
  pub on_choose: Arc<dyn Fn(With) + Send + Sync>,
}

impl PartialEq for ModelMenuProps {
  fn eq(&self, other: &Self) -> bool {
    self.handle == other.handle && self.chosen == other.chosen && Arc::ptr_eq(&self.on_choose, &other.on_choose)
  }
}

pub struct ModelMenu;

impl Component for ModelMenu {
  type Props = ModelMenuProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
