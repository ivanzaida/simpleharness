use std::collections::BTreeMap;
use std::time::Duration;

use simpleharness_link::agent::Quota;
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::Ended;
use simpleharness_ui::theme::Shade;

use super::{goes_on_with, is_written_in, opened, text_of};
use crate::support::scene::{self, CLAUDE, CODEX, CSV, DEEPSEEK, LINKS, PERSONAL, TEAM};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::usage::{
  self, all_told_with, asked, at_limit, extra, five_hours, limits, money, once, says, week, week_of, with_credits,
  with_extra,
};

#[test]
fn usage_stands_under_the_message_box_once_it_gets_short() {
  let full = || limits([five_hours(100, "2026-03-12 16:40"), week(71, "2026-03-16 09:00")]);
  let little = |spent| Quota {
    extra: extra(spent, Some(2000)),
    ..Quota::default()
  };
  let of_opus = |percent| {
    limits([
      week(71, "2026-03-16 09:00"),
      week_of("Opus", percent, "2026-03-16 09:00"),
    ])
  };
  let much = with_extra(limits([week(89, "2026-03-16 09:00")]));
  for (account, model, quota, expected) in [
    (CLAUDE, None, much, "Work"),
    (CLAUDE, None, limits([week(92, "2026-03-16 09:00")]), "Work · 92% used"),
    (CLAUDE, None, of_opus(92), "Work · 92% used"),
    (CLAUDE, Some("claude-sonnet-5-6"), of_opus(92), "Work"),
    (CLAUDE, None, full(), "Work · back at 16:40"),
    (CLAUDE, None, of_opus(100), "Work · back on Monday at 09:00"),
    (CLAUDE, None, with_extra(full()), "Work · $16.80 left"),
    (CLAUDE, None, little(320), "Work"),
    (CLAUDE, None, little(1980), "Work · $0.20 left"),
    (DEEPSEEK, None, money(842), "Main"),
    (DEEPSEEK, None, money(42), "Main · $0.42 left"),
    (CODEX, None, Quota::default(), "Work"),
    (TEAM, None, money(42), "Team · Key refused"),
  ] {
    let stage = Stage::with(all_told_with(account, quota.clone()));
    let mut screen = opened(&stage);
    goes_on_with(&mut screen, account, model);
    let expected = expected.to_owned();
    screen.until(&expected, |screen| text_of(screen, "under-box-account") == expected);
  }
}

#[test]
fn usage_of_an_account_that_was_refused_says_when_it_is_back() {
  let work = || with_extra(limits([week(71, "2026-03-16 09:00")]));
  let codex = || with_credits(limits([week(61, "2026-03-15 13:30")]));
  for (account, quota, until, says) in [
    (CLAUDE, work(), Some("2026-03-12 16:00"), "back at 16:00"),
    (CODEX, codex(), None, "at its limit"),
    (DEEPSEEK, money(842), None, "at its limit"),
    (DEEPSEEK, money(42), None, "$0.42 left"),
    (DEEPSEEK, money(0), Some("2026-03-12 14:35"), "back at 14:35"),
  ] {
    let mut world = all_told_with(account, quota);
    world.limits = vec![at_limit(account, None, until)];
    let name = world.settings.account(account).unwrap().name.clone();
    let stage = Stage::with(world);
    let mut screen = opened(&stage);
    goes_on_with(&mut screen, account, None);
    let expected = format!("{name} · {says}");
    screen.until(&expected, |screen| text_of(screen, "under-box-account") == expected);
    assert!(is_written_in(&mut screen, "under-box-account", Shade::Attention));
    screen.click("under-box-account");
    screen.settle();
    let line = format!("account-{account}");
    assert_eq!(text_of(&screen, &line), format!("{name} {says}"));
    assert!(
      !is_written_in(&mut screen, &line, Shade::Text),
      "{account} is not dimmed"
    );
  }
}

#[test]
fn usage_under_the_message_box_changes_by_itself() {
  let stage = Stage::with(all_told_with(CLAUDE, limits([week(89, "2026-03-12 14:25")])));
  let mut screen = opened(&stage);
  assert_eq!(text_of(&screen, "under-box-account"), "Work");
  says(&stage, CLAUDE, limits([week(90, "2026-03-12 14:25")]));
  screen.awaits("90% used");
  stage.change(|world| world.limits.push(at_limit(CLAUDE, None, Some("2026-03-12 14:23"))));
  screen.awaits("back at 14:23");
  screen.wait(Duration::from_secs(3 * 60));
  screen.awaits("90% used");
  screen.wait(Duration::from_secs(2 * 60));
  screen.until("the limit has reset", |screen| {
    text_of(screen, "under-box-account") == "Work"
  });
}

#[test]
fn usage_is_asked_for_the_account_that_a_chat_goes_on_with() {
  let mut world = usage::world();
  let links = world.chat_mut(LINKS).unwrap();
  links.begins(&scene::deepseek_flash());
  links.ends(Ended::Done);
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.settle();
  stage.forget_asked();
  let held = stage.holds(|ask| matches!(ask, Ask::Usage { account, .. } if account == DEEPSEEK));
  screen.open(LINKS);
  screen.settle();
  assert_eq!(
    asked(&stage),
    once(&[DEEPSEEK]),
    "not the one that a new chat begins with"
  );
  screen.open(CSV);
  held.go();
  screen.awaits("Week · 61% used");
  screen.settle();
  assert!(!screen.shows("$8.42 left"), "the answer is about another account");
}

#[test]
fn usage_of_other_accounts_draws_nothing_under_the_message_box() {
  let stage = Stage::with(usage::all_told());
  let mut screen = opened(&stage);
  let renders = screen.renders(|screen| {
    says(screen.stage, PERSONAL, limits([week(95, "2026-03-16 09:00")]));
    says(screen.stage, CLAUDE, limits([week(72, "2026-03-16 09:00")]));
    screen.settle();
  });
  let expected = BTreeMap::from([("UsageOfChat", 1), ("UsageCard", 1), ("Unfolding", 2)]);
  assert_eq!(renders, expected);
}
