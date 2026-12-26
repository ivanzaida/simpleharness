use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::visible::written_out;

use super::in_use::Answer;
use super::small_box::{buttons, card, over_the_page};
use crate::controls::{main, quiet};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::theme::{Shade, Space, Type};

/// It needs what it fills to have a height.
#[derive(Clone)]
pub struct LeftBehind {
  pub project: Arc<str>,
  /// The focus goes into it when this is another number than before, also as it comes, unless that is 0.
  pub asks_for_focus: u64,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl PartialEq for LeftBehind {
  fn eq(&self, other: &Self) -> bool {
    (&self.project, self.asks_for_focus) == (&other.project, other.asks_for_focus)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<LeftBehind> for Element {
  fn from(left: LeftBehind) -> Self {
    Element::component_keyed::<Drawn>("browser-left-behind", left)
  }
}

struct Drawn {
  keep: ElementRef,
  asked: Ref<u64>,
}

impl Component for Drawn {
  type Props = LeftBehind;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      keep: ElementRef::new(),
      asked: ctx.create_ref(0),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LeftBehind {
      project,
      asks_for_focus,
      on_press,
    } = ctx.props::<LeftBehind>().clone();
    if self.asked.get() != asks_for_focus {
      self.asked.set(asks_for_focus);
      if asks_for_focus != 0 {
        ctx.focus(&self.keep);
      }
    }
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let title = words.t_args("browser.left_behind.title", [("project", written_out(&project))]);
    let once = |id: &str, answer: Answer| {
      let on_press = on_press.clone();
      keys.presses().once(id, move || on_press(answer))
    };
    let close = quiet(&words.t("browser.left_behind.close"))
      .size(ButtonSize::Sm)
      .id("browser-close-left-behind")
      .on_click(once("browser-close-left-behind", Answer::Close));
    let keep = main(&words.t("browser.left_behind.keep"))
      .size(ButtonSize::Sm)
      .id("browser-keep-left-behind")
      .ref_element(self.keep.clone())
      .on_click(once("browser-keep-left-behind", Answer::Keep));
    let on_key = {
      let (keys, on_press) = (keys.clone(), on_press.clone());
      move |event: KeyboardEvent| {
        let is_plain = !(event.ctrl || event.alt || event.shift || event.meta);
        let is_main = event.key == "Enter" && is_plain && !event.focus_takes_enter;
        if (event.key == "Escape" || is_main) && event.focus_within && !keys.is_held() {
          event.stop_propagation();
          event.prevent_default();
          on_press(Answer::Keep);
        }
      }
    };
    let text = |text: &str, shade: Shade| Text::new(text).variant(Type::Label.wrapped()).color(shade);
    let says = Column::new()
      .spacing(Space::Xxs)
      .child(text(&title, Shade::Text))
      .child(text(&words.t("browser.left_behind.says"), Shade::Soft));
    let card = card("browser-left-behind", title)
      .child(says)
      .child(buttons([close, keep].map(Element::from)));
    over_the_page()
      .focusable(true)
      .padding(Space::Lg)
      .on_key_down(on_key)
      .child(card)
  }
}
