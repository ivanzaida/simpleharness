use std::sync::Arc;

use lurq::components::Column;
use simpleharness_ui::accounts::{Help, Keyed, Said, card};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::usage::{AccountUsage, Allowance, Credits, NotAnswered, Says, heading};

use crate::show::{Shown, component};
use crate::used::{Used, balance, dollars, extra_usage, limit, of_model, of_unknown_length};

const PAGE: f32 = 656.0;
const NARROWEST: f32 = 404.0;
const HOURS: u64 = 5 * 60;
const WEEK: u64 = 7 * 24 * 60;

fn numbers(allowances: Vec<Allowance>) -> Says {
  Says::Numbers {
    allowances: allowances.into(),
    not_answered: None,
  }
}

fn account(id: &str, agent: &str, name: &str, says: Says, helps: Option<Help>) -> AccountUsage {
  AccountUsage {
    id: format!("usage-{id}").into(),
    agent: agent.to_owned(),
    name: name.to_owned(),
    says,
    helps,
    is_busy: false,
    on_press: Arc::new(|_| {}),
  }
}

pub fn of_an_account(now: u64) -> Shown {
  let used = Used { now };
  let claude = |id, name, says| account(id, "Claude Code", name, says, None);
  let one = |id, name, allowance| claude(id, name, numbers(vec![allowance]));
  let money = |id, cents| {
    let left = numbers(vec![balance(dollars(cents))]);
    account(id, "DeepSeek", "Main", left, Some(Help::AddMoney))
  };
  let before = Says::Numbers {
    allowances: Arc::new([limit(WEEK, 62, used.on_wednesday())]),
    not_answered: Some(NotAnswered {
      why: "Claude Code didn’t answer".to_owned(),
      numbers_from: now - 10 * 60_000,
    }),
  };
  let not_answered = Says::Nothing(Said::trouble("Claude Code didn’t answer"));
  let signed_out = Says::Nothing(Said::trouble("Signed out"));
  let used_up = limit(HOURS, 100, used.in_minutes(100));
  let unknown = vec![of_unknown_length(61), of_model("Fable", of_unknown_length(12))];
  let long = vec![
    limit(WEEK, 61, used.on_sunday()),
    of_model("GPT-6.3-Codex-Spark", used.hours(46)),
  ];
  let all = numbers(vec![
    used_up.clone(),
    limit(WEEK, 62, used.on_wednesday()),
    used.week_of("Fable", 12),
    extra_usage(),
  ]);
  component("usage::AccountUsage")
    .on(Shade::Raised)
    .within(PAGE, "A limit", one("limit", "Work", used.hours(46)))
    .within(
      PAGE,
      "Nearly used up",
      one("nearly", "Harbour office team of the north", used.week(92)),
    )
    .within(PAGE, "Used up", one("used-up", "Personal", used_up))
    .within(
      PAGE,
      "Limits of unknown length",
      claude("unknown", "Work", numbers(unknown)),
    )
    .within(
      PAGE,
      "A limit of a model with a long name",
      account(
        "model",
        "Codex",
        "Harbour office team of the north",
        numbers(long),
        None,
      ),
    )
    .within(PAGE, "Extra usage", one("extra", "Work", extra_usage()))
    .within(PAGE, "Money", money("money", 842))
    .within(PAGE, "Little money", money("little", 42))
    .within(
      PAGE,
      "Credits",
      one("credits", "Work", Allowance::Credits(Credits::Left(587))),
    )
    .within(
      PAGE,
      "Asked for the first time",
      claude("asked", "Personal", Says::Asks),
    )
    .within(
      PAGE,
      "Not answered, with numbers from before",
      claude("before", "Personal", before),
    )
    .within(PAGE, "Not answered", claude("not-answered", "Personal", not_answered))
    .within(
      PAGE,
      "Signed out",
      account(
        "signed-out",
        "Codex",
        "Northwind client",
        signed_out,
        Some(Help::SignIn),
      ),
    )
    .within(
      NARROWEST,
      "In the narrowest window",
      claude("narrow", "Harbour office team", all),
    )
}

pub fn of_all_accounts(now: u64) -> Shown {
  let used = Used { now };
  let claude = [
    account(
      "all-personal",
      "Claude Code",
      "Personal",
      numbers(vec![
        limit(HOURS, 100, used.in_minutes(100)),
        limit(WEEK, 62, used.on_wednesday()),
      ]),
      None,
    ),
    account(
      "all-work",
      "Claude Code",
      "Work",
      numbers(used.plan(71).into_iter().chain([extra_usage()]).collect()),
      None,
    ),
  ];
  let codex = [
    account(
      "all-codex",
      "Codex",
      "Work",
      numbers(vec![
        limit(WEEK, 61, used.on_sunday()),
        Allowance::Credits(Credits::Left(587)),
      ]),
      None,
    ),
    account(
      "all-northwind",
      "Codex",
      "Northwind client",
      Says::Nothing(Said::trouble("Signed out")),
      Some(Help::SignIn),
    ),
  ];
  let money = |id, agent, cents| {
    let left = numbers(vec![balance(dollars(cents))]);
    account(id, agent, "Main", left, Some(Help::AddMoney))
  };
  let deepseek = [
    money("all-deepseek", "DeepSeek", 842),
    account(
      "all-team",
      "DeepSeek",
      "Team",
      Says::Nothing(Said::trouble("DeepSeek doesn’t accept the key")),
      Some(Help::ReplaceKey),
    ),
  ];
  let open_router = [money("all-openrouter", "OpenRouter", 1420)];
  let agents = [
    ("Claude Code", claude.to_vec()),
    ("Codex", codex.to_vec()),
    ("DeepSeek", deepseek.to_vec()),
    ("OpenRouter", open_router.to_vec()),
  ];
  let agents = agents.into_iter().map(|(agent, accounts)| Keyed {
    key: agent.into(),
    agent: Column::new()
      .child(heading(&format!("usage-of-{agent}"), agent))
      .with_children(accounts),
  });
  component("usage::heading").within(PAGE, "Above the accounts of each agent", card(agents))
}
