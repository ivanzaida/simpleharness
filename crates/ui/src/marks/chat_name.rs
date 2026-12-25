use std::sync::Arc;

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;

use super::sign::short;
use crate::controls::{TIP, edge};
use crate::theme::{Radius, Shade, Space, Type};
use crate::words::in_one_line;

const LONGEST: f32 = TIP - 2.0 * Space::Sm.px();

/// Looks like a tooltip, which could not leave the window of the sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatName(pub Arc<str>);

impl ChatName {
  pub const FROM_THE_SIGN: f32 = Space::Xs.px();

  pub fn size(&self, app: &App) -> (f32, f32) {
    let width = app.measure_text(&self.shown(app), &Type::Caption.style()).width;
    (
      (width + 2.0 * Space::Sm.px()).ceil(),
      Type::Caption.line() + 2.0 * Space::Xs.px(),
    )
  }

  fn shown(&self, app: &App) -> String {
    short(app, in_one_line(&self.0), Type::Caption, LONGEST)
  }
}

impl From<ChatName> for Element {
  fn from(name: ChatName) -> Self {
    Element::component::<DrawnName>(name)
  }
}

struct DrawnName;

impl Component for DrawnName {
  type Props = ChatName;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let name = ctx.props::<ChatName>().clone();
    let (width, height) = name.size(ctx.app_ref());
    Row::new()
      .size(width, height)
      .padding_horizontal(Space::Sm)
      .align_items(Alignment::Center)
      .rounded(Radius::Md)
      .background(Shade::Raised)
      .border(edge(Shade::Edge))
      .pointer_events_none()
      .child(
        Text::new(&name.shown(ctx.app_ref()))
          .variant(Type::Caption)
          .color(Shade::Text)
          .nowrap(),
      )
  }
}
