//! The agents and their accounts.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Opened;

/// What each account is at, and what helps it.
pub struct AgentsPage;

impl Component for AgentsPage {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct RemoveAccountProps {
  pub opened: Opened,
  /// By its id.
  pub account: String,
}

/// The question before an account is removed.
pub struct RemoveAccount;

impl Component for RemoveAccount {
  type Props = RemoveAccountProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
