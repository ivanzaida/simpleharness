use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;

use super::heading::Heading;
use super::{OnPress, Press};
use crate::bar::Bar;
use crate::clock::Clock;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::{Entry, card, row};
use crate::usage::{Allowance, Limit};
use crate::words::in_one_line;

#[derive(Clone)]
pub struct Usage {
  pub agent: String,
  pub heading: Allowance,
  /// The heading alone does not tell: extra usage can be all that is known of an account.
  pub goes_beyond_the_plan: bool,
  pub allowances: Arc<[Allowance]>,
  /// The app keeps it, so that the card is as it was when it comes back after a pane.
  pub is_open: Signal<bool>,
  pub on_press: OnPress,
}

impl PartialEq for Usage {
  fn eq(&self, other: &Self) -> bool {
    (&self.agent, &self.heading, &self.allowances) == (&other.agent, &other.heading, &other.allowances)
      && self.goes_beyond_the_plan == other.goes_beyond_the_plan
      && self.is_open.id() == other.is_open.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Usage> for Element {
  fn from(card: Usage) -> Self {
    Element::component_keyed::<UsageCard>("usage", card)
  }
}

struct UsageCard {
  clock: Clock,
  all: ElementRef,
}

impl Component for UsageCard {
  type Props = Usage;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      all: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let usage = ctx.props::<Usage>().clone();
    let (words, keys, now) = (Words::of(ctx), Keys::of(ctx), self.clock.by_the_minute());
    let heading = heading(&words, &usage, now).drawn(keys.presses());
    if !usage.is_open.get() {
      return card().child(heading);
    }
    let says = Says {
      words: &words,
      clock: &self.clock,
      now,
    };
    let rows = usage
      .allowances
      .iter()
      .flat_map(|allowance| says.rows(allowance, &usage.agent));
    let rows = rows.enumerate().map(|(at, row)| row.id(format!("usage-{at}")));
    let opens = keys.presses().once("all-accounts", {
      let (on_press, at) = (usage.on_press.clone(), self.all.clone());
      move || on_press(Press::Usage, &at)
    });
    let all = row(&words.t("details.usage.all_accounts"))
      .id("all-accounts")
      .ref_element(self.all.clone())
      .quiet()
      .opens()
      .on_click(opens);
    card().child(heading).with_children(rows).child(all)
  }
}

fn heading<'h>(words: &Words, usage: &'h Usage, now: u64) -> Heading<'h> {
  let shown = &usage.heading;
  let (of, value) = (words.allowance(shown), words.used_or_left(shown));
  let of = (!matches!(shown, Allowance::Balance(_))).then_some(of);
  let is_short = shown.is_short(now) || usage.goes_beyond_the_plan;
  let bar = match (shown, shown.percent_used(), &of) {
    (Allowance::Limit(_), Some(percent), Some(of)) => Some(Bar {
      id: "bar-usage".to_owned(),
      of: of.clone(),
      percent,
      says: value.clone(),
      is_short,
    }),
    _ => None,
  };
  let read_as = match &of {
    Some(of) => words.t_args("details.usage.of", [("name", of), ("says", &value)]),
    None => words.t_args("details.usage.in_all", [("says", &value)]),
  };
  Heading {
    id: "usage",
    title: words.t("common.usage"),
    of,
    value,
    is_short,
    bar,
    read_as,
    is_open: &usage.is_open,
  }
}

struct Says<'s> {
  words: &'s Words,
  clock: &'s Clock,
  now: u64,
}

impl Says<'_> {
  fn rows(&self, allowance: &Allowance, agent: &str) -> Vec<Entry> {
    let words = self.words;
    let name = words.allowance(allowance);
    let is_short = allowance.is_short(self.now);
    let balance = match allowance {
      Allowance::Limit(limit) => return vec![self.limit(&name, limit, is_short)],
      Allowance::ExtraUsage(extra) => return vec![self.row(&name, &words.left_of(extra), is_short)],
      Allowance::Credits(_) => return vec![self.row(&name, &words.used_or_left(allowance), is_short)],
      Allowance::Balance(balance) => balance,
    };
    let given = words.t_args("details.usage.given", [("agent", in_one_line(agent))]);
    let came_from = [
      (words.t("details.usage.paid_in"), &balance.paid_in),
      (given, &balance.given),
    ];
    let came_from: Vec<Entry> = came_from
      .iter()
      .filter_map(|(name, money)| Some(self.row(name, &words.money(money.as_ref()?), false)))
      .collect();
    match came_from.is_empty() {
      true => vec![self.row(&name, &words.used_or_left(allowance), is_short)],
      false => came_from,
    }
  }

  fn limit(&self, name: &str, limit: &Limit, is_short: bool) -> Entry {
    let words = self.words;
    let used = words.percent_used(limit.percent_used);
    let Some(at) = limit.resets_at else {
      return self.row(name, &used, is_short);
    };
    let resets = words.resets_short(at, self.now, &self.clock.zone());
    let says = match limit.percent_used {
      Some(percent) => words.t_args("details.context.percent", [("percent", percent.min(100))]),
      None => used.clone(),
    };
    let read_as = [("name", name), ("says", &used), ("more", &resets)];
    let read_as = words.t_args("usage.read.with_more", read_as);
    let says = words.t_args("details.usage.until_reset", [("says", says), ("resets", resets)]);
    let row = row(name)
      .read_as(read_as)
      .with_one_gap_before_its_note()
      .note_stands_still();
    if is_short {
      row.trouble(&*says)
    } else {
      row.note(&*says)
    }
  }

  fn row(&self, name: &str, says: &str, is_short: bool) -> Entry {
    let read_as = self.words.t_args("usage.read.plain", [("name", name), ("says", says)]);
    let row = row(name).read_as(read_as);
    if is_short { row.trouble(says) } else { row.note(says) }
  }
}
