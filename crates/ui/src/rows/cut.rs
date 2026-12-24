use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Row, Text, TextOverflow};
use lurq::core::ElementRef;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;
use lurq::ui::{HoverCard, HoverCardPart, Length};

use super::Entry;
use crate::controls::{Beside, Room, edge, scroll, tip_beside};
use crate::theme::{Radius, Shade, Space, Type};

pub(crate) const LEAST_OF_A_NAME: f32 = 80.0;
/// A tooltip with more letters than this is higher than most windows.
pub(crate) const MOST_IN_A_TIP: usize = 600;
/// A path of 250 letters then takes three lines.
const WIDEST_WHOLE: f32 = 480.0;
const HIGHEST_WHOLE: f32 = 240.0;

pub fn cut(text: &str, of: Type) -> Cut {
  Cut {
    text: text.into(),
    of,
    shade: None,
    cuts: TextOverflow::Elipsis,
    gives: Gives::Alone,
    tip: Tip::WhenCut,
  }
}

#[derive(Clone, PartialEq)]
#[must_use = "it is an element once it is put into one"]
pub struct Cut {
  text: Arc<str>,
  of: Type,
  shade: Option<Shade>,
  cuts: TextOverflow,
  gives: Gives,
  tip: Tip,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tip {
  WhenCut,
  Never,
}

#[derive(Clone, Copy, PartialEq)]
enum Gives {
  Alone,
  First,
  Second,
}

impl Cut {
  pub fn color(mut self, shade: Shade) -> Self {
    self.shade = Some(shade);
    self
  }

  pub(crate) fn keeps_its_end(mut self) -> Self {
    self.cuts = TextOverflow::ElipsisStart;
    self
  }

  /// It gives way first, but not to nothing, or a long folder would take the room of the file's name.
  pub(crate) fn name(mut self) -> Self {
    self.gives = Gives::First;
    self
  }

  pub(crate) fn detail(mut self) -> Self {
    self.gives = Gives::Second;
    self.color(Shade::Soft)
  }

  pub(crate) fn tip(mut self, tip: Tip) -> Self {
    self.tip = tip;
    self
  }
}

impl From<Cut> for Element {
  fn from(cut: Cut) -> Self {
    Element::component::<Drawn>(cut)
  }
}

struct Drawn {
  text: ElementRef,
}

impl Component for Drawn {
  type Props = Cut;

  fn create(_: &mut Ctx) -> Self {
    Self {
      text: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let cut = ctx.props::<Cut>().clone();
    let mut text = Text::new(&cut.text)
      .variant(cut.of)
      .nowrap()
      .text_overflow(cut.cuts)
      .min_width(0.0)
      .flex_shrink(1.0)
      .ref_element(self.text.clone());
    if let Some(shade) = cut.shade {
      text = text.color(shade);
    }
    // A tooltip puts a text into a row of its own, which knows nothing of the order in which the text gives way.
    let row = Row::new().min_width(0.0).flex_shrink(1.0).child(text);
    let row = match cut.gives {
      Gives::Alone => row,
      Gives::First => row
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
        .shrink_then(2, ShrinkLimit::MinSize),
      Gives::Second => row.shrink_order(1),
    };
    match cut.tip {
      Tip::WhenCut => tip_beside(ctx, &cut.text).when_cut(&self.text).mount(ctx, row),
      Tip::Never => row.into(),
    }
  }
}

impl Entry {
  pub(crate) fn whole(mut self, says: impl Into<Arc<str>>) -> Self {
    self.whole = Some(says.into());
    self
  }

  /// Without `whole` it is not shown.
  pub(crate) fn said(mut self, said: Option<Arc<str>>) -> Self {
    self.said = said;
    self
  }
}

#[derive(Clone, PartialEq)]
pub(super) struct Whole {
  pub id: Arc<str>,
  pub says: Arc<str>,
  pub said: Option<Arc<str>>,
  pub name: Arc<str>,
  pub is_code: bool,
}

impl Whole {
  pub fn of(self, row: Element) -> Element {
    Element::component_with::<Card>(self, vec![row])
  }
}

struct Card;

impl Component for Card {
  type Props = Whole;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  /// A `tip` around a row does not stay: lurq puts it away for that of a text in the row, even if that one shows nothing
  /// because the text is not cut.
  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Whole {
      id,
      says,
      said,
      name,
      is_code,
    } = ctx.props::<Whole>().clone();
    let row = ctx.children().to_vec().pop().unwrap_or_default();
    let over = said
      .as_ref()
      .map(|said| Text::new(said).variant(Type::Caption.wrapped()));
    let (placement, widest) = match Beside::of(ctx).map(|beside| beside.room()) {
      Some(Room::Beside { widest }) => (Placement::Right, widest),
      Some(Room::Below) | None => (Placement::BottomStart, WIDEST_WHOLE),
    };
    let card = HoverCard::new().label(&says).placement(placement);
    if says.chars().count() > MOST_IN_A_TIP {
      let of = if is_code { Type::Code } else { Type::Label };
      let text = Text::new(&says).variant(of.wrapped()).selectable(true);
      let text = text.id(format!("whole-{id}-says"));
      return card
        .style(HoverCardPart::Panel, |style| {
          style.width(Length::Auto).max_width(widest)
        })
        .children(over)
        .child(
          scroll(text)
            .id(format!("whole-{id}"))
            .label(&name)
            .max_height(HIGHEST_WHOLE),
        )
        .mount(ctx, row);
    }
    // By itself a card takes all the width it may have, whatever is in it.
    let of = if said.is_some() { Type::Code } else { Type::Caption };
    let app = ctx.app_ref();
    let text = app.measure_text(&says, &of.style()).width;
    let text = said.iter().fold(text, |text, said| {
      text.max(app.measure_text(said, &Type::Caption.style()).width)
    });
    let width = (text.ceil() + 1.0 + 2.0 * Space::Sm.px()).min(widest);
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
      .children(over)
      .child(Text::new(&says).variant(of.wrapped()))
      .mount(ctx, row)
  }
}
