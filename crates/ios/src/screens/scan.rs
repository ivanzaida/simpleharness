use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, Stack, Svg};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::text_style::TextAlign;
use lurq::node::color::Color;
use lurq::node::{Element, Gradient, GradientStop, HitTestBehavior};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::connect::{SIDE, goes_back, goes_instead};
use crate::look::{MARGIN, SHEET, Size, WHITE, wrapped};
use crate::made_up::{NO_RELAY, USED_UP, USUAL};
use crate::parts::ALL;
use crate::parts::buttons::round_glass;
use crate::phone::Connection;
use crate::stubs::Stub;

const CODE: &str = include_str!("../../made_up/code.svg");
const FINDER: f32 = 270.0;
const CARD: f32 = 230.0;
const SQUARES: f32 = 180.0;
const FROM_THE_TOP: f32 = 210.0;

/// Held down, the finder pretends the next one that can go wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pretends {
  AnotherProgram,
  UsedUp,
  NoRelay,
  NoCamera,
}

impl Pretends {
  const ALL: [Self; 4] = [Self::AnotherProgram, Self::UsedUp, Self::NoRelay, Self::NoCamera];
}

pub struct Scan {
  is_of_another: Signal<bool>,
}

impl Component for Scan {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_of_another: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let connection = ctx.props::<Connection>().clone();
    let words = Words::of(ctx);
    let top = ctx.safe_area().top;
    let closes = goes_back(ctx);
    let close = round_glass(ctx, "scan-close", words.t("sheets.close"), "x", closes);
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
    let finds = {
      let (connection, connects) = (connection.clone(), goes_instead(ctx, "/connecting"));
      Arc::new(move |code: &str| {
        connection.takes_scanned(code);
        connects();
      })
    };
    let (found, is_of_another) = (finds.clone(), self.is_of_another.clone());
    let no_camera = goes_instead(ctx, "/no-camera");
    let finder = Button::empty()
      .id("finder")
      .size(FINDER, FINDER)
      .rounded(SHEET - 2.0)
      .border_inside(3.0, WHITE)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(card)
      .on_click(move |_| found(USUAL))
      .on_long_press(move |_| {
        let number = connection.holds.get_untracked();
        connection.holds.set(number + 1);
        match Pretends::ALL[number % Pretends::ALL.len()] {
          Pretends::AnotherProgram => is_of_another.set(true),
          Pretends::UsedUp => finds(USED_UP),
          Pretends::NoRelay => finds(NO_RELAY),
          Pretends::NoCamera => no_camera(),
        }
      });
    let says = match self.is_of_another.get() {
      true => words.t("connect.of_another_program"),
      false => words.t("connect.hold"),
    };
    let says = wrapped(&says, Size::Body, Shade::Text)
      .color(WHITE)
      .width(ALL)
      .text_align(TextAlign::Center);
    let middle = Column::new()
      .size(ALL, ALL)
      .padding_top(top + FROM_THE_TOP)
      .padding_horizontal(SIDE)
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
