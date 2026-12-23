use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Row, Text, TextOverflow};
use lurq::core::ElementRef;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;

use crate::controls::tip;
use crate::theme::{Shade, Type};

pub(crate) const LEAST_OF_A_NAME: f32 = 80.0;

pub fn cut(text: &str, of: Type) -> Cut {
  Cut {
    text: text.into(),
    of,
    shade: None,
    gives: Gives::Alone,
  }
}

#[derive(Clone, PartialEq)]
#[must_use = "it is an element once it is put into one"]
pub struct Cut {
  text: Arc<str>,
  of: Type,
  shade: Option<Shade>,
  gives: Gives,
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

  /// It gives way first, but not to nothing, or a long folder would take the room of the file's name.
  pub(crate) fn name(mut self) -> Self {
    self.gives = Gives::First;
    self
  }

  pub(crate) fn detail(mut self) -> Self {
    self.gives = Gives::Second;
    self.color(Shade::Soft)
  }
}

impl From<Cut> for Element {
  fn from(cut: Cut) -> Self {
    Element::component::<Whole>(cut)
  }
}

struct Whole {
  text: ElementRef,
}

impl Component for Whole {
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
      .text_overflow(TextOverflow::Elipsis)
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
    tip(&cut.text).when_cut(&self.text).mount(ctx, row)
  }
}
