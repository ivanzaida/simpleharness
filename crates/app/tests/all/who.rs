use std::time::Duration;

use simpleharness::desk::Desk;
use simpleharness::known::{AtLimit, Mend, Said};
use simpleharness::place::{Dialog, Place};
use simpleharness_link::agent::{Limit, Model};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::settings::AgentKind;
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
fn who_begins_a_new_chat_with_the_last_model_while_it_is_available() {
  let stage = Stage::drawn();
  let last = goes(CODEX, Some("small"), Some("high"));
  stage.change(|world| {
    world.settings.general.start_with_last = true;
    world.settings.general.last = Some(last.clone());
  });
  let desk = stage.desk();
  let chat = desk.known.shown().get_untracked();
  lists(&stage, &desk, CODEX, &[("small", &["high"])]);
  assert_eq!(chat.goes_with(), Some(last.clone()));
  assert_eq!(chat.mode(), Mode::Write);
  lists(&stage, &desk, CODEX, &[("another", &[])]);
  assert_eq!(
    chat.goes_with(),
    Some(goes(CODEX, Some("gpt-6.3-astra"), Some("medium")))
  );
  chat.chosen.set(Some(last.clone()));
  stage.change(|world| world.settings.general.last = None);
  stage.until("no remembered account", || {
    desk.known.settings().get().general.last.is_none()
  });
  assert_eq!(chat.goes_with(), Some(last.clone()));
  chat.chosen.set(None);
  stage.change(|world| {
    world.settings.general.last = Some(last.clone());
    world.settings.accounts.retain(|account| account.id != CODEX);
  });
  stage.until("Codex is gone", || desk.known.settings().get().account(CODEX).is_none());
  assert_eq!(chat.goes_with().unwrap().account, PERSONAL);
}

#[test]
fn who_is_sent_to_without_a_model_has_the_one_that_is_set_for_the_account() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = desk.known.shown().get_untracked();
  let set = goes(CODEX, Some("gpt-6.3-astra"), Some("medium"));
  chat.chosen.set(Some(goes(CODEX, None, None)));
  assert_eq!(chat.sends_with(), Some(set.clone()));
  lists(&stage, &desk, CODEX, &[("small", &[]), ("gpt-6.3-astra", &["medium"])]);
  assert_eq!(chat.sends_with(), Some(set));

  // Whoever was sent to last without one had the agent's default.
  chat.chosen.set(None);
  stage.change(|world| {
    world.settings.general.start_with_last = true;
    world.settings.general.last = Some(goes(CODEX, None, None));
  });
  stage.until("the last one is known", || {
    desk.known.settings().get().general.last.is_some()
  });
  assert_eq!(chat.sends_with(), Some(goes(CODEX, Some("small"), None)));
}

#[test]
fn who_keeps_answering_in_an_open_chat_when_the_last_account_changes() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.places.go(Place::Chat(CSV));
  let chat = desk.known.shown().get_untracked();
  stage.until("the chat has been read", || chat.is_known_who_answers());
  let before = chat.goes_with().unwrap();
  assert_eq!(before.account, CODEX);
  stage.change(|world| {
    world.settings.general.start_with_last = true;
    world.settings.general.last = Some(goes(DEEPSEEK, Some("deepseek-flash"), None));
    world.settings.general.mode = Mode::Autopilot;
  });
  stage.until("new chats start in Autopilot", || {
    desk.known.settings().get().general.mode == Mode::Autopilot
  });
  assert_eq!(chat.goes_with(), Some(before));
  assert_eq!(chat.mode(), Mode::Write);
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
      ran_as: Vec::new(),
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
  let open = desk.dialogs.all().get_untracked();
  let install = Dialog::Install {
    agent: AgentKind::Codex { own_folder: false },
    update: false,
  };
  assert_eq!(open.last().unwrap().dialog(), &install);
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
  assert_eq!(name(CODEX, Some("gpt-7-nova")).as_deref(), Some("gpt-7-nova"));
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
fn who_cannot_tell_its_models_has_them_named_by_another_account() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let name = |account, model| desk.known.model_name(account, model);
  for (account, model, says) in [
    (NORTHWIND, None, "GPT-6.3-Astra"),
    (NORTHWIND, Some("gpt-6.1-terra"), "GPT-6.1 Terra"),
    (NORTHWIND, Some("claude-opus-5-6"), "claude-opus-5-6"),
  ] {
    stage.until("another account of the agent has said it", || {
      name(account, model).as_deref() == Some(says)
    });
    stage.settle();
    assert_eq!(name(account, model).as_deref(), Some(says));
  }
}

#[test]
fn who_is_still_asked_has_its_models_named_by_an_account_that_was_asked_before() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let held = stage.holds(|ask| matches!(ask, Ask::Models(account) if account == CLAUDE));
  let name = || desk.known.model_name(CLAUDE, Some("claude-opus-5-6"));
  let asked = || {
    stage.asked(|ask| match ask {
      Ask::Models(account) => Some(account.clone()),
      _ => None,
    })
  };
  stage.forget_asked();
  assert_eq!(name().as_deref(), Some("claude-opus-5-6"));
  stage.settle();
  assert_eq!(asked(), [CLAUDE], "nobody else is asked for it");
  desk.known.models(PERSONAL);
  stage.until("another account knows it", || name().as_deref() == Some("Opus 5.6"));
  assert_eq!(desk.known.models(CLAUDE).get(), Said::Asking);
  held.go();
  stage.settle();
  assert_eq!(name().as_deref(), Some("Opus 5.6"));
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
  let chat = desk.known.shown().get_untracked();
  let opus = with(CLAUDE, "claude-opus-5-6", Some("high"));
  assert_eq!(chat.goes_with(), Some(opus.clone()));
  assert_eq!(chat.mode(), Mode::Write);

  stage.change(|world| {
    let project = &mut world.settings.projects[0];
    (project.start_with, project.mode) = (Some(CODEX.to_owned()), Some(Mode::Read));
  });
  let astra = with(CODEX, "gpt-6.3-astra", Some("medium"));
  stage.until("the project begins with Codex", || {
    chat.goes_with() == Some(astra.clone())
  });
  assert_eq!(chat.mode(), Mode::Read);

  let flash = with(DEEPSEEK, "deepseek-flash", None);
  chat.answers.set(Some(scene::deepseek_flash().into()));
  assert_eq!(chat.goes_with(), Some(flash));
  chat.chosen.set(Some(opus.clone()));
  chat.chosen_mode.set(Some(Mode::Autopilot));
  assert_eq!(chat.goes_with(), Some(opus));
  assert_eq!(chat.mode(), Mode::Autopilot);

  stage.change(|world| world.settings.accounts.retain(|account| account.id == CODEX));
  stage.until("Codex is the only one", || chat.goes_with() == Some(astra.clone()));
  stage.change(|world| world.settings.accounts.clear());
  stage.until("nobody is there", || chat.goes_with().is_none());
}

fn goes(account: &str, model: Option<&str>, effort: Option<&str>) -> With {
  With {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    effort: effort.map(str::to_owned),
  }
}

fn lists(stage: &Stage, desk: &Desk, account: &str, models: &[(&str, &[&str])]) {
  let models = models.iter().map(|(id, efforts)| Model {
    id: (*id).to_owned(),
    name: (*id).to_owned(),
    efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
    context_window: None,
    limited_as: None,
    sees_pictures: None,
  });
  let models: Vec<Model> = models.collect();
  stage.change(|world| world.models.insert(account.to_owned(), Ok(models.clone())));
  desk.known.models(account);
  desk.known.ask_again(account);
  stage.until("its models are known", || {
    desk.known.models(account).get() == Said::Is(models.clone().into())
  });
}

#[test]
fn who_keeps_the_model_in_another_account_of_the_same_agent() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let held = stage.holds(|ask| matches!(ask, Ask::Models(_)));
  let sonnet = |account| goes(account, Some("claude-sonnet-5-6"), Some("low"));
  let in_personal = || desk.known.with_account(&sonnet(CLAUDE), PERSONAL);
  assert_eq!(in_personal(), sonnet(PERSONAL), "its models are still being asked for");
  held.go();
  stage.until("its models are known", || {
    matches!(desk.known.models(PERSONAL).get(), Said::Is(_))
  });
  assert_eq!(in_personal(), sonnet(PERSONAL));
  assert_eq!(desk.known.with_account(&sonnet(CLAUDE), CLAUDE), sonnet(CLAUDE));

  let next = |account| goes(account, Some("deepseek-next"), Some("high"));
  let in_team = || desk.known.with_account(&next(DEEPSEEK), TEAM);
  stage.until("it is known that its key is refused", || {
    in_team();
    matches!(desk.known.models(TEAM).get(), Said::Refused(_))
  });
  assert_eq!(in_team(), next(TEAM));
  lists(&stage, &desk, TEAM, &[]);
  assert_eq!(in_team(), next(TEAM), "it does not say which it has");
  lists(&stage, &desk, TEAM, &[("deepseek-next", &[])]);
  assert_eq!(in_team(), next(TEAM), "it does not say how hard it can think");
}

#[test]
fn who_begins_as_in_a_new_chat_where_the_model_is_not_there() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let begins = goes(PERSONAL, Some("claude-opus-5-6"), Some("high"));
  let with = |model, effort| {
    desk
      .known
      .with_account(&goes(CLAUDE, Some(model), Some(effort)), PERSONAL)
  };
  lists(
    &stage,
    &desk,
    PERSONAL,
    &[
      ("claude-opus-5-6", &["high", "max"]),
      ("claude-haiku-5-5", &["low", "medium"]),
    ],
  );
  assert_eq!(
    with("claude-haiku-5-5", "low"),
    goes(PERSONAL, Some("claude-haiku-5-5"), Some("low"))
  );
  assert_eq!(with("claude-haiku-5-5", "max"), begins, "not with this effort");
  assert_eq!(with("claude-sonnet-5-6", "low"), begins, "not this model");

  let astra = goes(CODEX, Some("gpt-6.3-astra"), Some("medium"));
  let haiku = goes(CLAUDE, Some("claude-haiku-5-5"), None);
  assert_eq!(desk.known.with_account(&haiku, CODEX), astra);
  let of_nobody = goes("removed", Some("claude-haiku-5-5"), None);
  assert_eq!(desk.known.with_account(&of_nobody, PERSONAL), begins);
}

#[test]
fn who_keeps_the_model_that_nobody_has_chosen() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.change(|world| {
    for account in &mut world.settings.accounts {
      (account.model, account.effort) = (None, None);
    }
  });
  stage.until("no account has a model of its own", || {
    let settings = desk.known.settings().get_untracked();
    settings.accounts.iter().all(|account| account.model.is_none())
  });
  let default = goes(CLAUDE, None, None);
  let held = stage.holds(|ask| matches!(ask, Ask::Models(_)));
  assert_eq!(
    desk.known.with_account(&default, PERSONAL),
    goes(PERSONAL, None, None),
    "nobody knows yet which it is"
  );
  held.go();
  lists(
    &stage,
    &desk,
    CLAUDE,
    &[("claude-opus-5-6", &[]), ("claude-haiku-5-5", &[])],
  );
  lists(
    &stage,
    &desk,
    PERSONAL,
    &[("claude-haiku-5-5", &[]), ("claude-opus-5-6", &[])],
  );
  let kept = goes(PERSONAL, Some("claude-opus-5-6"), None);
  assert_eq!(desk.known.with_account(&default, PERSONAL), kept);
}

fn set(stage: &Stage, desk: &Desk, all: &[With]) {
  stage.change(|world| {
    for with in all {
      let mut accounts = world.settings.accounts.iter_mut();
      let account = accounts.find(|account| account.id == with.account).unwrap();
      (account.model, account.effort) = (with.model.clone(), with.effort.clone());
    }
  });
  stage.until("it is what chats with them begin with", || {
    let settings = desk.known.settings().get_untracked();
    all.iter().all(|with| {
      let account = settings.account(&with.account).unwrap();
      (&account.model, &account.effort) == (&with.model, &with.effort)
    })
  });
}

#[test]
fn who_keeps_the_effort_that_is_set_for_the_account_before() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let (opus, haiku) = (Some("claude-opus-5-6"), Some("claude-haiku-5-5"));
  set(
    &stage,
    &desk,
    &[goes(CLAUDE, opus, Some("high")), goes(PERSONAL, haiku, Some("low"))],
  );
  let of_work = |model, effort| desk.known.with_account(&goes(CLAUDE, model, effort), PERSONAL);
  let high = goes(PERSONAL, opus, Some("high"));
  assert_eq!(of_work(None, None), high, "its models are still being asked for");
  stage.until("its models are known", || {
    matches!(desk.known.models(PERSONAL).get(), Said::Is(_))
  });
  assert_eq!(of_work(None, None), high);
  assert_eq!(of_work(None, Some("max")), goes(PERSONAL, opus, Some("max")));
  assert_eq!(
    of_work(opus, None),
    goes(PERSONAL, opus, None),
    "chosen without an effort"
  );

  let of_opus: &[&str] = &["low", "medium"];
  lists(&stage, &desk, PERSONAL, &[("claude-opus-5-6", of_opus)]);
  assert_eq!(of_work(None, None), goes(PERSONAL, haiku, Some("low")), "it lacks High");
}

#[test]
fn who_gets_no_effort_that_was_meant_for_another_model() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let (opus, haiku) = (Some("claude-opus-5-6"), Some("claude-haiku-5-5"));
  let begins = goes(PERSONAL, haiku, Some("low"));
  set(&stage, &desk, &[goes(CLAUDE, None, Some("high")), begins.clone()]);
  let held = stage.holds(|ask| matches!(ask, Ask::Models(account) if account == CLAUDE));
  let of_work = |effort| desk.known.with_account(&goes(CLAUDE, None, effort), PERSONAL);
  assert_eq!(of_work(None), begins, "nobody knows yet which model it had");
  assert_eq!(of_work(Some("max")), begins);

  set(&stage, &desk, &[goes(PERSONAL, None, None)]);
  let default: &[&str] = &["low", "high"];
  lists(
    &stage,
    &desk,
    PERSONAL,
    &[("claude-opus-5-6", default), ("claude-haiku-5-5", &["max"])],
  );
  assert_eq!(of_work(None), goes(PERSONAL, None, Some("high")));
  assert_eq!(of_work(Some("max")), goes(PERSONAL, None, None), "its default lacks it");

  held.go();
  lists(&stage, &desk, CLAUDE, &[("claude-opus-5-6", default)]);
  assert_eq!(of_work(None), goes(PERSONAL, opus, Some("high")));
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
