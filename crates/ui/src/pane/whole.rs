use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Text;
use lurq::node::Element;
use lurq::ui::{HoverCard, HoverCardPart, Length};

use super::item::MOST_IN_A_TIP;
use crate::controls::{edge, scroll};
use crate::rows::Entry;
use crate::theme::{Radius, Shade, Space, Type};

/// A path of 250 letters then takes three lines.
const WIDE: f32 = 480.0;
const HIGH: f32 = 240.0;

/// A `tip` around a row does not stay: lurq puts it away for that of the text under the pointer, even if that one shows
/// nothing because the text is not cut.
pub(crate) fn whole(ctx: &mut Ctx, says: &str, is_code: bool, row: Entry) -> Element {
  let card = HoverCard::new().label(says).placement(Placement::BottomStart);
  if says.chars().count() > MOST_IN_A_TIP {
    let of = if is_code { Type::Code } else { Type::Label };
    let text = Text::new(says).variant(of.wrapped()).selectable(true);
    return card
      .style(HoverCardPart::Panel, |style| style.width(Length::Auto).max_width(WIDE))
      .child(scroll(text).max_height(HIGH))
      .mount(ctx, row);
  }
  // By itself a card takes all the width it may have, whatever is in it.
  let text = ctx.app_ref().measure_text(says, &Type::Caption.style()).width.ceil();
  let width = (text + 1.0 + 2.0 * Space::Sm.px()).min(WIDE);
  card
    .pass_through(true)
    .style(HoverCardPart::Panel, |style| {
      style
        .width(Length::Auto)
        .max_width(width)
        .padding_x(Space::Sm)
        .padding_y(Space::Xs)
        .radius(Radius::Md)
        .border(edge(Shade::Edge))
    })
    .child(Text::new(says).variant(Type::Caption.wrapped()))
    .mount(ctx, row)
}
