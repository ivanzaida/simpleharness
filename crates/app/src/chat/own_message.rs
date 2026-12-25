use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::own_message;

use super::transcript::reading::Reading;
use crate::known::{Fold, OpenChat};
use crate::story::{Key, OwnMessage};

#[derive(Clone, PartialEq)]
pub struct OwnMessageLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub own: OwnMessage,
}

pub struct OwnMessageLine {
  fold: Signal<Fold>,
  element: ElementRef,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for OwnMessageLine {
  type Props = OwnMessageLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let OwnMessageLineProps { chat, key, .. } = ctx.props::<OwnMessageLineProps>().clone();
    let (fold, element) = (chat.fold(key), ElementRef::new());
    let on_press = {
      let (fold, element, reading) = (fold.clone(), element.clone(), ctx.use_context::<Reading>());
      Arc::new(move || {
        if let Some(reading) = &reading {
          reading.opens(&element);
        }
        fold.update(|fold| {
          *fold = match fold {
            Fold::Open => Fold::Folded,
            Fold::AsItBegins | Fold::Folded => Fold::Open,
          }
        });
      })
    };
    Self {
      fold,
      element,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OwnMessageLineProps { key, own, .. } = ctx.props::<OwnMessageLineProps>().clone();
    let own = own_message::OwnMessage {
      id: format!("own-message-{key}").into(),
      agent: own.by.agent.into(),
      words: own.text,
      one_of: own.by.one_of,
      went_at_in_ms: own.at_in_ms,
      is_open: self.fold.get() == Fold::Open,
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(Dimension::Pct(100.0))
      .overflow_visible()
      .ref_element(self.element.clone())
      .child(Element::from(own))
  }
}
