use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::app::theme::ShadowStyle;
use lurq::components::{Column, Row, Text};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use super::ALL;
use crate::controls::{edge, main, quiet};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Radius, Shade, Space, Type};

const WIDEST: f32 = 360.0;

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

/// It lies over the page and dims it, and needs what it fills to have a height. It takes the focus as it comes.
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
    let card = Column::new()
      .id("browser-in-use")
      .max_width(WIDEST)
      .padding(Space::Lg)
      .spacing(Space::Md)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border(edge(Shade::Edge))
      .box_shadow(ShadowStyle::Md)
      .describe("a11y_role", "alertdialog")
      .describe("a11y_name", says.clone())
      .on_key_down(on_key)
      .child(Text::new(&says).variant(Type::Label.wrapped()))
      .child(
        Row::new()
          .width(ALL)
          .spacing(Space::Sm)
          .justify(Justify::End)
          .child(close)
          .child(keep),
      );
    Column::new()
      .absolute(0.0, 0.0, ALL, ALL)
      .padding(Space::Lg)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .background(Shade::Scrim)
      .child(card)
  }
}
