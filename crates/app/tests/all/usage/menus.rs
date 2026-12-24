use std::time::Duration;

use simpleharness::place::{Page, Place};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::theme::Shade;

use super::{before_the_review, goes_on_with, is_written_in, opened, text_of};
use crate::agent_menu::with;
use crate::support::scene::{self, CLAUDE, CODEX, CSV, DEEPSEEK, NORTHWIND, PERSONAL, TEAM};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::usage::{self, all_told_with, asked, five_hours, limits, once, says, week, week_of};

fn press(screen: &mut Screen<'_>, id: &str) {
  // The lines of two pages can lie in the same place.
  screen.wait(DOUBLE);
  screen.click(id);
  screen.settle();
}

fn lines(screen: &mut Screen<'_>, begin: &str) -> Vec<String> {
  let mut ids = screen.ids(begin);
  // Of the lines alone: lurq names the parts of a line after it.
  ids.retain(|id| {
    let role = screen.said(id, "a11y_role");
    role.is_some_and(|role| role.starts_with("menuitem"))
  });
  ids.iter().map(|id| text_of(screen, id)).collect()
}

#[test]
fn usage_of_each_account_stands_in_the_menu_under_the_message_box() {
  let stage = Stage::with(usage::all_told());
  let mut screen = opened(&stage);
  press(&mut screen, "under-box-account");
  assert_eq!(
    lines(&mut screen, "account-"),
    ["Personal back at 16:00", "Work 71% used"]
  );
  screen.key("Esc");
  goes_on_with(&mut screen, DEEPSEEK, None);
  press(&mut screen, "under-box-account");
  assert_eq!(lines(&mut screen, "account-"), ["Main $8.42 left", "Team Key refused"]);
  screen.key("Esc");
  goes_on_with(&mut screen, CODEX, None);
  press(&mut screen, "under-box-account");
  assert_eq!(
    lines(&mut screen, "account-"),
    ["Work 61% used", "Northwind client Signed out"]
  );
}

#[test]
fn usage_in_the_menu_is_that_of_the_model_that_the_chat_goes_on_with() {
  let quota = limits([week(71, "2026-03-16 09:00"), week_of("Opus", 100, "2026-03-18 01:00")]);
  let mut world = all_told_with(CLAUDE, quota);
  world.limits.clear();
  let personal = limits([week(12, "2026-03-16 09:00"), week_of("Opus", 34, "2026-03-16 09:00")]);
  world.quotas.insert(PERSONAL.to_owned(), personal);
  world.asks_for_usage(PERSONAL, true, scene::now());
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  press(&mut screen, "under-box-account");
  assert_eq!(
    lines(&mut screen, "account-"),
    ["Personal 34% used", "Work back on Wednesday at 01:00"]
  );
  screen.key("Esc");
  goes_on_with(&mut screen, CLAUDE, Some("claude-sonnet-5-6"));
  press(&mut screen, "under-box-account");
  assert_eq!(lines(&mut screen, "account-"), ["Personal 12% used", "Work 71% used"]);
  screen.key("Esc");

  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  press(&mut screen, "account-of-agent");
  assert_eq!(
    lines(&mut screen, "show-account-"),
    ["Personal 12% used", "Work 71% used"],
    "no model is chosen yet"
  );
}

#[test]
fn usage_of_each_account_stands_at_the_top_of_the_agent_menu() {
  let stage = Stage::with(usage::all_told());
  let mut screen = opened(&stage);
  for (agent, expected) in [
    ("Claude Code", ["Personal back at 16:00", "Work 71% used"]),
    ("Codex", ["Work 61% used", "Northwind client Signed out"]),
    ("DeepSeek", ["Main $8.42 left", "Team Key refused"]),
  ] {
    press(&mut screen, "agent");
    press(&mut screen, &format!("agent-{agent}"));
    press(&mut screen, "account-of-agent");
    screen.until(agent, |screen| lines(screen, "show-account-") == expected);
    screen.key("Esc");
    screen.key("Esc");
    screen.settle();
  }
}

#[test]
fn usage_is_asked_when_something_of_it_is_about_to_be_shown() {
  let stage = Stage::with(usage::world());
  let mut screen = Screen::on(&stage);
  screen.settle();
  assert_eq!(asked(&stage), once(&[CLAUDE]), "a new chat begins with it");

  stage.forget_asked();
  screen.desk.places.go(Place::Settings(Page::General));
  screen.awaits_id("settings-page");
  screen.wait(Duration::from_secs(60 * 60));
  assert_eq!(asked(&stage), [], "nothing of it can be seen");

  screen.open(CSV);
  screen.settle();
  assert_eq!(asked(&stage), once(&[CODEX]));
  stage.forget_asked();
  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set("Thank you".to_owned());
  screen.resize(1200, 800);
  screen.wait(Duration::from_secs(60 * 60));
  assert_eq!(asked(&stage), [], "it is not asked for because something renders");

  goes_on_with(&mut screen, DEEPSEEK, None);
  assert_eq!(asked(&stage), once(&[DEEPSEEK]));
  stage.forget_asked();
  press(&mut screen, "under-box-account");
  assert_eq!(asked(&stage), once(&[DEEPSEEK, TEAM]));
  screen.key("Esc");
  screen.settle();

  stage.forget_asked();
  press(&mut screen, "agent");
  assert_eq!(asked(&stage), [], "no model was used before");
  press(&mut screen, "agent-Codex");
  assert_eq!(
    asked(&stage),
    once(&[CODEX]),
    "the menu of its accounts is not open yet"
  );
  press(&mut screen, "account-of-agent");
  assert_eq!(asked(&stage), once(&[CODEX, NORTHWIND]));
  screen.key("Esc");
  screen.key("Esc");
  screen.settle();

  stage.forget_asked();
  let used = [
    with(CLAUDE, "claude-opus-5-6", None),
    with(CLAUDE, "claude-sonnet-5-6", None),
    with(DEEPSEEK, "deepseek-flash", None),
  ];
  screen.desk.known.remembered().used.set(used.into());
  screen.settle();
  assert_eq!(asked(&stage), [], "the menu is closed");
  press(&mut screen, "agent");
  assert_eq!(asked(&stage), once(&[CLAUDE, DEEPSEEK]));
}

#[test]
fn usage_says_which_models_are_used_up_though_no_turn_was_refused() {
  const WEDNESDAY: &str = "back on Wednesday at 01:00";
  let of_opus = || week_of("Opus", 100, "2026-03-18 01:00");
  let mut world = all_told_with(PERSONAL, limits([week(62, "2026-03-18 01:00"), of_opus()]));
  world.limits.clear();
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  let used = [
    with(PERSONAL, "claude-opus-5-6", None),
    with(PERSONAL, "claude-sonnet-5-6", None),
    with(CLAUDE, "claude-opus-5-6", None),
  ];
  screen.desk.known.remembered().used.set(used.into());
  goes_on_with(&mut screen, PERSONAL, None);
  assert_eq!(text_of(&screen, "under-box-account"), format!("Personal · {WEDNESDAY}"));

  press(&mut screen, "agent");
  let says_when = |lines: Vec<String>| -> Vec<bool> { lines.iter().map(|line| line.contains(WEDNESDAY)).collect() };
  assert_eq!(says_when(lines(&mut screen, "used-")), [true, false, false]);
  screen.write("claude opus 5.6");
  screen.settle();
  assert_eq!(
    says_when(lines(&mut screen, "found-")),
    [false, true],
    "what is free comes first"
  );
  screen.key("Esc");
  screen.settle();

  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  let expected = [
    format!("Opus 5.6 {WEDNESDAY}"),
    format!("Opus 5.5 {WEDNESDAY}"),
    "Fable 5.2".to_owned(),
  ];
  assert_eq!(lines(&mut screen, "model-")[..3], expected);
  assert!(!is_written_in(&mut screen, "model-claude-opus-5-6", Shade::Text));
  assert!(is_written_in(&mut screen, "model-claude-fable-5-2", Shade::Text));
  assert!(!screen.shows("Reached its limit"));

  says(
    &stage,
    PERSONAL,
    limits([five_hours(100, "2026-03-12 16:40"), of_opus()]),
  );
  screen.awaits("Reached its limit, back at 16:40");
  assert_eq!(
    lines(&mut screen, "model-")[..3],
    expected,
    "the time of the account stands only above them"
  );
  assert!(!is_written_in(&mut screen, "model-claude-fable-5-2", Shade::Text));
}

#[test]
fn usage_in_the_menus_stands_where_it_is_drawn() {
  let of_opus = limits([week(62, "2026-03-18 01:00"), week_of("Opus", 100, "2026-03-18 01:00")]);
  let stage = Stage::with(before_the_review(usage::all_told()));
  let mut screen = opened(&stage);
  goes_on_with(&mut screen, PERSONAL, None);
  press(&mut screen, "under-box-account");
  screen.hover(&format!("account-{CLAUDE}"));
  screen.settle();
  screen.picture("usage-account-menu");
  screen.key("Esc");
  goes_on_with(&mut screen, DEEPSEEK, None);
  press(&mut screen, "under-box-account");
  screen.hover(&format!("account-{TEAM}"));
  screen.settle();
  screen.picture("usage-with-money");

  let mut world = before_the_review(all_told_with(PERSONAL, of_opus));
  world.limits.clear();
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  goes_on_with(&mut screen, PERSONAL, None);
  press(&mut screen, "agent");
  press(&mut screen, "agent-Claude Code");
  screen.hover("model-claude-fable-5-2");
  screen.settle();
  screen.picture("usage-agent-menu-model-at-the-limit");
  press(&mut screen, "account-of-agent");
  screen.picture("usage-accounts-of-agent");
}
