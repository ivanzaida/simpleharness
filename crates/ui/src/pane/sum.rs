use std::sync::Arc;

use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::changes::Lines;

use super::{ALL, in_one_line};
use crate::rows::{changed, cut};
use crate::theme::{Space, Type, height};

const HIGH: f32 = Space::Sm.px() + height::ROW;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum {
  pub note: Option<Arc<str>>,
  pub lines: Option<Lines>,
}

impl Sum {
  /// Without anything to say it takes no room.
  pub(super) fn drawn(&self) -> Option<Element> {
    let note = self.note.as_deref().filter(|note| !note.is_empty());
    let lines = self.lines.filter(|lines| lines.added + lines.removed > 0);
    if note.is_none() && lines.is_none() {
      return None;
    }
    let note = note.map(|note| cut(&in_one_line(note), Type::Label).detail());
    let note = Row::new().flex(1.0).min_width(0.0).with_children(note);
    let lines = lines.map(|lines| Row::new().flex_shrink(0.0).child(changed(lines)));
    let drawn = Row::new()
      .width(ALL)
      .height(HIGH)
      .flex_shrink(0.0)
      .padding_top(Space::Sm)
      .padding_horizontal(Space::Lg)
      .spacing(Space::Sm)
      .justify(Justify::SpaceBetween)
      .align_items(Alignment::Center)
      .child(note)
      .with_children(lines);
    Some(drawn.into())
  }
}
