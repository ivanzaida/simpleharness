use std::time::Duration;

use simpleharness_link::agent::Quota;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;
use simpleharness_ui::theme::Shade;

use super::{before_the_review, goes_on_with, is_written_in, opened, rows, text_of};
use crate::support::scene::{self, CLAUDE, CODEX, DEEPSEEK, LINKS, OLLAMA, PERSONAL};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::usage::{self, all_told_with, five_hours, limits, money, says, week, week_of, with_extra};

#[test]
fn usage_of_a_chat_is_that_of_the_account_and_the_model_in_the_message_box() {
  let quota = limits([
    week(71, "2026-03-16 09:00"),
    week_of("Opus", 85, "2026-03-16 09:00"),
    week_of("Sonnet", 12, "2026-03-16 09:00"),
  ]);
  let stage = Stage::with(all_told_with(CLAUDE, quota));
  let mut screen = opened(&stage);
  assert_eq!(text_of(&screen, "usage"), "Usage Week, Opus · 85% used");
  assert_eq!(rows(&screen, "usage"), [""; 0]);
  screen.click("usage");
  let all = [
    "Week 71% · resets Mon at 09:00",
    "Week, Opus 85% · resets Mon at 09:00",
    "Week, Sonnet 12% · resets Mon at 09:00",
  ];
  assert_eq!(rows(&screen, "usage"), all);

  goes_on_with(&mut screen, CLAUDE, Some("claude-sonnet-5-6"));
  assert_eq!(text_of(&screen, "usage"), "Usage Week · 71% used");
  assert_eq!(rows(&screen, "usage"), all, "the rows are those of the account");
  goes_on_with(&mut screen, CODEX, None);
  assert_eq!(text_of(&screen, "usage"), "Usage Week · 61% used");
  assert_eq!(
    rows(&screen, "usage"),
    ["Week 61% · resets Sun at 13:30", "Credits 587 left"]
  );
  goes_on_with(&mut screen, DEEPSEEK, None);
  assert_eq!(text_of(&screen, "usage"), "Usage $8.42 left");
  assert_eq!(rows(&screen, "usage"), ["Paid in $6.42", "Given by DeepSeek $2.00"]);
  goes_on_with(&mut screen, OLLAMA, None);
  assert!(!screen.is_there("usage"), "it says nothing");
  goes_on_with(&mut screen, CLAUDE, None);
  assert_eq!(
    text_of(&screen, "usage"),
    "Usage Week, Opus · 85% used",
    "its own model is Opus"
  );
}

#[test]
fn usage_of_a_chat_has_a_card_only_while_something_is_known() {
  let stage = Stage::with(scene::world());
  let mut screen = opened(&stage);
  assert!(!screen.is_there("usage"));
  let below = |screen: &mut Screen<'_>| screen.bounds("helpers").y;
  let before = below(&mut screen);

  says(&stage, CLAUDE, limits([week(3, "2026-03-16 09:00")]));
  screen.awaits("Week · 3% used");
  assert!(screen.bounds("context").y < screen.bounds("usage").y);
  assert!(screen.bounds("usage").y < below(&mut screen));
  says(&stage, PERSONAL, limits([week(99, "2026-03-16 09:00")]));
  says(&stage, CLAUDE, Quota::default());
  screen.until("the card is gone", |screen| !screen.is_there("usage"));
  assert_eq!(below(&mut screen), before);
}

#[test]
fn usage_of_a_chat_is_orange_with_extra_usage_only_once_the_plan_is_used_up() {
  let stage = Stage::with(all_told_with(CLAUDE, with_extra(Quota::default())));
  let mut screen = opened(&stage);
  assert_eq!(text_of(&screen, "usage"), "Usage Extra usage · $16.80 left");
  assert!(!is_written_in(&mut screen, "usage", Shade::Attention));
  assert_eq!(text_of(&screen, "under-box-account"), "Work");
  says(&stage, CLAUDE, with_extra(limits([week(100, "2026-03-16 09:00")])));
  screen.awaits("Work · $16.80 left");
  assert_eq!(text_of(&screen, "usage"), "Usage Extra usage · $16.80 left");
  assert!(is_written_in(&mut screen, "usage", Shade::Attention));
}

#[test]
fn usage_of_a_chat_goes_with_its_account() {
  let stage = Stage::with(usage::all_told());
  let mut screen = opened(&stage);
  goes_on_with(&mut screen, DEEPSEEK, None);
  assert_eq!(text_of(&screen, "usage"), "Usage $8.42 left");
  let known = screen.desk.known.clone();
  let removed = stage.block_on(known.ask(Ask::Change(Change::RemoveAccount(DEEPSEEK.to_owned()))));
  assert!(removed.is_ok(), "{removed:?}");
  // The chat goes on with the account that it had before.
  screen.awaits("Week · 61% used");

  screen.open(LINKS);
  goes_on_with(&mut screen, CLAUDE, None);
  assert_eq!(text_of(&screen, "usage"), "Usage Week · 71% used");
}

#[test]
fn usage_that_is_new_renders_only_the_card() {
  let stage = Stage::with(usage::all_told());
  let mut screen = opened(&stage);
  let mut renders = |account: &str, quota: Quota| {
    let rendered = screen.renders(|screen| {
      says(screen.stage, account, quota.clone());
      let known = screen.desk.known.clone();
      screen.until("it is said", |_| {
        let own = known.usage_of(account).and_then(|own| own.said);
        own.is_some_and(|said| said.quota == quota)
      });
      screen.settle();
    });
    rendered.into_iter().collect::<Vec<_>>()
  };
  let new = |percent| limits([five_hours(46, "2026-03-12 16:40"), week(percent, "2026-03-16 09:00")]);
  assert_eq!(
    renders(CLAUDE, new(72)),
    [("Unfolding", 2), ("UsageCard", 1), ("UsageOfChat", 1)]
  );
  assert_eq!(renders(CLAUDE, new(72)), [], "it is the same number once more");
  assert_eq!(renders(PERSONAL, new(73)), [], "it is another account");
}

#[test]
fn usage_of_a_chat_is_gone_once_its_limits_have_reset() {
  let quota = limits([five_hours(95, "2026-03-12 14:21"), week(62, "2026-03-12 14:23")]);
  let stage = Stage::with(all_told_with(CLAUDE, quota));
  let mut screen = opened(&stage);
  assert_eq!(text_of(&screen, "usage"), "Usage 5 hours · 95% used");
  screen.wait(Duration::from_secs(60));
  screen.awaits("Week · 62% used");
  screen.wait(Duration::from_secs(120));
  screen.until("nothing is known any more", |screen| !screen.is_there("usage"));
}

#[test]
fn usage_of_a_chat_stands_where_it_is_drawn() {
  let nearly = limits([five_hours(46, "2026-03-12 16:40"), week(92, "2026-03-16 09:00")]);
  let beyond = with_extra(limits([
    five_hours(100, "2026-03-12 16:40"),
    week(71, "2026-03-16 09:00"),
  ]));
  for (name, account, quota) in [
    ("usage-numbers", CLAUDE, None),
    ("usage-numbers-of-money", DEEPSEEK, None),
    ("usage-nearly-used-up", CLAUDE, Some(nearly)),
    ("usage-turn-at-the-limit", PERSONAL, None),
    ("usage-going-on-with-money", CLAUDE, Some(beyond)),
    ("usage-little-money", DEEPSEEK, Some(money(42))),
  ] {
    let world = quota.map_or_else(usage::all_told, |quota| all_told_with(account, quota));
    let stage = Stage::with(before_the_review(world));
    let mut screen = opened(&stage);
    goes_on_with(&mut screen, account, None);
    if name.starts_with("usage-numbers") {
      screen.click("usage");
    }
    screen.leave();
    screen.settle();
    screen.picture(name);
  }
}
