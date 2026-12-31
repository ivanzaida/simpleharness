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
use crate::parts::buttons::{prominent, quiet};
use crate::parts::card::Card;
use crate::phone::Connection;

pub const SIDE: f32 = 32.0;
const SYMBOL: f32 = 56.0;
/// From the lower edge of the status bar.
const OVER: f32 = 168.0;
const UNDER: f32 = 6.0;

pub struct Connect;

impl Component for Connect {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let removed_from = ctx.props::<Connection>().removed_from.get();
    let removed = removed_from.map(|relay| {
      let card = Card {
        id: "was-removed",
        says: &words.t_args("connect.was_removed", [("relay", &*relay)]),
        shade: Shade::Attention,
        is_in_a_sheet: false,
      };
      card.only_says()
    });
    let buttons = [
      prominent("scan", &words.t("connect.scan"), goes(ctx, "/scan")),
      quiet(
        "by-hand",
        &words.t("connect.by_hand"),
        Shade::Text,
        goes(ctx, "/by-hand"),
      ),
    ];
    let buttons = removed.into_iter().chain(buttons).collect();
    let says = Says {
      symbol: "monitor-smartphone",
      title: words.t("connect.title"),
      text: words.t("connect.text"),
    };
    alone(ctx, &says, buttons)
  }
}

pub fn goes(ctx: &mut Ctx, path: &'static str) -> impl Fn() + Send + Sync + use<> {
  let navigator = ctx.navigator();
  move || {
    if let Some(navigator) = &navigator {
      navigator.push(path);
    }
  }
}

pub fn goes_instead(ctx: &mut Ctx, path: &'static str) -> impl Fn() + Send + Sync + use<> {
  let navigator = ctx.navigator();
  move || {
    if let Some(navigator) = &navigator {
      navigator.replace(path);
    }
  }
}

pub fn goes_back(ctx: &mut Ctx) -> impl Fn() + Send + Sync + use<> {
  let navigator = ctx.navigator();
  move || {
    if let Some(navigator) = &navigator {
      navigator.back();
    }
  }
}

pub struct Says {
  pub symbol: &'static str,
  pub title: Arc<str>,
  pub text: Arc<str>,
}

impl Says {
  pub fn draw(&self) -> Element {
    let centred = |text: Text| text.width(ALL).text_align(TextAlign::Center);
    Column::new()
      .width(ALL)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .child(symbol(self.symbol).size(SYMBOL).color(Shade::Soft))
      .child(Row::new().height(8.0))
      .child(centred(wrapped(&self.title, Size::Title2, Shade::Text)))
      .child(centred(wrapped(&self.text, Size::Body, Shade::Soft)))
      .into()
  }
}

pub fn alone(ctx: &mut Ctx, says: &Says, buttons: Vec<Element>) -> Element {
  let safe = ctx.safe_area();
  let words = Column::new().width(ALL).padding_top(safe.top + OVER).child(says.draw());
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
