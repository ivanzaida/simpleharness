use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;

use super::heading::Heading;
use crate::bar::Bar;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::{card, row};
use crate::words;

const NEARLY_FULL: u64 = 90;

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

impl Context {
  pub fn percent(holds: u64, fits: u64) -> u64 {
    Full::of(holds, fits).percent
  }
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
    let heading = heading(&words, &context).drawn(Keys::of(ctx).presses());
    card().child(heading).with_children(agents)
  }
}

fn heading<'h>(words: &Words, context: &'h Context) -> Heading<'h> {
  let full = Full::of(context.chosen_agent_holds, context.chosen_agent_fits);
  let title = words.t("details.context.title");
  let value = words.t_args("details.context.percent", [("percent", full.percent)]);
  Heading {
    id: "context",
    of: None,
    value: value.clone(),
    is_short: full.is_nearly(),
    bar: Some(Bar {
      id: "bar-context".to_owned(),
      of: title.clone(),
      // A little is always seen of it, for a conversation is never empty.
      percent: full.percent.max(1),
      says: value,
      is_short: full.is_nearly(),
    }),
    read_as: words.t_args("details.context.full", [("percent", full.percent)]),
    title,
    is_open: &context.is_open,
  }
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
}

#[cfg(test)]
mod tests {
  use super::Full;

  #[test]
  fn context_is_as_full_as_drawn() {
    for (holds, fits, percent) in [
      (30_000, 1_000_000, 3),
      (220_000, 1_000_000, 22),
      (93_000, 272_000, 34),
      (920_000, 1_000_000, 92),
      (0, 1_000_000, 0),
      (1_300_000, 1_000_000, 130),
      (0, 0, 0),
      (u64::MAX, 1, u64::MAX),
      (u64::MAX, u64::MAX, 100),
    ] {
      assert_eq!(Full::of(holds, fits).percent, percent, "{holds} of {fits}");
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
}
