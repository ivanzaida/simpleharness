use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::Dialog;

use crate::controls::{focus, symbol};
use crate::dialogs::{self, Dialogs, Opened};
use crate::theme::{Radius, Shade, Space, Type};

pub const WIDTH: f32 = 560.0;

/// What Enter does is said with `opened.on_enter(..)`. lurq's `on_confirm` takes the key from a menu in the dialog, and
/// hears it in a dialog that lies below another.
pub fn dialog<D: dialogs::Dialog>(ctx: &mut Ctx, opened: &Opened<D>, title: &str) -> Dialog {
  let dialogs = Dialogs::<D>::of(ctx);
  let this = opened.clone();
  Dialog::new(opened.open().clone())
    .title(title)
    .width(WIDTH)
    .scrollable(true)
    .dismiss_on_veil(false)
    .on_dismiss(move || dialogs.close(&this))
}

pub fn buttons(buttons: impl IntoIterator<Item = impl Into<Element>>) -> Row {
  Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::End)
    .with_children(buttons)
}

pub fn says(text: &str) -> Text {
  Text::new(text).variant(Type::Body.wrapped())
}

pub fn refused(why: &str) -> Text {
  Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention)
}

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
