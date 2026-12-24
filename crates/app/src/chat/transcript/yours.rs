use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::chat::your_message;

use super::reading::Reading;
use crate::desk::Desk;
use crate::known::{Fold, OpenChat};
use crate::place::Pane;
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
  on_file: Arc<dyn Fn(&str) + Send + Sync>,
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
    let desk = Desk::of(ctx);
    Self {
      fold,
      element,
      on_fold,
      on_file: Arc::new(move |path| desk.side.open(Pane::File { path: path.to_owned() })),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let YoursProps { key, text, .. } = ctx.props::<YoursProps>().clone();
    let is_open = self.fold.get() == Fold::Open;
    let (on_fold, on_file) = (self.on_fold.clone(), self.on_file.clone());
    let message = your_message(&format!("message-{key}"), &text, is_open, on_fold, on_file);
    Column::new().ref_element(self.element.clone()).child(message)
  }
}
