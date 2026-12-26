use std::sync::Arc;

use lurq::app::theme::ShadowStyle;
use lurq::components::{Column, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;

use super::ALL;
use crate::controls::edge;
use crate::theme::{Radius, Shade, Space};

const WIDEST: f32 = 360.0;

pub(super) fn card(id: &'static str, name: Arc<str>) -> Column {
  Column::new()
    .id(id)
    .max_width(WIDEST)
    .padding(Space::Lg)
    .spacing(Space::Md)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .border(edge(Shade::Edge))
    .box_shadow(ShadowStyle::Md)
    .describe("a11y_role", "alertdialog")
    .describe("a11y_name", name)
}

/// The white one last.
pub(super) fn buttons(buttons: impl IntoIterator<Item = Element>) -> Row {
  Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .justify(Justify::End)
    .with_children(buttons)
}

pub(super) fn over_the_page() -> Column {
  Column::new()
    .absolute(0.0, 0.0, ALL, ALL)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .background(Shade::Scrim)
}
