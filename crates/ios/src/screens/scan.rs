use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, Stack, Svg};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::color::Color;
use lurq::node::{Element, Gradient, GradientStop, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{MARGIN, SHEET, Size, WHITE, wrapped};
use crate::parts::ALL;
use crate::parts::buttons::round_glass;
use crate::phone::Phone;
use crate::stubs::Stub;

const CODE: &str = include_str!("../../made_up/code.svg");
const FINDER: f32 = 270.0;
const CARD: f32 = 230.0;
const SQUARES: f32 = 180.0;
const FROM_THE_TOP: f32 = 210.0;

pub struct Scan;

impl Component for Scan {
  type Props = Phone;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let phone = ctx.props::<Phone>().clone();
    let words = Words::of(ctx);
    let [closes, found] = std::array::from_fn(|_| ctx.navigator());
    let top = ctx.safe_area().top;
    let close = round_glass(ctx, "scan-close", words.t("sheets.close"), "x", move || {
      if let Some(navigator) = &closes {
        navigator.back();
      }
    });
    let torch = round_glass(ctx, "torch", words.t("connect.torch"), "flashlight", || {
      Stub::Torch.stands_in();
    });
    let bar = Row::new()
      .width(ALL)
      .padding_top(top + 4.0)
      .padding_horizontal(MARGIN)
      .justify(Justify::SpaceBetween)
      .overflow_visible()
      .child(close)
      .child(torch);
    let card = Column::new()
      .size(CARD, CARD)
      .rounded(20.0)
      .background(Color::from_hex("#FCFCFA"))
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(Svg::from_str(CODE).size(SQUARES, SQUARES));
    let finder = Button::empty()
      .id("finder")
      .size(FINDER, FINDER)
      .rounded(SHEET - 2.0)
      .border_inside(3.0, WHITE)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(card)
      .on_click(move |_| {
        Stub::Scan.stands_in();
        if let Some(navigator) = &found {
          navigator.back();
        }
        phone.is_connected.set(true);
      });
    let says = wrapped(&words.t("connect.hold"), Size::Body, Shade::Text)
      .color(WHITE)
      .width(ALL)
      .text_align(TextAlign::Center);
    let middle = Column::new()
      .size(ALL, ALL)
      .padding_top(top + FROM_THE_TOP)
      .padding_horizontal(50.0)
      .spacing(40.0)
      .align_items(Alignment::Center)
      .hit_test(HitTestBehavior::ContentOnly)
      .child(finder)
      .child(says);
    let picture = Gradient::linear(
      218.0,
      [
        GradientStop::at(Color::from_hex("#3B3A36"), 0.11),
        GradientStop::at(Color::from_hex("#161615"), 0.89),
      ],
    );
    Stack::new()
      .size(ALL, ALL)
      .background_gradient(picture)
      .child(middle)
      .child(bar)
  }
}
