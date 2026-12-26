use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Text;
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use super::small_box::{buttons, card, over_the_page};
use crate::controls::{main, quiet};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Space, Type};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uses {
  Agent(Arc<str>),
  Several,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
  Close,
  Keep,
}

/// It needs what it fills to have a height, and takes the focus as it comes.
#[derive(Clone)]
pub struct InUse {
  pub uses: Uses,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl PartialEq for InUse {
  fn eq(&self, other: &Self) -> bool {
    self.uses == other.uses && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<InUse> for Element {
  fn from(in_use: InUse) -> Self {
    Element::component_keyed::<Asks>("browser-in-use", in_use)
  }
}

struct Asks {
  keep: ElementRef,
  keys: Keys,
}

impl Component for Asks {
  type Props = InUse;

  fn create(ctx: &mut Ctx) -> Self {
    let keep = ElementRef::new();
    ctx.focus(&keep);
    Self {
      keep,
      keys: Keys::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let InUse { uses, on_press } = ctx.props::<InUse>().clone();
    let words = Words::of(ctx);
    let says = match &uses {
      Uses::Agent(agent) => words.t_args("browser.in_use.uses", [("agent", written_out(agent))]),
      Uses::Several => words.t("browser.in_use.several"),
    };
    let once = |id: &str, answer: Answer| {
      let on_press = on_press.clone();
      self.keys.presses().once(id, move || on_press(answer))
    };
    let close = quiet(&words.t("browser.in_use.close"))
      .size(ButtonSize::Sm)
      .id("browser-close-anyway")
      .on_click(once("browser-close-anyway", Answer::Close));
    let keep = main(&words.t("browser.in_use.keep"))
      .size(ButtonSize::Sm)
      .id("browser-keep-open")
      .ref_element(self.keep.clone())
      .on_click(once("browser-keep-open", Answer::Keep));
    let on_key = {
      let (keys, on_press) = (self.keys.clone(), on_press.clone());
      move |event: KeyboardEvent| {
        if event.key == "Escape" && event.focus_within && !keys.is_held() {
          event.stop_propagation();
          event.prevent_default();
          on_press(Answer::Keep);
        }
      }
    };
    let card = card("browser-in-use", says.clone())
      .on_key_down(on_key)
      .child(Text::new(&says).variant(Type::Label.wrapped()))
      .child(buttons([close, keep].map(Element::from)));
    over_the_page().padding(Space::Lg).child(card)
  }
}
