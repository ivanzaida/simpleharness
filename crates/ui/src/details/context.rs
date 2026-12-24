use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{self, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::{CursorIcon, Element};

use crate::controls::{focus, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::presses::Presses;
use crate::rows::{card, row};
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words;

const NEARLY_FULL: u64 = 90;

const BAR: f32 = 24.0;
const INSIDE: f32 = BAR - 2.0 * Space::Xxs.px();

#[derive(Clone)]
pub struct Context {
  pub chosen_agent_holds: u64,
  pub chosen_agent_fits: u64,
  pub agents: Arc<[Held]>,
  /// The app keeps it, so that the card is as it was when it comes back after a pane.
  pub is_open: Signal<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
  pub agent: String,
  pub holds: u64,
  pub fits: Option<u64>,
}

impl PartialEq for Context {
  fn eq(&self, other: &Self) -> bool {
    (self.chosen_agent_holds, self.chosen_agent_fits) == (other.chosen_agent_holds, other.chosen_agent_fits)
      && self.agents == other.agents
      && self.is_open.id() == other.is_open.id()
  }
}

impl From<Context> for Element {
  fn from(card: Context) -> Self {
    Element::component_keyed::<ContextCard>("context", card)
  }
}

struct ContextCard;

impl Component for ContextCard {
  type Props = Context;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let context = ctx.props::<Context>().clone();
    let (words, is_open) = (Words::of(ctx), context.is_open.get());
    let agents = context.agents.iter().filter(|_| is_open).map(|held| {
      let holds = words.short(held.holds);
      let row = row(&in_one_line(&held.agent))
        .id(format!("context-{}", held.agent))
        .symbol(words::agent_symbol(&held.agent));
      let Some(fits) = held.fits.filter(|fits| *fits > 0) else {
        return row.note(&*holds);
      };
      let full = Full::of(held.holds, fits);
      let percent = full.percent.to_string().into();
      let says = words.t_args(
        "details.context.holds",
        [("holds", holds), ("fits", words.short(fits)), ("percent", percent)],
      );
      match full.is_nearly() {
        true => row.trouble(&*says),
        false => row.note(&*says),
      }
    });
    let heading = heading(&words, &context, is_open, Keys::of(ctx).presses());
    card().child(heading).with_children(agents)
  }
}

/// `rows::card_heading` has no chevron that points down, and keeps a press on the bar for itself.
fn heading(words: &Words, context: &Context, is_open: bool, presses: &Presses) -> components::Button {
  let full = Full::of(context.chosen_agent_holds, context.chosen_agent_fits);
  let (says, fills) = match full.is_nearly() {
    true => (Shade::Attention, Shade::Attention),
    false => (Shade::Soft, Shade::Link),
  };
  let percent = |key: &str| words.t_args(key, [("percent", full.percent)]);
  let bar = |width: f32, height: Space, shade| {
    Row::new()
      .size(width, height.px())
      .rounded(Radius::Full)
      .background(shade)
  };
  let track = bar(BAR, Space::Sm, Shade::Edge).padding(Space::Xxs);
  let values = Row::new()
    .flex_shrink(0.0)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(
      Text::new(&percent("details.context.percent"))
        .variant(Type::Label)
        .color(says)
        .nowrap(),
    )
    .child(track.child(bar(full.of_the_bar(), Space::Xs, fills)));
  let opens = context.is_open.clone();
  components::Button::empty()
    .id("context")
    .describe("a11y_role", "button")
    .describe("a11y_name", percent("details.context.full"))
    .describe("a11y_expanded", if is_open { "true" } else { "false" })
    .tab_index(0)
    .focus_visible(|style| style.outline(focus()))
    .hovered(|style| style.background(Shade::Raised2))
    .cursor(CursorIcon::Pointer)
    .height(height::ROW)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Sm)
    .rounded(Radius::Md)
    .on_click(presses.once("context", move || opens.set(!is_open)))
    .child(
      Text::new(&words.t("details.context.title"))
        .variant(Type::Label)
        .nowrap(),
    )
    .child(symbol(if is_open { "chevron-down" } else { "chevron-right" }).size(IconSize::Xs))
    .child(Row::new().flex(1.0))
    .child(values)
}

#[derive(Clone, Copy)]
struct Full {
  percent: u64,
}

impl Full {
  fn of(holds: u64, fits: u64) -> Self {
    let (holds, fits) = (u128::from(holds), u128::from(fits.max(1)));
    let percent = (holds * 100 + fits / 2) / fits;
    Self {
      percent: u64::try_from(percent).unwrap_or(u64::MAX),
    }
  }

  fn is_nearly(self) -> bool {
    self.percent >= NEARLY_FULL
  }

  /// A little is always seen of it, for a conversation is never empty.
  fn of_the_bar(self) -> f32 {
    let filled = self.percent.min(100) as f32 / 100.0 * INSIDE;
    filled.round().max(Space::Xxs.px())
  }
}

#[cfg(test)]
mod tests {
  use super::Full;

  #[test]
  fn context_is_as_full_as_drawn() {
    for (holds, fits, percent, bar) in [
      (30_000, 1_000_000, 3, 2.0),
      (220_000, 1_000_000, 22, 4.0),
      (93_000, 272_000, 34, 7.0),
      (610_000, 1_000_000, 61, 12.0),
      (920_000, 1_000_000, 92, 18.0),
      (0, 1_000_000, 0, 2.0),
      (1_300_000, 1_000_000, 130, 20.0),
    ] {
      let full = Full::of(holds, fits);
      assert_eq!((full.percent, full.of_the_bar()), (percent, bar), "{holds} of {fits}");
    }
  }

  #[test]
  fn context_is_nearly_full_from_the_number_on_that_says_so() {
    for (holds, is_nearly) in [(894, false), (895, true), (900, true), (1_100, true)] {
      let full = Full::of(holds, 1000);
      assert_eq!(full.is_nearly(), is_nearly, "{holds}");
      assert_eq!(full.percent >= 90, is_nearly, "{holds}");
    }
  }

  #[test]
  fn context_of_any_size_can_be_told() {
    for (holds, fits) in [(u64::MAX, 1), (u64::MAX, 0), (0, 0), (u64::MAX, u64::MAX)] {
      let bar = Full::of(holds, fits).of_the_bar();
      assert!((2.0..=20.0).contains(&bar), "{holds} of {fits}: {bar}");
    }
  }
}
