use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{Size, symbol, wrapped};
use crate::parts::ALL;
use crate::parts::buttons::{only_words, prominent};
use crate::phone::Phone;
use crate::stubs::Stub;

const SIDE: f32 = 32.0;
const UNDER: f32 = 12.0;

pub struct Connect;

impl Component for Connect {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let [scan, address] = std::array::from_fn(|_| ctx.navigator());
    let buttons = [
      prominent("scan", &words.t("connect.scan"), move || {
        if let Some(navigator) = &scan {
          navigator.push("/scan");
        }
      }),
      only_words("address", &words.t("connect.by_hand"), move || {
        Stub::Address.stands_in();
        if let Some(navigator) = &address {
          navigator.push("/not-found");
        }
      }),
    ];
    let says = Says {
      symbol: ("monitor-smartphone", 64.0),
      title: words.t("connect.title"),
      text: words.t("connect.text"),
    };
    alone(ctx, says, 150.0, buttons)
  }
}

pub struct Says {
  pub symbol: (&'static str, f32),
  pub title: Arc<str>,
  pub text: Arc<str>,
}

fn centred(text: Text) -> Text {
  text.width(ALL).text_align(TextAlign::Center)
}

/// `over` is from the lower edge of the status bar.
pub fn alone(ctx: &mut Ctx, says: Says, over: f32, buttons: [Element; 2]) -> Element {
  let safe = ctx.safe_area();
  let (name, size) = says.symbol;
  let words = Column::new()
    .width(ALL)
    .padding_top(safe.top + over)
    .spacing(12.0)
    .align_items(Alignment::Center)
    .child(symbol(name).size(size).color(Shade::Soft))
    .child(Row::new().height(0.0))
    .child(centred(wrapped(&says.title, Size::Title2, Shade::Text)))
    .child(centred(wrapped(&says.text, Size::Body, Shade::Soft)));
  let buttons = Column::new()
    .width(ALL)
    .padding_bottom(safe.bottom + UNDER)
    .spacing(8.0)
    .with_children(buttons);
  Column::new()
    .size(ALL, ALL)
    .background(Shade::Frame)
    .padding_horizontal(SIDE)
    .justify(Justify::SpaceBetween)
    .child(words)
    .child(buttons)
    .into()
}
