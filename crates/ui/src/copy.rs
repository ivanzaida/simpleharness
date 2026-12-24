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

const SAYS_SO: Duration = Duration::from_secs(2);

/// Give it the text as it stands on the screen: whoever copies a command has read that one.
pub fn copy(id: &str, text: Arc<str>) -> Element {
  let copies = Copies { id: id.into(), text };
  Element::component_keyed::<CopyButton>(copies.id.clone(), copies)
}

#[derive(Clone, PartialEq)]
struct Copies {
  id: Arc<str>,
  text: Arc<str>,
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
    let Copies { id, text } = ctx.props::<Copies>().clone();
    let words = Words::of(ctx);
    let (symbol, label) = match self.has_copied.get() {
      true => ("check", words.t("copy.copied")),
      false => ("copy", words.t("copy.copy")),
    };
    let (window, has_copied, forgets) = (self.window.clone(), self.has_copied.clone(), self.forgets.clone());
    let copies = Keys::of(ctx).presses().once(&id, move || {
      window.copy_to_clipboard(&*text);
      set(&has_copied, true);
      forgets.restart();
    });
    icon_button(symbol, &label)
      .id(id)
      .style(ButtonPart::Root, |part| part.square(height::PANE_BUTTON))
      .style(ButtonPart::Icon, |part| {
        part.square(IconSize::Sm).foreground(Shade::Soft)
      })
      .on_click(copies)
      .mount(ctx)
  }
}
