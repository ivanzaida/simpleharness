//! What was said and done, from the first line to the one that is being written.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct TranscriptProps {
  pub chat: OpenChat,
  /// By its number.
  pub helper: Option<u32>,
}

/// The lines of a chat, or in the pane for helpers those of one of its helpers.
pub struct Transcript;

impl Component for Transcript {
  type Props = TranscriptProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
