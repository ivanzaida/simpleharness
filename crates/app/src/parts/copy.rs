//! The button that copies.

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;

use crate::desk::Desk;
use crate::parts::controls::icon_button;
use crate::signals::set;

/// How long it says that it has copied.
const SAYS_SO: Duration = Duration::from_secs(2);

/// Copies this text. It is what stands on the screen, for whoever copies a command has read that one.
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
  desk: Desk,
  has_copied: Signal<bool>,
  forgets: lurq::app::ctx::Timeout,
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
      desk: Desk::of(ctx),
      has_copied,
      forgets,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Copies { id, text } = ctx.props::<Copies>().clone();
    let (symbol, label) = match self.has_copied.get() {
      true => ("check", "Copied"),
      false => ("copy", "Copy"),
    };
    let (desk, has_copied, forgets) = (self.desk.clone(), self.has_copied.clone(), self.forgets.clone());
    icon_button(symbol, label)
      .id(id)
      .on_click(move |_| {
        desk.window.copy_to_clipboard(&*text);
        set(&has_copied, true);
        forgets.restart();
      })
      .mount(ctx)
  }
}
