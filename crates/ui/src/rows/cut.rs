use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{CollisionStrategy, Ctx, Placement};
use lurq::components::{Column, Text, TextOverflow};
use lurq::core::{ElementRef, Signal};
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;
use lurq::ui::{HoverCard, HoverCardPart, Length};

use super::Entry;
use crate::controls::{Beside, Outside, Room, edge, tip_beside};
use crate::explained;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, even_digits};

pub(crate) const LEAST_OF_A_NAME: f32 = 80.0;
/// Of a branch and of a title these parts still tell one from another.
const LEAST_OF_A_BRANCH: f32 = 160.0;
pub(super) const LEAST_OF_A_TITLE: f32 = 140.0;
const LEAST_BEFORE_A_NAME: f32 = 32.0;
/// A tooltip with more letters than this is higher than most windows.
pub(crate) const MOST_IN_A_TIP: usize = 600;
/// A path of 250 letters then takes three lines.
const WIDEST_WHOLE: f32 = 480.0;
/// With as much of a long command as is shown at once, and with all that is said of it.
const HIGHEST_WHOLE: f32 = 400.0;

pub fn cut(text: &str, of: Type) -> Cut {
  Cut {
    text: text.into(),
    of,
    shade: None,
    cuts: TextOverflow::Elipsis,
    gives: Gives::Alone,
    tip: Tip::WhenCut,
    counts: false,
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
  counts: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tip {
  WhenCut,
  Never,
}

#[derive(Clone, Copy, PartialEq)]
enum Gives {
  Alone,
  BeforeAName,
  First,
  Shares,
  Second,
  Last,
}

impl Cut {
  pub fn color(mut self, shade: Shade) -> Self {
    self.shade = Some(shade);
    self
  }

  pub(crate) fn keeps_both_ends(mut self) -> Self {
    self.cuts = TextOverflow::ElipsisMiddle;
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

  pub(crate) fn shares(mut self) -> Self {
    self.gives = Gives::Shares;
    self
  }

  /// Of this only its beginning is left before the name behind it loses a letter.
  pub(crate) fn before_a_name(mut self) -> Self {
    self.gives = Gives::BeforeAName;
    self
  }

  pub(crate) fn detail(mut self) -> Self {
    self.gives = Gives::Second;
    self.color(Shade::Soft)
  }

  pub(crate) fn last(mut self) -> Self {
    self.gives = Gives::Last;
    self
  }

  pub(crate) fn tip(mut self, tip: Tip) -> Self {
    self.tip = tip;
    self
  }

  pub(crate) fn counts(mut self) -> Self {
    self.counts = true;
    self
  }

  pub(crate) fn drawn(&self, element: &ElementRef) -> Text {
    let mut text = Text::new(&self.text)
      .variant(self.of)
      .nowrap()
      .text_overflow(self.cuts)
      .min_width(0.0)
      .flex_shrink(1.0)
      .ref_element(element.clone());
    if self.counts {
      text = even_digits(text);
    }
    if let Some(shade) = self.shade {
      text = text.color(shade);
    }
    match self.gives {
      Gives::Alone => text,
      Gives::BeforeAName => text
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_BEFORE_A_NAME))
        .shrink_then(3, ShrinkLimit::MinSize),
      Gives::First => text
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
        .shrink_then(2, ShrinkLimit::MinSize),
      Gives::Shares => text
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_BRANCH))
        .shrink_then(2, ShrinkLimit::MinSize),
      Gives::Second => text.shrink_order(1),
      Gives::Last => text.shrink_order(2),
    }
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
    let row = cut.drawn(&self.text);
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

  pub(crate) fn whole_code(mut self, says: impl Into<Arc<str>>) -> Self {
    self.is_whole_code = true;
    self.whole(says)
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
  pub is_tip_disabled: bool,
}

impl Whole {
  pub fn of(self, row: Element) -> Element {
    Element::component_with::<Card>(self, vec![row])
  }
}

struct Card {
  row: ElementRef,
  beside: Option<Beside>,
  outside: Signal<Outside>,
  measures: Arc<dyn Fn() + Send + Sync>,
  _watching: Watching,
}

impl Component for Card {
  type Props = Whole;

  fn create(ctx: &mut Ctx) -> Self {
    let (row, beside) = (ElementRef::new(), Beside::of(ctx));
    let outside = Signal::new(Outside {
      is_below: true,
      away: 0.0,
      room: 0.0,
    });
    let measures: Arc<dyn Fn() + Send + Sync> = {
      let (row, beside, outside) = (row.clone(), beside.clone(), outside.clone());
      Arc::new(move || {
        if let Some(beside) = &beside {
          set(&outside, beside.outside(row.bounds()));
        }
      })
    };
    let has_focus = row.focus_visible_within_signal();
    ctx.on_effect({
      let (measures, has_focus) = (measures.clone(), has_focus.clone());
      move || {
        if has_focus.get() {
          measures();
        }
      }
    });
    let watching = Watching::default();
    if let Some(beside) = &beside {
      watching.watches_only([&row, &beside.frame()], {
        let (row, measures) = (row.clone(), measures.clone());
        // Each row of a list that is scrolled would render, though only this one can have its card.
        move || {
          if row.hovered() || has_focus.get_untracked() {
            measures();
          }
        }
      });
    }
    Self {
      row,
      beside,
      outside,
      measures,
      _watching: watching,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Whole {
      id,
      says,
      said,
      name,
      is_code,
      is_tip_disabled,
    } = ctx.props::<Whole>().clone();
    let row = ctx.children().to_vec().pop().unwrap_or_default();
    let over = said
      .as_ref()
      .map(|said| Text::new(said).variant(Type::Caption.wrapped()));
    let card = HoverCard::new()
      .label(&says)
      .force_open(is_tip_disabled.then_some(false));
    let (card, widest, can_be_reached) = match self.beside.as_ref().map(Beside::room) {
      Some(Room::Beside { widest }) => (card.placement(Placement::Right), widest, true),
      Some(Room::Below) | None => {
        let outside = self.outside.get();
        let card = card
          .placement(match outside.is_below {
            true => Placement::BottomStart,
            false => Placement::TopStart,
          })
          .offset(outside.away + Space::Sm.px())
          .collision(CollisionStrategy::Clamp);
        // Else one could not press what lies between them, or under a card that lurq had to move into the window.
        let is_next_to_it = outside.away <= Space::Sm.px() && outside.room >= HIGHEST_WHOLE;
        (card, WIDEST_WHOLE, is_next_to_it)
      }
    };
    let measured = |card: Element| {
      let measures = self.measures.clone();
      Column::new()
        .ref_element(self.row.clone())
        .on_mouse_enter(move || measures())
        .child(card)
    };
    if explained::scrolls(&says) {
      let card = card
        .pass_through(!can_be_reached)
        .style(HoverCardPart::Panel, |style| {
          style.width(Length::Auto).max_width(widest)
        })
        .style(HoverCardPart::Text, |style| style.gap(Space::Md))
        .children(over)
        .child(explained::all(&id, &name, &says, is_code))
        .mount(ctx, row);
      return measured(card);
    }
    // By itself a card takes all the width it may have, whatever is in it.
    let of = if is_code { Type::Code } else { Type::Caption };
    let app = ctx.app_ref();
    let text = app.measure_text(&says, &of.style()).width;
    let text = said.iter().fold(text, |text, said| {
      text.max(app.measure_text(said, &Type::Caption.style()).width)
    });
    let width = (text.ceil() + 1.0 + 2.0 * Space::Sm.px()).min(widest);
    let card = card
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
      .mount(ctx, row);
    measured(card)
  }
}
