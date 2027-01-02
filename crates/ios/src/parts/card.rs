use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::theme::Shade;

use super::ALL;
use super::buttons::small;
use crate::look::{GROUP, MARGIN, Size, wrapped};

pub struct Card<'a> {
  pub id: &'a str,
  pub says: &'a str,
  pub shade: Shade,
  pub is_in_a_sheet: bool,
}

impl Card<'_> {
  pub fn only_says(self) -> Element {
    self.with(None)
  }

  pub fn offers(self, id: &str, says: &str, on_click: impl Fn() + Send + Sync + 'static) -> Element {
    let ground = if self.is_in_a_sheet {
      Shade::Raised
    } else {
      Shade::Raised2
    };
    let button = small(id, says, ground, on_click);
    self.with(Some(button))
  }

  fn with(self, button: Option<Element>) -> Element {
    let ground = if self.is_in_a_sheet {
      Shade::Raised2
    } else {
      Shade::Raised
    };
    let says = wrapped(self.says, Size::Subhead, self.shade).flex(1.0).min_width(0.0);
    let right = if button.is_some() { 12.0 } else { MARGIN };
    Row::new()
      .id(self.id)
      .width(ALL)
      .padding_vertical(12.0)
      .padding_left(MARGIN)
      .padding_right(right)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .rounded(GROUP)
      .background(ground)
      .child(says)
      .with_children(button)
      .into()
  }
}
