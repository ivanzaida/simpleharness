use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step;

use crate::known::OpenChat;
use crate::story::{Key, Unanswered};

#[derive(Clone, PartialEq)]
pub struct UnansweredLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub unanswered: Unanswered,
}

pub struct UnansweredLine;

impl Component for UnansweredLine {
  type Props = UnansweredLineProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let UnansweredLineProps { key, unanswered, .. } = ctx.props::<UnansweredLineProps>();
    let Unanswered { attempt, of, at } = *unanswered;
    step::unanswered(&Words::of(ctx), Some(at), Some((attempt, of))).id(format!("unanswered-{key}"))
  }
}
