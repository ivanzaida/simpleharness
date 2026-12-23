//! The models of an account to choose from, with how hard they think. The menu in a chat is made of the same pieces.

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
  /// The account, and what is chosen for it now. Without a model that is the default of its agent.
  pub chosen: With,
  /// Made once, in `create`. It gets the same account with what the person has chosen.
  pub on_choose: Arc<dyn Fn(With) + Send + Sync>,
}

impl PartialEq for ModelMenuProps {
  fn eq(&self, other: &Self) -> bool {
    self.handle == other.handle && self.chosen == other.chosen && Arc::ptr_eq(&self.on_choose, &other.on_choose)
  }
}

/// The menu with the models of one account, at the button of its handle.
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
