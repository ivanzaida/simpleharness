use std::sync::Arc;

use lurq::node::Element;
use simpleharness_ui::details::Usage;
use simpleharness_ui::usage::{Allowance, Balance, Credits, Limit, Money};

use super::{CARD, folds, nothing};
use crate::show::{Shown, component};
use crate::used::{Used, balance, dollars, extra_usage, limit, of_model, of_unknown_length};

const WEEK: u64 = 7 * 24 * 60;

fn card(agent: &'static str, is_open: bool, heading: usize, allowances: Vec<Allowance>) -> Element {
  with_heading(agent, is_open, allowances[heading].clone(), false, allowances)
}

fn going_on_with(heading: Allowance, limits: Vec<Allowance>) -> Element {
  let allowances = limits.into_iter().chain([heading.clone()]).collect();
  with_heading("Claude Code", true, heading, true, allowances)
}

fn with_heading(
  agent: &'static str,
  is_open: bool,
  heading: Allowance,
  goes_beyond_the_plan: bool,
  allowances: Vec<Allowance>,
) -> Element {
  let (allowances, on_press): (Arc<[Allowance]>, _) = (allowances.into(), nothing());
  folds(is_open, move |is_open| {
    Usage {
      agent: agent.to_owned(),
      heading: heading.clone(),
      goes_beyond_the_plan,
      allowances: allowances.clone(),
      is_open,
      on_press: on_press.clone(),
    }
    .into()
  })
}

pub fn cards(now: u64) -> Shown {
  let used = Used { now };
  let claude = |is_open, heading, allowances| card("Claude Code", is_open, heading, allowances);
  let deepseek = |is_open, allowance| card("DeepSeek", is_open, 0, vec![allowance]);
  let nearly = vec![used.hours(46), used.week(92)];
  let used_up = vec![used.hours(100), used.week(71)];
  let credits = vec![
    limit(WEEK, 61, used.on_sunday()),
    Allowance::Credits(Credits::Left(587)),
  ];
  let of_opus = vec![used.hours(46), used.week(71), used.week_of("Opus", 100)];
  let came_from = Allowance::Balance(Balance {
    left: dollars(842),
    paid_in: Some(dollars(642)),
    given: Some(dollars(200)),
  });
  let euros = Money {
    currency_code: "EUR".to_owned(),
    ..dollars(120_450)
  };
  let not_known = Allowance::Limit(Limit {
    minutes: Some(WEEK),
    only_for: Some("a model with a name that is longer than the card".to_owned()),
    percent_used: None,
    resets_at: Some(used.in_minutes(9 * 24 * 60)),
  });
  let unknown = vec![of_unknown_length(61), of_model("Fable", of_unknown_length(12))];
  component("details::Usage")
    .within(CARD, "A plan", claude(false, 1, used.plan(71)))
    .within(CARD, "A plan, opened", claude(true, 1, used.plan(71)))
    .within(CARD, "Nearly used up", claude(true, 1, nearly))
    .within(
      CARD,
      "Used up, going on with money",
      going_on_with(extra_usage(), used_up),
    )
    .within(
      CARD,
      "Extra usage, and a plan that is not known",
      claude(true, 0, vec![extra_usage()]),
    )
    .within(CARD, "Used up for one model", claude(false, 2, of_opus))
    .within(CARD, "Reset tomorrow", claude(true, 1, used.until_tomorrow()))
    .within(CARD, "A limit of unknown length", claude(true, 0, unknown))
    .within(CARD, "With credits", card("Codex", true, 0, credits))
    .within(CARD, "Money", deepseek(false, came_from.clone()))
    .within(CARD, "Money, opened", deepseek(true, came_from))
    .within(CARD, "Little money", deepseek(false, balance(dollars(42))))
    .within(CARD, "In another currency", deepseek(true, balance(euros)))
    .within(
      CARD,
      "Long names, and what is not known",
      claude(true, 0, vec![not_known, used.week_of("Opus", 0)]),
    )
}
