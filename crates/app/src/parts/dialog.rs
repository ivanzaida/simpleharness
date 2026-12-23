//! Dialogs. `Dialogs::open` in `place.rs` opens one, and `dialogs.rs` shows the component that belongs to it.

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::Dialog;

use crate::desk::Desk;
use crate::parts::controls::{focus, symbol};
use crate::place::Opened;
use crate::theme::{Radius, Shade, Space, Type};

/// How wide a dialog is.
pub const WIDTH: f32 = 560.0;

/// A dialog with its heading and its cross. What stands in it comes with `.child(..)` and scrolls when it is too long, and
/// its buttons with `.footer(buttons(..))`. What Enter does in it is said with `opened.on_enter(..)`, and not with lurq's
/// `on_confirm`: why is said in `keys.rs`. Esc, the cross and `Dialogs::close` close it.
pub fn dialog(ctx: &mut Ctx, opened: &Opened, title: &str) -> Dialog {
  let dialogs = Desk::of(ctx).dialogs.clone();
  let this = opened.clone();
  Dialog::new(opened.open().clone())
    .title(title)
    .width(WIDTH)
    .scrollable(true)
    .dismiss_on_veil(false)
    .on_dismiss(move || dialogs.close(&this))
}

/// The buttons of a dialog, the main one last.
pub fn buttons(buttons: impl IntoIterator<Item = impl Into<Element>>) -> Row {
  Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::End)
    .with_children(buttons)
}

/// What a dialog says or asks, in a line or a few.
pub fn says(text: &str) -> Text {
  Text::new(text).variant(Type::Body.wrapped())
}

/// Why the runner did not do what the dialog wanted.
pub fn refused(why: &str) -> Text {
  Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention)
}

/// One of several things to choose from in a dialog, such as an agent.
pub fn choice(
  id: &str,
  symbol_name: &'static str,
  name: &str,
  says: &str,
  is_chosen: bool,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let words = Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Xs)
    .child(Text::new(name).variant(Type::Label))
    .child(Text::new(says).variant(Type::Caption.wrapped()).color(Shade::Soft));
  lurq::components::Button::empty()
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding(Space::Sm)
    .rounded(Radius::Md)
    .tab_index(0)
    .focus_visible(|style| style.outline(focus()))
    .describe("a11y_role", "radio")
    .describe("a11y_name", name)
    .describe("a11y_checked", if is_chosen { "true" } else { "false" })
    .child(symbol(symbol_name))
    .child(words)
    .with_children(is_chosen.then(|| symbol("check")))
    .on_click(move |_| on_click())
    .id(id)
    .into()
}
