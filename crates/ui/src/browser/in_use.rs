use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::visible::written_out;

use crate::close_question::{Answers, Asked, Choice, CloseQuestion};
use crate::i18n::Words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
  Close,
  Keep,
}

/// It needs what it fills to have a height, and takes the focus as it comes.
#[derive(Clone)]
pub struct InUse {
  pub agent: Arc<str>,
  /// The focus goes into it again when this is another number than before.
  pub asks_for_focus: u64,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl PartialEq for InUse {
  fn eq(&self, other: &Self) -> bool {
    (&self.agent, self.asks_for_focus) == (&other.agent, other.asks_for_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<InUse> for Element {
  fn from(in_use: InUse) -> Self {
    Element::component_keyed::<Asks>("browser-in-use", in_use)
  }
}

struct Asks(CloseQuestion);

impl Component for Asks {
  type Props = InUse;

  fn create(ctx: &mut Ctx) -> Self {
    Self(CloseQuestion::create(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let InUse {
      agent,
      asks_for_focus,
      on_press,
    } = ctx.props::<InUse>().clone();
    let words = Words::of(ctx);
    let close = Choice {
      id: "browser-close-anyway",
      says: words.t("browser.in_use.close"),
      answer: Answer::Close,
      is_main: false,
    };
    let keep = Choice {
      id: "browser-keep-open",
      says: words.t("browser.in_use.keep"),
      answer: Answer::Keep,
      is_main: true,
    };
    let asked = Asked {
      id: "browser-in-use",
      says: words.t_args("browser.in_use.uses", [("agent", written_out(&agent))]),
      answers: Answers::Beside([close, keep]),
      keeps: Answer::Keep,
      asks_for_focus,
      on_press,
    };
    self.0.drawn(ctx, asked)
  }
}
