//! Who can answer: agents, their accounts, limits and models, and what a message goes with.

use std::time::Duration;

use simpleharness::desk::Desk;
use simpleharness::known::{AtLimit, Mend, Said};
use simpleharness::place::{Dialog, Place};
use simpleharness_link::agent::Limit;
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::turn::FailureKind;

use crate::support::scene::{self, CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, NORTHWIND, OLLAMA, PERSONAL, TEAM, time};
use crate::support::stage::Stage;

fn agents(desk: &Desk) -> Vec<(String, Vec<String>)> {
  let agents = desk.known.agents().into_iter();
  agents
    .map(|agent| {
      let accounts = agent.accounts.into_iter().map(|account| account.name);
      (agent.kind.name().to_owned(), accounts.collect())
    })
    .collect()
}

#[test]
fn who_is_there_with_their_accounts_in_order() {
  let stage = Stage::drawn();
  let names = |agent: &str, accounts: &[&str]| {
    let accounts = accounts.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    (agent.to_owned(), accounts)
  };
  assert_eq!(
    agents(&stage.desk()),
    [
      names("Claude Code", &["Personal", "Work"]),
      names("Codex", &["Work", "Northwind client"]),
      names("DeepSeek", &["Main", "Team"]),
      names("OpenRouter", &["Main"]),
      names("Ollama in the studio", &["Main"]),
    ]
  );

  // DeepSeek is there before anybody has a key for it.
  let stage = Stage::new();
  let first = agents(&stage.desk());
  assert_eq!(first[2], names("DeepSeek", &[]));
  assert_eq!(first.len(), 3);
}

#[test]
fn who_is_at_the_limit_and_until_when() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let until = Some(time("2026-03-12 16:00"));
  let at_limit = AtLimit { until, model: None };
  assert_eq!(desk.known.limit(PERSONAL, None), Some(at_limit.clone()));
  assert_eq!(desk.known.limit(PERSONAL, Some("claude-opus-5-6")), Some(at_limit));
  assert_eq!(desk.known.limit(CLAUDE, None), None);

  stage.wait(Duration::from_secs(100 * 60));
  stage.until("it is over by itself", || desk.known.limit(PERSONAL, None).is_none());
}

#[test]
fn who_is_at_the_limit_of_one_model() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let until = Some(time("2026-03-16 09:00"));
  stage.change(|world| {
    let limit = |model: Option<&str>, until| Limit {
      account: CLAUDE.to_owned(),
      model: model.map(str::to_owned),
      until,
    };
    // The one of the whole account is over, and says nothing about the other one.
    world.limits = vec![limit(None, Some(time("2026-03-12 14:00"))), limit(Some("Opus"), until)];
  });
  let of_opus = Some(AtLimit {
    until,
    model: Some("Opus".to_owned()),
  });
  stage.until("the limit is known", || {
    desk.known.limit(CLAUDE, Some("claude-opus-5-6")) == of_opus
  });
  assert_eq!(desk.known.limit(CLAUDE, Some("claude-sonnet-5-6")), None);
  assert_eq!(desk.known.limit(CLAUDE, None), None, "others of its models work");
}

#[test]
fn who_does_not_work_and_what_helps() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  for (account, helps) in [
    (CLAUDE, None),
    // It is only at its limit, and nothing helps against that.
    (PERSONAL, None),
    (NORTHWIND, Some(Mend::SignIn)),
    (TEAM, Some(Mend::ReplaceKey)),
    (OLLAMA, None),
  ] {
    stage.until("it is known how the account stands", || {
      desk.known.standing(account).get() != Said::Asking
    });
    assert_eq!(desk.known.mends(account), helps, "{account}");
  }
  assert_eq!(desk.known.mend(OLLAMA, &FailureKind::KeyRefused), Some(Mend::AddKey));
  assert_eq!(desk.known.mend(CLAUDE, &FailureKind::NotInstalled), Some(Mend::Install));
  assert_eq!(desk.known.mend(CLAUDE, &FailureKind::Other), None);
}

#[test]
fn who_is_helped() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.help(NORTHWIND, Mend::SignIn);
  stage.until("the runner was asked to sign in", || {
    let asked = stage.asked(|ask| match ask {
      Ask::SignIn(account) => Some(account.clone()),
      _ => None,
    });
    asked == [NORTHWIND]
  });

  desk.help(TEAM, Mend::ReplaceKey);
  let open = desk.dialogs.all().get_untracked();
  let key = Dialog::Key {
    account: TEAM.to_owned(),
  };
  assert_eq!(open[0].dialog(), &key);

  desk.help(CODEX, Mend::Install);
  let shown = stage.shown();
  assert_eq!(shown.last().unwrap(), "https://developers.openai.com/codex/cli");
}

#[test]
fn who_has_which_model() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  for account in [CLAUDE, CODEX, DEEPSEEK] {
    stage.until("its models are known", || {
      matches!(desk.known.models(account).get(), Said::Is(_))
    });
  }
  let name = |account, model| desk.known.model_name(account, model);
  assert_eq!(name(CLAUDE, None).as_deref(), Some("Opus 5.6"));
  assert_eq!(name(CLAUDE, Some("claude-haiku-5-5")).as_deref(), Some("Haiku 5.5"));
  // One that was typed, or is not listed any more.
  assert_eq!(name(CODEX, Some("gpt-7-nova")).as_deref(), Some("gpt-7-nova"));
  // An account that was set to nothing begins with the first of its list.
  stage.change(|world| {
    for account in &mut world.settings.accounts {
      account.model = None;
    }
  });
  stage.until("the default is known", || {
    name(CODEX, None).as_deref() == Some("GPT-6.3-Astra")
  });
}

#[test]
fn who_answers_the_next_message() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let with = |account: &str, model: &str, effort: Option<&str>| With {
    account: account.to_owned(),
    model: Some(model.to_owned()),
    effort: effort.map(str::to_owned),
  };
  // What the settings say.
  let chat = desk.known.shown().get_untracked();
  let opus = with(CLAUDE, "claude-opus-5-6", Some("high"));
  assert_eq!(chat.goes_with(), Some(opus.clone()));
  assert_eq!(chat.mode(), Mode::Write);

  // What the project says goes before.
  stage.change(|world| {
    let project = &mut world.settings.projects[0];
    (project.start_with, project.mode) = (Some(CODEX.to_owned()), Some(Mode::Read));
  });
  let astra = with(CODEX, "gpt-6.3-astra", Some("medium"));
  stage.until("the project begins with Codex", || {
    chat.goes_with() == Some(astra.clone())
  });
  assert_eq!(chat.mode(), Mode::Read);

  // Then what the last turn went with, and before all what the person has chosen.
  let flash = with(DEEPSEEK, "deepseek-flash", None);
  chat.answers.set(Some(scene::deepseek_flash().into()));
  assert_eq!(chat.goes_with(), Some(flash));
  chat.chosen.set(Some(opus.clone()));
  chat.chosen_mode.set(Some(Mode::Autopilot));
  assert_eq!(chat.goes_with(), Some(opus));
  assert_eq!(chat.mode(), Mode::Autopilot);

  // An account that is gone answers nothing any more, and without any nobody does.
  stage.change(|world| world.settings.accounts.retain(|account| account.id == CODEX));
  stage.until("Codex is the only one", || chat.goes_with() == Some(astra.clone()));
  stage.change(|world| world.settings.accounts.clear());
  stage.until("nobody is there", || chat.goes_with().is_none());
}

#[test]
fn who_works_in_which_mode() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.places.go(Place::Chat(CSV));
  let chat = desk.known.shown().get_untracked();
  assert_eq!(chat.project.get_untracked().as_deref(), Some(FERRY_TIMES));
  assert_eq!(chat.mode(), Mode::Write);
  stage.chat(CSV, |chat| chat.listed.mode = Mode::Autopilot);
  stage.until("the mode is another one", || chat.mode() == Mode::Autopilot);
}
