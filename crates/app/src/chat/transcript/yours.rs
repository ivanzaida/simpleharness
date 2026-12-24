use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::chat::your_message;

use super::ALL;
use super::reading::Reading;
use crate::known::{Fold, OpenChat};
use crate::story::Key;

#[derive(Clone, PartialEq)]
pub struct YoursProps {
  pub chat: OpenChat,
  pub key: Key,
  pub text: Arc<str>,
}

pub struct Yours {
  fold: Signal<Fold>,
  element: ElementRef,
  on_fold: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Yours {
  type Props = YoursProps;

  fn create(ctx: &mut Ctx) -> Self {
    let YoursProps { chat, key, .. } = ctx.props::<YoursProps>().clone();
    let (fold, element) = (chat.fold(key), ElementRef::new());
    let on_fold = {
      let (fold, element) = (fold.clone(), element.clone());
      let reading = ctx.use_context::<Reading>();
      Arc::new(move || {
        let was_open = fold.get_untracked() == Fold::Open;
        match &reading {
          Some(reading) if was_open => reading.folds(&element),
          Some(reading) => reading.opens(&element),
          None => {}
        }
        fold.set(if was_open { Fold::Folded } else { Fold::Open });
      })
    };
    Self { fold, element, on_fold }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let YoursProps { key, text, .. } = ctx.props::<YoursProps>().clone();
    let is_open = self.fold.get() == Fold::Open;
    let message = your_message(&format!("message-{key}"), &text, is_open, self.on_fold.clone());
    Column::new()
      .width(ALL)
      .ref_element(self.element.clone())
      .child(message)
  }
}
