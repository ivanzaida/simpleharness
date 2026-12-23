//! The helpers of a chat, and what one of them does.

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct HelpersProps {
  pub chat: OpenChat,
  /// The chosen one.
  pub helper: Option<u32>,
}

/// The helpers on top, the chosen one below.
pub struct Helpers;

impl Component for Helpers {
  type Props = HelpersProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct HelperTaskProps {
  pub from: Arc<str>,
  pub text: Arc<str>,
}

/// What a helper was told, as it stands above what it did.
pub struct HelperTask;

impl Component for HelperTask {
  type Props = HelperTaskProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
