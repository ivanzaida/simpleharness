use std::collections::BTreeMap;
use std::time::Duration;

use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::{Account, AgentKind, Change};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::words::in_one_line;

use super::rows;
use crate::agents::{fails, not_installed, signed_out, stands};
use crate::support::scene::{self, CLAUDE, CODEX, DEEPSEEK, NORTHWIND, OLLAMA, OPENROUTER, PERSONAL, TEAM};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::usage::{self, asked, is_asked, limits, money, says, week};
use crate::support::world::{World, refusal};

const MINUTE: Duration = Duration::from_secs(60);

fn on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.settle();
  stage.forget_asked();
  screen.desk.places.go(Place::Settings(Page::Usage));
  screen.awaits_id("settings-page");
  screen.settle();
  screen
}

fn row(account: &str) -> String {
  format!("usage-{account}")
}

fn dialog(screen: &Screen<'_>) -> Option<Dialog> {
  let open = screen.desk.dialogs.all().get_untracked();
  open.last().map(|opened| opened.dialog().clone())
}

fn fails_now(world: &mut World, account: &str, refusal: Refusal) {
  stands(world, account, Err(refusal));
  world.asks_for_usage(account, true, scene::now());
}

fn has_never_said(world: &mut World, account: &str, refusal: Refusal) {
  fails_now(world, account, refusal);
  world.usage_of(account, |own| own.said = None);
}

fn all() -> Vec<(String, bool)> {
  let all = [PERSONAL, CLAUDE, CODEX, NORTHWIND, DEEPSEEK, TEAM, OPENROUTER, OLLAMA];
  all.map(|account| (account.to_owned(), false)).to_vec()
}

#[test]
fn usage_page_has_all_accounts_in_the_order_of_the_agents() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  for (account, expected) in [
    (
      PERSONAL,
      &[
        "5 hours 100% used back at 16:00",
        "Week 62% used resets on Wednesday at 01:00",
      ][..],
    ),
    (
      CLAUDE,
      &[
        "5 hours 46% used resets at 16:40",
        "Week 71% used resets on Monday at 09:00",
        "Week, Fable 12% used resets on Monday at 09:00",
        "Extra usage 16% used $16.80 of $20.00 left",
      ],
    ),
    (CODEX, &["Week 61% used resets on Sunday at 13:30", "Credits 587 left"]),
    (NORTHWIND, &["Signed out Sign in"]),
    (DEEPSEEK, &["Balance $8.42 left Add money"]),
    (TEAM, &["DeepSeek doesn’t accept the key Replace key"]),
    (OPENROUTER, &["Balance $14.20 left Add money"]),
  ] {
    assert_eq!(rows(&screen, &row(account)), expected, "{account}");
  }
  let order = [
    "usage-of-Claude Code",
    &row(PERSONAL),
    &row(CLAUDE),
    "usage-of-Codex",
    &row(CODEX),
    &row(NORTHWIND),
    "usage-of-DeepSeek",
    &row(DEEPSEEK),
    &row(TEAM),
    "usage-of-OpenRouter",
    &row(OPENROUTER),
  ];
  let tops = order.map(|id| screen.bounds(id).y);
  assert!(tops.is_sorted_by(|above, below| above < below), "{tops:?}");
  assert!(!screen.is_there(&row(OLLAMA)));
  assert!(screen.shows("Updated 2 minutes ago. Ollama in the studio doesn’t say what is left."));
  assert_eq!(screen.sticks_out_of("settings-page"), [""; 0]);
}

#[test]
fn usage_page_does_what_the_page_of_the_agents_does() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  screen.click(&format!("replace-key-{}", row(TEAM)));
  let account = TEAM.to_owned();
  assert_eq!(dialog(&screen), Some(Dialog::Key { account }));
  screen.settle();
  screen.key("Esc");
  screen.settle();

  let sign_in = format!("sign-in-{}", row(NORTHWIND));
  screen.click(&sign_in);
  screen.awaits_id(&format!("cancel-{}", row(NORTHWIND)));
  assert_eq!(rows(&screen, &row(NORTHWIND)), ["Waiting for your browser Cancel"]);
  // It stands where "Sign in" was, and is no second press of that.
  screen.wait(DOUBLE);
  screen.click(&format!("cancel-{}", row(NORTHWIND)));
  screen.awaits_id(&sign_in);

  let mut world = usage::all_told();
  has_never_said(&mut world, CLAUDE, not_installed());
  let no_key = world.settings.accounts.iter_mut().find(|own| own.id == TEAM);
  no_key.unwrap().key = None;
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert_eq!(rows(&screen, &row(CLAUDE)), ["Not installed How to install"]);
  screen.click(&format!("how-to-install-{}", row(CLAUDE)));
  screen.awaits_id("agent-instructions");
  assert!(stage.shown().is_empty());
  screen.click("agent-instructions");
  assert_eq!(stage.shown(), ["https://code.claude.com/docs/en/setup"]);
  screen.key("Esc");
  screen.settle();
  screen.click(&format!("add-key-{}", row(TEAM)));
  let account = TEAM.to_owned();
  assert_eq!(dialog(&screen), Some(Dialog::Key { account }));
}

#[test]
fn usage_page_leads_to_where_money_is_added() {
  let mut world = usage::all_told();
  let own = AgentKind::Api {
    name: "Gateway".to_owned(),
    address: "https://gateway.example/v1".parse().unwrap(),
    images: false,
  };
  world.settings.accounts.push(Account {
    id: "gateway".to_owned(),
    agent: own,
    ..world.settings.accounts[0].clone()
  });
  world.quotas.insert("gateway".to_owned(), money(300));
  world.asks_for_usage("gateway", true, scene::now());
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  for account in [DEEPSEEK, OPENROUTER] {
    screen.click(&format!("add-money-{}", row(account)));
    screen.settle();
  }
  assert_eq!(
    stage.shown(),
    [
      "https://platform.deepseek.com/top_up",
      "https://openrouter.ai/settings/credits"
    ]
  );
  assert_eq!(rows(&screen, &row("gateway")), ["Balance $3.00 left"]);
  assert!(
    !screen.is_there(&format!("add-money-{}", row("gateway"))),
    "nobody knows its page"
  );
}

#[test]
fn usage_page_keeps_the_numbers_from_before() {
  for (refusal, says_so, button) in [
    (
      refusal("The service is not reached."),
      "The service is not reached.",
      None,
    ),
    (signed_out(), "Signed out", Some("sign-in")),
  ] {
    let mut world = usage::all_told();
    fails_now(&mut world, CODEX, refusal);
    let stage = Stage::with(world);
    let screen = on(&stage);
    let shown = rows(&screen, &row(CODEX));
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert!(shown[0].contains("61% used"), "{shown:?}");
    assert!(shown[2].contains(says_so.trim_end_matches('.')), "{shown:?}");
    assert!(shown[2].contains("14:18"), "it says from when they are: {shown:?}");
    let helps = button.is_some_and(|button| screen.is_there(&format!("{button}-{}", row(CODEX))));
    assert_eq!(helps, button.is_some());
  }
}

#[test]
fn usage_page_asks_for_all_accounts_once() {
  let stage = Stage::with(usage::world());
  let mut screen = on(&stage);
  assert_eq!(asked(&stage), all());
  stage.forget_asked();
  screen.resize(900, 420);
  screen.scroll("settings-page", 1000.0);
  screen.wait(60 * MINUTE);
  assert_eq!(asked(&stage), [], "it is not asked for because something renders");

  stage.change(|world| {
    let new = Account {
      id: "account-new".to_owned(),
      name: "Second".to_owned(),
      ..world.settings.accounts[0].clone()
    };
    world.settings.accounts.push(new);
  });
  screen.awaits_id(&row("account-new"));
  screen.settle();
  assert_eq!(asked(&stage), [("account-new".to_owned(), false)]);
}

#[test]
fn usage_page_refreshes_all_accounts() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  stage.forget_asked();
  screen.click("refresh-usage");
  screen.awaits("Updated just now.");
  let again: Vec<_> = all().into_iter().map(|(account, _)| (account, true)).collect();
  assert_eq!(asked(&stage), again);

  let is_turning = |screen: &mut Screen<'_>| screen.said("refresh-usage", "a11y_busy").as_deref() == Some("true");
  assert!(!is_turning(&mut screen));
  is_asked(&stage, CLAUDE, true);
  screen.until("it turns", is_turning);
  stage.forget_asked();
  screen.click("refresh-usage");
  screen.settle();
  assert_eq!(asked(&stage), [], "they are asked already");
  is_asked(&stage, CLAUDE, false);
  screen.until("it stands", |screen| !is_turning(screen));
  screen.click("refresh-usage");
  screen.settle();
  assert_eq!(asked(&stage), again);
}

#[test]
fn usage_page_does_not_refresh_while_the_runner_is_gone() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  is_asked(&stage, CLAUDE, true);
  screen.settle();
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
  stage.forget_asked();
  assert_ne!(screen.said("refresh-usage", "a11y_busy").as_deref(), Some("true"));
  screen.desk.known.refresh_usage();
  screen.settle();
  assert_eq!(asked(&stage), []);
  assert!(screen.shows("71% used"), "what was known stays");
}

#[test]
fn usage_page_shows_an_answer_that_comes_after_it_was_left() {
  let stage = Stage::with(usage::world());
  let mut screen = Screen::on(&stage);
  let held = stage.holds_news();
  screen.desk.places.go(Place::Settings(Page::Usage));
  screen.settle();
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  held.go();
  screen.settle();
  stage.forget_asked();
  screen.desk.places.go(Place::Settings(Page::Usage));
  screen.awaits("$8.42 left");
  assert!(!screen.shows("Asking"));
}

#[test]
fn usage_page_follows_an_account_that_signs_out_and_one_that_is_removed() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  stage.change(|world| {
    has_never_said(world, CODEX, signed_out());
  });
  screen.awaits_id(&format!("sign-in-{}", row(CODEX)));
  assert_eq!(rows(&screen, &row(CODEX)), ["Signed out Sign in"]);

  let known = screen.desk.known.clone();
  for account in [CODEX, NORTHWIND] {
    let removed = stage.block_on(known.ask(Ask::Change(Change::RemoveAccount(account.to_owned()))));
    assert!(removed.is_ok(), "{removed:?}");
  }
  screen.until("the agent is gone with its last account", |screen| {
    !screen.is_there("usage-of-Codex")
  });
}

#[test]
fn usage_page_says_who_is_asked_and_does_not_flash() {
  let mut world = usage::world();
  world.standings.clear();
  let stage = Stage::with(world);
  let held = stage.holds(|ask| matches!(ask, Ask::Usage { .. }));
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::Usage));
  screen.settle();
  assert!(rows(&screen, &row(CODEX))[0].contains("Asking Codex"));
  assert!(!screen.shows("Updated"));
  assert!(
    !screen.is_there(&row(OLLAMA)),
    "it could say that it never says anything"
  );
  held.go();
  screen.awaits("61% used");
  screen.awaits("Ollama in the studio doesn’t say what is left.");
}

#[test]
fn usage_page_without_an_account_leads_to_the_agents() {
  let mut world = usage::world();
  world.settings.accounts.clear();
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert!(screen.shows("No account yet") && !screen.is_there("refresh-usage"));
  assert_eq!(asked(&stage), []);
  screen.picture("settings-usage-without-an-account");
  screen.click("add-account");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Settings(Page::Agents));
}

#[test]
fn usage_page_begins_to_follow_with_the_first_account() {
  let mut world = usage::all_told();
  let accounts = std::mem::take(&mut world.settings.accounts);
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert!(screen.shows("No account yet"));
  stage.change(|world| world.settings.accounts = accounts);
  screen.awaits("71% used");
  says(&stage, CLAUDE, limits([week(72, "2026-03-16 09:00")]));
  screen.awaits("72% used");
}

#[test]
fn usage_page_says_when_the_oldest_number_was_said() {
  let mut world = usage::all_told();
  world.usage_of(OPENROUTER, |own| {
    own.said.as_mut().unwrap().at -= 57 * 60_000;
  });
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  for (passes, expected) in [
    (0, "Updated 59 minutes ago."),
    (1, "Updated 1 hour ago."),
    (60 * 22, "Updated 23 hours ago."),
    (60, "Updated 1 day ago."),
    (60 * 24, "Updated 2 days ago."),
    (60 * 24 * 5, "Updated on 12 March."),
  ] {
    screen.wait(passes * MINUTE);
    screen.awaits(expected);
  }
}

#[test]
fn usage_page_has_a_hundred_accounts_and_renders_only_the_one_that_is_new() {
  let mut world = usage::all_told();
  for number in 0..100 {
    let id = format!("account-{number}");
    let account = Account {
      id: id.clone(),
      name: "Work".to_owned(),
      ..world.settings.accounts[0].clone()
    };
    world.settings.accounts.push(account);
    world.quotas.insert(id.clone(), limits([week(50, "2026-03-16 09:00")]));
    world.asks_for_usage(&id, true, scene::now());
  }
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert_eq!(asked(&stage).len(), 108);
  let renders = screen.renders(|screen| {
    says(screen.stage, "account-7", limits([week(51, "2026-03-16 09:00")]));
    screen.awaits("51% used");
    screen.settle();
  });
  let expected = BTreeMap::from([("Account", 1), ("Below", 1), ("UsageOfAccount", 1)]);
  assert_eq!(renders, expected);
}

#[test]
fn usage_page_has_the_reason_of_a_sign_in_that_failed() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  let to = SignInTo::Account(NORTHWIND.to_owned());
  screen.click(&format!("sign-in-{}", row(NORTHWIND)));
  screen.awaits_id(&format!("cancel-{}", row(NORTHWIND)));
  stage.sign_in_fails(&to, "The browser said no.");
  screen.awaits("The browser said no.");
  assert!(screen.is_there(&format!("sign-in-{}", row(NORTHWIND))));
  screen.click(&format!("sign-in-{}", row(NORTHWIND)));
  screen.awaits_id(&format!("cancel-{}", row(NORTHWIND)));
  stage.signs_in(&to);
  screen.until("it is asked anew", |screen| {
    asked(screen.stage)
      .iter()
      .filter(|(account, _)| account == NORTHWIND)
      .count()
      >= 1
      && !screen.is_there(&format!("sign-in-{}", row(NORTHWIND)))
  });
}

#[test]
fn usage_page_has_what_no_button_mends_in_the_words_of_the_runner() {
  let told = "OpenRouter cannot be reached.";
  let unreached = fails(FailureKind::Other, told);
  let mut world = usage::all_told();
  has_never_said(&mut world, OPENROUTER, unreached);
  let stage = Stage::with(world);
  let screen = on(&stage);
  assert_eq!(rows(&screen, &row(OPENROUTER)), [told]);
}

#[test]
fn usage_page_stands_where_it_is_drawn() {
  let stage = Stage::with(usage::all_told());
  let mut screen = on(&stage);
  screen.picture("settings-usage");
}

#[test]
fn usage_page_writes_out_what_hides_in_the_name_of_an_api() {
  let name = "Studio\u{202e}\u{200b}";
  let mut world = usage::all_told();
  let own = world.settings.accounts.iter_mut().find(|own| own.id == OLLAMA).unwrap();
  own.agent = AgentKind::Api {
    name: name.to_owned(),
    address: "http://127.0.0.1:9/v1".parse().unwrap(),
    images: false,
  };
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert!(screen.shows(&format!("{} doesn’t say what is left.", in_one_line(name))));
  assert!(!screen.texts().contains('\u{202e}'));
}

#[test]
fn usage_used_up_is_said_on_the_page_of_the_agents_too() {
  let mut world = usage::all_told();
  world.limits.clear();
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  screen.desk.places.go(Place::Settings(Page::Agents));
  screen.awaits("Reached its limit, back at 16:00");
}

#[test]
fn usage_page_says_nothing_of_apis_that_all_say_nothing() {
  let mut world = usage::all_told();
  world.settings.accounts.retain(|account| account.id == OLLAMA);
  let stage = Stage::with(world);
  let mut screen = on(&stage);
  assert!(screen.shows("Ollama in the studio doesn’t say what is left."));
  assert!(!screen.shows("Updated") && !screen.shows("No account yet"));
}
