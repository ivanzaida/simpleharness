use std::sync::Arc;

use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Text};
use lurq::layout::text_style::FontWeight;
use lurq::node::Element;
use lurq::ui::{FontFamily, HoverCard, ScrollArea, TooltipPart};
use simpleharness_link::visible::written_out;

use crate::controls::{scroll, tip};
use crate::i18n::Words;
use crate::pane::{begin, from_the_left, joined};
use crate::theme::{Shade, Space, Type};

pub(crate) const WIDEST: f32 = 480.0;
const HIGHEST: f32 = 240.0;
/// What is longer than this has to scroll to be seen whole, which a tooltip cannot.
pub(crate) const MOST_IN_TIP: usize = 600;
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
  pub(crate) fn scrolls(&self) -> bool {
    self.command.chars().count() > MOST_IN_TIP || self.command.lines().count() > MOST_LINES
  }

  /// `whole` changes the part that scrolls, if the command needs one.
  pub(crate) fn mount(
    &self,
    ctx: &mut Ctx,
    id: &str,
    whole: impl FnOnce(ScrollArea) -> ScrollArea,
    shown: impl Into<Element>,
  ) -> Element {
    let said = said(&Words::of(ctx), &self.agent, &self.says);
    let lines: Vec<_> = self.command.trim_end().lines().map(written_out).collect();
    let command = lines.join("\n");
    if self.scrolls() {
      return card(Some(&said), &command, whole(all(id, &command, true))).mount(ctx, shown);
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

pub(crate) fn all(id: &str, says: &str, is_code: bool) -> ScrollArea {
  let of = if is_code { Type::Code } else { Type::Label };
  let all = Text::new(says).variant(of.wrapped()).selectable(true);
  scroll(all.id(format!("whole-{id}-says")))
    .id(format!("whole-{id}"))
    .label(says)
    .max_height(HIGHEST)
}

pub(crate) fn card(said: Option<&str>, says: &str, all: ScrollArea) -> HoverCard {
  let card = HoverCard::new()
    .label(says)
    .width(WIDEST)
    .placement(Placement::BottomStart);
  match said {
    Some(said) => {
      let said = Text::new(said).variant(Type::Caption.wrapped());
      card.child(Column::new().spacing(Space::Xs).child(said).child(all))
    }
    None => card.child(all),
  }
}
