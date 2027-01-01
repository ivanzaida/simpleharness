use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, TextInputController};
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::connect::goes;
use crate::look::{BAR, GROUP, MARGIN, NOT_NOW, Size, TOUCH, wrapped};
use crate::parts::bar::{screen, with_title};
use crate::parts::buttons::round_strong;
use crate::parts::{ALL, field};
use crate::phone::{Connection, Refusal};

pub struct ByHand;

impl Component for ByHand {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let connection = ctx.props::<Connection>().clone();
    let words = Words::of(ctx);
    let top = ctx.safe_area().top;
    let where_it_is = wrapped(&words.t("connect.where_it_is"), Size::Body, Shade::Soft).width(ALL);
    let entry = ctx.mount_keyed::<Entry>("entry", connection.clone());
    let all = Column::new()
      .size(ALL, ALL)
      .padding_top(top + BAR + MARGIN + 8.0)
      .padding_horizontal(MARGIN)
      .spacing(16.0)
      .child(Row::new().width(ALL).padding_horizontal(MARGIN).child(where_it_is))
      .child(entry);
    let done = ctx.mount_keyed::<Takes>("takes", connection);
    let bar = with_title(ctx, Shade::Frame, &words.t("connect.enter"), None, Some(done));
    screen(Shade::Frame, all, bar, None)
  }
}

struct Takes;

impl Component for Takes {
  type Props = Connection;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let connection = ctx.props::<Connection>().clone();
    let is_empty = connection.line.with(|line| line.trim().is_empty());
    let connects = goes(ctx, "/connecting");
    let name = Words::of(ctx).t("connect.connect");
    let button = round_strong("connect", name, "check", TOUCH, move || {
      if !is_empty {
        connection.takes_typed();
        if connection.refused.with_untracked(Option::is_none) {
          connects();
        }
      }
    });
    Row::new().opacity(if is_empty { NOT_NOW } else { 1.0 }).child(button)
  }
}

struct Entry {
  field: TextInputController,
}

impl Component for Entry {
  type Props = Connection;

  fn create(ctx: &mut Ctx) -> Self {
    let field = TextInputController::new();
    field.focus(ctx);
    Self { field }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let connection = ctx.props::<Connection>().clone();
    let words = Words::of(ctx);
    let line = connection.line.get();
    let is_the_tried = connection
      .tries
      .with(|tries| tries.is_typed && tries.line == line.trim());
    let refused = connection.refused.get().filter(|_| is_the_tried);
    let says = refused.map(|refusal| match refusal {
      Refusal::NoLine => words.t("connect.no_line"),
      Refusal::Code => words.t("connect.wrong_code"),
      Refusal::Relay(relay) => words.t_args("connect.no_relay", [("relay", &*relay)]),
      Refusal::Other(why) => words.told(&why),
    });
    let hint = words.t("connect.line_hint");
    let field = field(ctx, "code", connection.line.clone(), &hint, Size::Body)
      .single_line()
      .controller(self.field.clone())
      .width(ALL);
    let edge = if says.is_some() { Shade::Attention } else { Shade::Focus };
    let field = Column::new()
      .width(ALL)
      .padding_vertical(15.0)
      .padding_horizontal(MARGIN)
      .rounded(GROUP)
      .background(Shade::Panel)
      .border_inside(1.0, edge)
      .child(field);
    let says = says.map(|says| {
      let says = wrapped(&says, Size::Subhead, Shade::Attention).id("refusal").width(ALL);
      Row::new().width(ALL).padding_horizontal(MARGIN).child(says)
    });
    Column::new().width(ALL).spacing(16.0).child(field).with_children(says)
  }
}
