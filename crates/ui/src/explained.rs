use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Text};
use lurq::layout::text_style::FontWeight;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{FontFamily, HoverCard, TooltipPart};
use simpleharness_link::visible::written_out;

use crate::controls::{Scroll, focus, scroll, tip};
use crate::i18n::Words;
use crate::pane::{begin, from_the_left, joined};
use crate::theme::{Shade, Space, Type};
use crate::words::in_lines;

pub(crate) const WIDEST: f32 = 480.0;
const HIGHEST: f32 = 240.0;
/// What is longer than this has to scroll to be seen whole, which a tooltip cannot.
const MOST_IN_TIP: usize = 600;
const MOST_LINES: usize = 12;
/// In letters. With more an agent could push its own command out of sight.
const MOST_SAID: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Explained {
  pub command: String,
  pub agent: String,
  /// It can be wrong, so it is never shown without the command.
  pub says: String,
}

impl Explained {
  pub(crate) fn says_in_one_line(&self) -> String {
    let words = self.says.split_whitespace().collect::<Vec<_>>().join(" ");
    begin(&words, MOST_SAID)
  }

  /// Tab goes on into a command that has to be scrolled, unless `is_there_whole` already.
  pub(crate) fn mount(&self, ctx: &mut Ctx, id: &str, is_there_whole: bool, shown: impl Into<Element>) -> Element {
    let explains = Explains {
      id: id.into(),
      explained: self.clone(),
      is_there_whole,
    };
    // By its key, for the next command in the same place may come without words.
    ctx.mount_keyed_with::<Over>(id, explains, vec![shown.into()])
  }
}

#[derive(Clone, PartialEq)]
struct Explains {
  id: Arc<str>,
  explained: Explained,
  is_there_whole: bool,
}

struct Over;

impl Component for Over {
  type Props = Explains;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Explains {
      id,
      explained,
      is_there_whole,
    } = ctx.props::<Explains>().clone();
    let shown = ctx.children().to_vec().pop().unwrap_or_default();
    let said = said(&Words::of(ctx), &explained.agent, &explained.says);
    let command = in_lines(&explained.command);
    if scrolls(&command) {
      let all = all(&id, &command, &command, true).focusable(!is_there_whole);
      return card(Some(&said), &command, all).mount(ctx, shown);
    }
    tip(&said)
      .note(&command)
      .placement(Placement::TopStart)
      .max_width(WIDEST)
      .style(TooltipPart::Label, |style| style.weight(FontWeight::Normal))
      .style(TooltipPart::Note, |style| {
        style.font_family(FontFamily::Mono).foreground(Shade::Text)
      })
      .mount(ctx, shown)
  }
}

pub(crate) fn said(words: &Words, agent: &str, says: &str) -> Arc<str> {
  let (agent, says) = (written_out(agent), begin(&joined(says), MOST_SAID));
  let said = words.t_args("words.agent_says", [("agent", &*agent), ("words", &*says)]);
  from_the_left(said.to_string()).into()
}

pub(crate) fn scrolls(says: &str) -> bool {
  says.chars().count() > MOST_IN_TIP || says.lines().count() > MOST_LINES
}

pub(crate) fn all(id: &str, name: &str, says: &str, is_code: bool) -> Scroll {
  let of = if is_code { Type::Code } else { Type::Label };
  let all = Text::new(says).variant(of.wrapped()).selectable(true);
  let all = all.id(format!("whole-{id}-says"));
  let ring_around_the_text = focus().offset(Space::Xs.px());
  // The bar lies over what it scrolls.
  scroll(
    Column::new()
      .width(Dimension::Pct(100.0))
      .padding_right(Space::Md)
      .child(all),
  )
  .id(format!("whole-{id}"))
  .label(name)
  .max_height(HIGHEST)
  .with_other_focus_ring(ring_around_the_text)
}

pub(crate) fn card(said: Option<&str>, says: &str, all: Scroll) -> HoverCard {
  let card = HoverCard::new()
    .label(says)
    .width(WIDEST)
    .placement(Placement::BottomStart);
  match said {
    Some(said) => {
      let said = Text::new(said).variant(Type::Caption.wrapped());
      card.child(Column::new().spacing(Space::Md).child(said).child(all))
    }
    None => card.child(all),
  }
}
