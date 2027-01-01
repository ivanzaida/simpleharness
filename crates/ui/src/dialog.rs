mod message;
mod sheet;

use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::color::Color;
use lurq::node::{CursorIcon, Element, FocusGroup};
use lurq::ui::{Dialog, DialogPart, QrCode};

pub(crate) use self::message::draw_message;
pub(crate) use self::sheet::{QUESTION, asks, draw_dialog};
use crate::bar::Bar;
use crate::controls::{focus, symbol};
use crate::dialogs::{self, Dialogs, Opened};
use crate::i18n::Words;
use crate::rows::{card, meant};
use crate::theme::{Radius, Shade, Space, Type};

pub const WIDTH: f32 = 560.0;
pub const NARROW: f32 = 480.0;
const TO_SCAN: f32 = 161.0;
const FROM_EDGE: f32 = 100.0;
/// In a low window it comes nearer to the edge before it gets lower than this.
const HIGH: f32 = 700.0;

/// The focus begins in the first control between heading and buttons, and where there is none on the last of its [`buttons`].
/// What Enter does is said with `opened.on_enter(..)`: lurq's `on_confirm` takes the key from a menu in the dialog, and hears
/// it in a dialog that lies below another.
///
/// With `.dismiss_on_escape(false)` the cross does not close it either.
pub fn dialog<D: dialogs::Dialog>(ctx: &mut Ctx, opened: &Opened<D>, title: &str) -> Dialog {
  let dialogs = Dialogs::<D>::of(ctx);
  let this = opened.clone();
  let window = ctx.window();
  let bar = window.title_bar_inset();
  let high = window.logical_height();
  let room = high - 2.0 * (bar + Space::Section.px());
  let highest = room.min(HIGH.max(high - 2.0 * FROM_EDGE));
  Dialog::new(opened.open().clone())
    .title(title)
    .width(WIDTH)
    .style(DialogPart::Veil, |style| style.background(Color::new(0, 0, 0, 0)))
    .style(DialogPart::Panel, |style| style.max_height(highest))
    .scrollable(true)
    .close_button(true)
    .close_label(&Words::of(ctx).t("common.close"))
    .dismiss_on_veil(false)
    .on_dismiss(move || dialogs.close(&this))
}

/// One without a field: the focus begins on the last of its [`buttons`], which is the white one and does no harm. Say nothing
/// with `opened.on_enter(..)` where something cannot be undone. Enter presses the button that has the focus.
pub fn question<D: dialogs::Dialog>(ctx: &mut Ctx, opened: &Opened<D>, title: &str) -> Dialog {
  dialog(ctx, opened, title).width(NARROW).state(QUESTION, true)
}

/// The white one last.
pub fn buttons(buttons: impl IntoIterator<Item = impl Into<Element>>) -> Row {
  let mut buttons: Vec<Element> = buttons.into_iter().map(Into::into).collect();
  let white = buttons.pop().map(sheet::white);
  Row::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::End)
    .with_children(buttons)
    .with_children(white)
}

pub fn says(text: &str) -> Text {
  Text::new(text).variant(Type::Label.wrapped()).color(Shade::Soft)
}

pub fn to_scan(id: &str, label: &str, text: &str, beside: impl Into<Element>) -> Row {
  let code = QrCode::new(text).label(label).length(TO_SCAN).id(id);
  let beside = Column::new().flex(1.0).min_width(0.0).child(beside);
  Row::new()
    .spacing(Space::Xl)
    .align_items(Alignment::Center)
    .child(Row::new().flex_shrink(0.0).child(code))
    .child(beside)
}

pub fn refused(why: &str) -> Text {
  Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention)
}

pub fn progress(id: &str, of: &str, percent: u64, says: &str) -> Row {
  let bar = Bar {
    id: id.to_owned(),
    of: of.into(),
    percent,
    says: says.into(),
    is_short: false,
  };
  Row::new().child(bar.filling_the_room())
}

/// The path takes as many lines as it needs: two of them can differ only at their ends.
pub fn whole_path(id: &str, name: &str, path: &str, note: &str) -> Row {
  let text = |says: &str| Text::new(says).variant(Type::Label.wrapped());
  Row::new()
    .id(id)
    .describe("a11y_role", "listitem")
    .describe("a11y_name", name)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding_start(Space::Sm)
    .padding_end(Space::Sm)
    .padding_top(Space::Xs)
    .padding_bottom(Space::Xs)
    .child(
      Row::new()
        .flex_shrink(0.0)
        .padding_top(Space::Xxs)
        .child(symbol("folder")),
    )
    .child(
      Row::new()
        .flex(1.0)
        .min_width(0.0)
        .spacing(Space::Xs)
        .align_items(Alignment::Start)
        .child(text(name).nowrap().flex_shrink(0.0))
        .child(text(path).color(Shade::Soft).flex(1.0).min_width(0.0)),
    )
    .child(text(note).color(Shade::Soft).nowrap().flex_shrink(0.0))
}

pub fn choices(label: &str, choices: impl IntoIterator<Item = Element>) -> Column {
  card()
    .focus_group(FocusGroup::both().one_stop(true))
    .describe("a11y_role", "radiogroup")
    .describe("a11y_name", label)
    .with_children(choices)
}

pub fn choice(
  id: &str,
  symbol_name: &'static str,
  name: &str,
  says: &str,
  is_chosen: bool,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  lurq::components::Button::empty()
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .padding(Space::Sm)
    .rounded(Radius::Md)
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .focus_entry(is_chosen)
    .hovered(|style| style.background(Shade::Raised2))
    .focus_visible(|style| style.outline(focus()))
    .describe("a11y_role", "radio")
    .describe("a11y_name", name)
    .describe("a11y_checked", if is_chosen { "true" } else { "false" })
    .child(
      Row::new()
        .flex_shrink(0.0)
        .padding_top(Space::Xxs)
        .child(symbol(symbol_name)),
    )
    .child(meant(name, says))
    .with_children(is_chosen.then(|| {
      Row::new()
        .flex_shrink(0.0)
        .child(symbol("check").size(IconSize::Sm).color(Shade::Text))
    }))
    .on_click(move |_| on_click())
    .id(id)
    .into()
}
