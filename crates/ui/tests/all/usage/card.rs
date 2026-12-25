use std::sync::{Arc, Mutex};

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::details::{Press, Usage, column};
use simpleharness_ui::screen::{now, time};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::usage::{Allowance, Balance, Credits, ExtraUsage, Limit, Money};

use super::{
  DAY, FIVE_HOURS, WEEK, balance, dollars, extra, is_whole_in, last_ink, limit, money, of_model, resets, says,
};
use crate::controls::{Paper, both, rgb};
use crate::support::Screen;

const DETAILS: (u32, u32) = (300, 480);
const FABLE: &str = "a model with a name so long that nobody has room for it";

fn plan(week: u64) -> Vec<Allowance> {
  vec![
    resets(FIVE_HOURS, 46, "2026-03-12 16:40"),
    resets(WEEK, week, "2026-03-16 09:00"),
    of_model("Fable", limit(WEEK, 12)),
  ]
}

fn card(heading: usize, allowances: Vec<Allowance>, is_open: bool) -> Usage {
  Usage {
    agent: "DeepSeek".into(),
    heading: allowances[heading].clone(),
    goes_beyond_the_plan: false,
    allowances: allowances.into(),
    is_open: Signal::new(is_open),
    on_press: Arc::new(|_, _| {}),
  }
}

fn shown_in(theme: Theme, card: Usage) -> Screen {
  Screen::in_theme(theme, DETAILS, move |_| column([card.clone()]))
}

fn shown(card: Usage) -> Screen {
  shown_in(Theme::Dark, card)
}

#[test]
fn usage_card_names_the_limit_and_opens_with_the_pointer_and_the_keys() {
  let card = card(1, plan(71), false);
  let is_open = card.is_open.clone();
  let mut screen = shown(card);
  assert_eq!(says(&screen, "usage"), "Usage Week · 71% used");
  assert_eq!(screen.label("usage"), "Usage, Week: 71% used");
  assert_eq!(screen.said("usage", "a11y_expanded").as_deref(), Some("false"));
  assert_eq!(screen.ids("usage-"), [""; 0]);
  assert!(!screen.is_there("all-accounts"));

  let bar = screen.bounds("bar-usage");
  screen.click_at(bar.x + 4.0, bar.y + 4.0, MouseButton::Left, 1);
  assert!(is_open.get_untracked());
  assert_eq!(screen.said("usage", "a11y_expanded").as_deref(), Some("true"));
  for (id, said, read) in [
    (
      "usage-0",
      "5 hours 46% · resets at 16:40",
      "5 hours: 46% used, resets at 16:40",
    ),
    (
      "usage-1",
      "Week 71% · resets Mon at 09:00",
      "Week: 71% used, resets Mon at 09:00",
    ),
    ("usage-2", "Week, Fable 12% used", "Week, Fable: 12% used"),
    ("all-accounts", "All accounts", "All accounts"),
  ] {
    assert_eq!(says(&screen, id), said);
    assert_eq!(screen.label(id), read);
  }
  screen.key("Enter");
  assert!(!is_open.get_untracked());
  screen.key("Space");
  assert!(is_open.get_untracked());
}

#[test]
fn usage_card_leads_to_all_accounts() {
  let pressed = Arc::new(Mutex::new(Vec::new()));
  let adds = pressed.clone();
  let mut screen = shown(Usage {
    on_press: Arc::new(move |press, _| adds.lock().unwrap().push(press)),
    ..card(0, plan(71), true)
  });
  screen.click("all-accounts");
  screen.key("Tab");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("all-accounts"));
  screen.key("Enter");
  assert_eq!(*pressed.lock().unwrap(), [Press::Usage, Press::Usage]);
}

#[test]
fn usage_card_has_a_bar_for_a_share_and_none_for_money() {
  let credits = Allowance::Credits(Credits::Left(587));
  let not_known = Allowance::Limit(Limit {
    percent_used: None,
    ..limit(WEEK, 0)
  });
  for (heading, said, read, has_bar) in [
    (
      resets(WEEK, 100, "2026-03-16 09:00"),
      "Week · 100% used",
      "Usage, Week: 100% used",
      true,
    ),
    (
      extra(320, 2000),
      "Extra usage · $16.80 left",
      "Usage, Extra usage: $16.80 left",
      false,
    ),
    (balance(dollars(842)), "$8.42 left", "Usage, $8.42 left", false),
    (credits, "Credits · 587 left", "Usage, Credits: 587 left", false),
    (not_known, "Week · not known", "Usage, Week: not known", false),
  ] {
    let mut screen = shown(card(0, vec![heading], false));
    assert_eq!(says(&screen, "usage"), format!("Usage {said}"));
    assert_eq!(screen.label("usage"), read);
    assert_eq!(screen.is_there("bar-usage"), has_bar, "{said}");
  }
}

#[test]
fn usage_card_bar_says_its_share_and_is_empty_only_at_nothing() {
  for (percent, fill) in [
    (0, None),
    (1, Some(2.0)),
    (71, Some(14.0)),
    (92, Some(18.0)),
    (100, Some(20.0)),
  ] {
    let mut screen = shown(card(0, vec![Allowance::Limit(limit(WEEK, percent))], false));
    let said = |screen: &mut Screen, name| screen.said("bar-usage", name).unwrap();
    assert_eq!(said(&mut screen, "a11y_role"), "meter");
    assert_eq!(said(&mut screen, "a11y_name"), "Week");
    assert_eq!(said(&mut screen, "a11y_valuenow"), percent.to_string());
    assert_eq!(said(&mut screen, "a11y_valuetext"), format!("{percent}% used"));
    let bar = screen.bounds("bar-usage");
    assert_eq!((bar.width, bar.height), (24.0, 8.0));
    let inside = screen.painted().into_iter().filter(|quad| quad.height == 4.0);
    let inside: Vec<f32> = inside.map(|quad| quad.width).collect();
    assert_eq!(inside, Vec::from_iter(fill), "{percent}");
  }
}

#[test]
fn usage_card_is_orange_where_little_is_left() {
  let week = |percent| resets(WEEK, percent, "2026-03-16 09:00");
  for theme in both() {
    for (allowances, heading, orange) in [
      (vec![week(46), week(89)], 1, vec![]),
      (vec![week(46), week(90)], 1, vec!["usage", "usage-1"]),
      (vec![extra(320, 2000)], 0, vec![]),
      (vec![extra(1850, 2000)], 0, vec!["usage", "usage-0"]),
      (vec![balance(dollars(100))], 0, vec![]),
      (vec![balance(dollars(99))], 0, vec!["usage", "usage-0"]),
      (vec![balance(money(7_000_000, "CNY"))], 0, vec![]),
      (vec![balance(money(6_990_000, "CNY"))], 0, vec!["usage", "usage-0"]),
    ] {
      let mut paper = Paper(shown_in(theme, card(heading, allowances.clone(), true)));
      paper.hold_still();
      let mut ids = paper.ids("usage");
      let attention = rgb(Shade::Attention, theme);
      ids.retain(|id| last_ink(&mut paper, id) == attention);
      assert_eq!(ids, orange, "{allowances:?}");
    }
    for (percent, fills, else_not) in [(89, Shade::Link, Shade::Attention), (90, Shade::Attention, Shade::Link)] {
      let mut paper = Paper(shown_in(theme, card(0, vec![week(percent)], false)));
      paper.hold_still();
      let shades = paper.shades_of(theme);
      assert!(shades.contains(&fills) && !shades.contains(&else_not), "{shades:?}");
    }
  }
}

#[test]
fn usage_card_is_orange_while_the_work_goes_beyond_the_plan() {
  let week = resets(WEEK, 100, "2026-03-16 09:00");
  for theme in both() {
    for beyond in [extra(320, 2000), Allowance::Credits(Credits::Left(587))] {
      let mut paper = Paper(shown_in(
        theme,
        Usage {
          goes_beyond_the_plan: true,
          ..card(1, vec![week.clone(), beyond.clone()], true)
        },
      ));
      paper.hold_still();
      let is_orange =
        ["usage", "usage-0", "usage-1"].map(|id| last_ink(&mut paper, id) == rgb(Shade::Attention, theme));
      assert_eq!(is_orange, [true, true, false], "{beyond:?}");
    }
  }
}

#[test]
fn usage_card_says_where_money_came_from() {
  let of = |paid_in, given| {
    Allowance::Balance(Balance {
      left: dollars(842),
      paid_in,
      given,
    })
  };
  for (allowance, rows) in [
    (
      of(Some(dollars(642)), Some(dollars(200))),
      vec!["Paid in $6.42", "Given by DeepSeek $2.00"],
    ),
    (of(Some(dollars(842)), None), vec!["Paid in $8.42"]),
    (of(None, None), vec!["Balance $8.42 left"]),
  ] {
    let screen = shown(card(0, vec![allowance], true));
    let said: Vec<String> = screen.ids("usage-").iter().map(|id| says(&screen, id)).collect();
    assert_eq!(said, rows);
  }
}

#[test]
fn usage_card_cuts_only_the_name_of_a_model() {
  let without_end = Allowance::ExtraUsage(ExtraUsage {
    spent: Money {
      millionths: 1_204_500_000,
      currency_code: "EUR".into(),
    },
    of: None,
  });
  let of_fable = Limit {
    resets_at: Some(now() + 9 * DAY),
    ..limit(WEEK, 100)
  };
  let all = vec![
    of_model(FABLE, of_fable),
    extra(320, 2000),
    without_end,
    balance(money(i64::MIN, "USD")),
  ];
  for heading in 0..all.len() {
    let mut screen = shown(card(heading, all.clone(), true));
    for id in ["usage", "usage-0", "usage-1", "usage-2", "usage-3"] {
      assert_eq!(screen.sticks_out_of(id), [""; 0], "{id} with {heading} in the heading");
    }
  }
  let screen = shown(card(0, all, true));
  assert_eq!(says(&screen, "usage"), format!("Usage Week, {FABLE} · 100% used"));
}

#[test]
fn usage_card_tells_the_limits_of_models_apart_whenever_they_reset() {
  for days in 0..9 {
    let week = Limit {
      resets_at: Some(time("2026-03-13 00:00") + days * DAY),
      ..limit(WEEK, 100)
    };
    let models = ["Fable", "Opus", "Sonnet"];
    let all = models.map(|model| of_model(model, week.clone()));
    for (heading, of_heading) in models.into_iter().enumerate() {
      let mut screen = shown(card(heading, all.to_vec(), true));
      is_whole_in(&mut screen, "usage", &format!("Week, {of_heading}"));
      for (at, name) in models.into_iter().enumerate() {
        is_whole_in(&mut screen, &format!("usage-{at}"), &format!("Week, {name}"));
      }
      assert_eq!(screen.sticks_out_of("usage-2"), [""; 0], "{days}");
    }
  }
}

#[test]
fn usage_card_keeps_its_longest_headings_whole() {
  let unknown = Limit {
    minutes: None,
    ..limit(0, 100)
  };
  for (allowance, name) in [
    (extra(320, 2000), "Extra usage"),
    (Allowance::Limit(limit(30 * 24 * 60, 100)), "Month"),
    (Allowance::Limit(unknown.clone()), "Limit"),
    (of_model("Fable", unknown), "Limit, Fable"),
  ] {
    let mut screen = shown(card(0, vec![allowance], false));
    is_whole_in(&mut screen, "usage", name);
    assert_eq!(screen.sticks_out_of("usage"), [""; 0], "{name}");
  }
}

#[test]
fn usage_card_renders_alone_with_a_new_number() {
  let shares = Signal::new(71);
  let still = card(0, vec![balance(dollars(842))], false);
  let given = card(1, plan(71), true);
  let mut screen = {
    let shares = shares.clone();
    Screen::of(DETAILS, move |_| {
      let changing = Usage {
        allowances: plan(shares.get()).into(),
        ..given.clone()
      };
      Column::new()
        .child(Element::from(changing))
        .child(Column::new().key("still").child(still.clone()))
        .into()
    })
  };
  let renders = screen.renders(|screen| {
    shares.set(72);
    screen.settle();
  });
  assert_eq!(renders.get("UsageCard"), Some(&1), "{renders:?}");
}
