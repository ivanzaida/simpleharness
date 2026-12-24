use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::app::theme::IconSize;
use lurq::app::window::WindowHandle;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::ButtonPart;

use crate::controls::icon_button;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::signals::set;
use crate::theme::{Shade, height};
use crate::under_message::button_under_message;

const SAYS_SO: Duration = Duration::from_secs(2);

/// Give it the text as it stands on the screen: whoever copies a command has read that one.
pub fn copy(id: &str, text: Arc<str>) -> Element {
  let copies = Copies {
    id: id.into(),
    text,
    under_message: None,
  };
  Element::component_keyed::<CopyButton>(copies.id.clone(), copies)
}

/// `says` is for whoever listens, for whom all the buttons of a chat would copy the same.
pub(crate) fn copy_under_message(id: Arc<str>, text: Arc<str>, says: Arc<str>) -> Element {
  let copies = Copies {
    id,
    text,
    under_message: Some(says),
  };
  Element::component_keyed::<CopyButton>(copies.id.clone(), copies)
}

#[derive(Clone, PartialEq)]
struct Copies {
  id: Arc<str>,
  text: Arc<str>,
  under_message: Option<Arc<str>>,
}

struct CopyButton {
  window: WindowHandle,
  has_copied: Signal<bool>,
  forgets: Timeout,
}

impl Component for CopyButton {
  type Props = Copies;

  fn create(ctx: &mut Ctx) -> Self {
    let has_copied = ctx.signal(false);
    let forgets = {
      let has_copied = has_copied.clone();
      ctx.create_timeout(SAYS_SO, move || set(&has_copied, false))
    };
    Self {
      window: ctx
        .use_context::<WindowHandle>()
        .expect("the outermost component provides what is around the page"),
      has_copied,
      forgets,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Copies {
      id,
      text,
      under_message,
    } = ctx.props::<Copies>().clone();
    let (words, has_just_copied) = (Words::of(ctx), self.has_copied.get());
    let (symbol, label) = match has_just_copied {
      true => ("check", words.t("copy.copied")),
      false => ("copy", words.t("copy.copy")),
    };
    let (window, has_copied, forgets) = (self.window.clone(), self.has_copied.clone(), self.forgets.clone());
    let copies = Keys::of(ctx).presses().once(&id, move || {
      window.copy_to_clipboard(&*text);
      set(&has_copied, true);
      forgets.restart();
    });
    let button = match under_message {
      Some(says) => button_under_message(symbol, if has_just_copied { &label } else { &says }, &label),
      None => icon_button(symbol, &label)
        .style(ButtonPart::Root, |part| part.square(height::PANE_BUTTON))
        .style(ButtonPart::Icon, |part| {
          part.square(IconSize::Sm).foreground(Shade::Soft)
        }),
    };
    button.id(id).on_click(copies).mount(ctx)
  }
}
