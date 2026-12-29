use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::presses::DOUBLE;
use std::sync::Mutex;
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness::first_start::FirstStart;
use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness::settings::agents::AgentsPage;
use simpleharness::settings::agents::line::choose;
use simpleharness::settings::choice::Choice;
use simpleharness_link::agent::{Limit, Standing, Trial};
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::settings::{Account, AgentKind, Change, Project, deepseek};
use simpleharness_link::turn::FailureKind;
use url::Url;

use crate::support::scene::{
  self, CLAUDE, CODEX, DEEPSEEK, FERRY_TIMES, NORTHWIND, OLLAMA, OPENROUTER, PERSONAL, TEAM, installed, now,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, SIGN_IN_PAGE, Stage};
use crate::support::world::{World, refusal};

const REST: Duration = Duration::from_secs(1);
const FEW_MINUTES: Duration = Duration::from_secs(5 * 60);
const HOUR: u64 = 60 * 60 * 1000;
const NOT_REACHED: &str = "Ollama in the studio cannot be reached at 192.168.1.20:11434. Is it running, and does it listen for \
                           other computers too? Until then nobody can work with its models.";
const TAKEN: &str = "Codex has an account Work already. Take another name, to tell them apart.";
const STAY: &str = "Chats that used it stay, and can go on with another account.";

pub fn on(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Agents));
  screen.awaits_id("agents-add");
  screen.settle();
  screen
}

fn first(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.awaits_id("first-project");
  screen.settle();
  screen
}

fn page(ctx: &mut Ctx) -> Element {
  let page = ctx.mount::<AgentsPage>(());
  Column::new().id("agents-page").child(page).into()
}

pub fn fails(kind: FailureKind, sentence: &str) -> Refusal {
  Refusal {
    kind,
    ..refusal(sentence)
  }
}

pub fn signed_out() -> Refusal {
  fails(FailureKind::SignedOut, "Nobody is signed in to this account.")
}

pub fn not_installed() -> Refusal {
  fails(FailureKind::NotInstalled, "The program cannot be found.")
}

fn works(name: Option<&str>, plan: Option<&str>) -> Standing {
  Standing {
    name: name.map(str::to_owned),
    plan: plan.map(str::to_owned),
  }
}

pub fn stands(world: &mut World, account: &str, standing: impl Into<Result<Standing, Refusal>>) {
  world.standings.insert(account.to_owned(), standing.into());
}

pub fn only_claude_is_signed_in(world: &mut World) {
  stands(world, "claude-code", Ok(works(Some("kim@example.com"), Some("Max"))));
  stands(world, "codex", Err(signed_out()));
}

fn account<'w>(world: &'w mut World, id: &str) -> &'w mut Account {
  let account = world.settings.accounts.iter_mut().find(|account| account.id == id);
  account.unwrap()
}

/// In the world of the drawings somebody is known to be signed in there.
pub fn as_drawn() -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| {
    stands(world, CODEX, Ok(works(None, None)));
  });
  stage
}

fn dialog(screen: &Screen) -> Option<Dialog> {
  let open = screen.desk.dialogs.all().get_untracked();
  open.last().map(|opened| opened.dialog().clone())
}

fn standings_asked(stage: &Stage) -> Vec<String> {
  let mut asked = stage.asked(|ask| match ask {
    Ask::Standing(account) => Some(account.clone()),
    _ => None,
  });
  asked.sort();
  asked
}

fn changes<T>(stage: &Stage, take: impl Fn(&Change) -> Option<T>) -> Vec<T> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => take(change),
    _ => None,
  })
}

fn loses_the_runner(screen: &mut Screen) {
  screen.stage.reach(Reach::Fails("access is denied".to_owned()));
  screen.stage.crash();
  screen.until("the runner is gone", |screen| screen.desk.known.is_away());
  screen.settle();
}

fn has_the_runner_again(screen: &mut Screen) {
  screen.stage.reach(Reach::Works);
  screen.desk.known.try_again();
  screen.until("the runner is back", |screen| !screen.desk.known.is_away());
  screen.settle();
}

fn has_delegation(screen: &mut Screen) -> bool {
  screen.said("delegation", "a11y_checked").as_deref() == Some("true")
}

fn says(screen: &mut Screen, id: &str) -> String {
  screen.turn();
  screen.text(id)
}

fn under_the_pointer_at(screen: &mut Screen, id: &str) -> String {
  let (name, helps) = (screen.bounds(id), screen.bounds(&format!("options-{id}")));
  let before = screen.texts();
  screen.hover_at(name.x + 185.0, helps.y + helps.height / 2.0);
  screen.wait(REST);
  let shown = screen.texts();
  screen.leave();
  screen.wait(REST);
  shown.replacen(&before, "", 1)
}

pub fn opens_the_menu(screen: &mut Screen, account: &str) {
  screen.click(&format!("options-{account}"));
  screen.settle();
  assert!(screen.is_there(&format!("rename-{account}")));
}

#[test]
fn agents_stand_with_their_accounts_and_what_the_runner_says_of_them() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  for (id, texts) in [
    ("agent-Claude Code", &["Claude Code", "version 2.1.312"][..]),
    (
      PERSONAL,
      &[
        "Personal",
        "Max plan. Reached its limit, back at 16:00",
        "Opus 5.6 High",
      ],
    ),
    (CLAUDE, &["Work", "Team plan", "Opus 5.6 High"]),
    ("agent-Codex", &["Codex", "version 0.164.0"]),
    (CODEX, &["Work", "Signed in with ChatGPT", "GPT-6.3-Astra Medium"]),
    (NORTHWIND, &["Northwind client", "Signed out", "Sign in"]),
    ("agent-DeepSeek", &["DeepSeek", "api.deepseek.com"]),
    (DEEPSEEK, &["Main", "Key saved", "deepseek-flash"]),
    (TEAM, &["Team", "DeepSeek doesn’t accept the key", "Replace key"]),
    ("agent-OpenRouter", &["OpenRouter", "openrouter.ai", "Edit"]),
    (OPENROUTER, &["Main", "Key saved", "anthropic/claude-sonnet-5.6"]),
    (
      "agent-Ollama in the studio",
      &["Ollama in the studio", "192.168.1.20:11434", "Edit"],
    ),
    (OLLAMA, &["Main", "No key", "qwen3-coder:30b"]),
  ] {
    let said = says(&mut screen, id);
    assert!(texts.iter().all(|text| said.contains(text)), "{id}: {said}");
  }
  let mut last = 0.0;
  for id in [
    "agent-Claude Code",
    PERSONAL,
    CLAUDE,
    "agent-Codex",
    CODEX,
    NORTHWIND,
    "agent-DeepSeek",
    DEEPSEEK,
    TEAM,
    "agent-OpenRouter",
    OPENROUTER,
    "agent-Ollama in the studio",
    OLLAMA,
  ] {
    let top = screen.bounds(id).y;
    assert!(top > last, "{id} is not in its place");
    last = top;
  }
  assert!(screen.shows(
    "The menu on the right is the model a chat with that account starts with. A helper uses its agent’s first account unless the agent that asks for it chooses another."
  ));
  assert!(under_the_pointer_at(&mut screen, PERSONAL).contains("personal@example.com"));
  assert!(under_the_pointer_at(&mut screen, CLAUDE).contains("work@example.com"));
  for (id, spoken) in [
    (format!("options-{CODEX}"), "More for Codex, Work"),
    (format!("options-{CLAUDE}"), "More for Claude Code, Work"),
    (format!("sign-in-{NORTHWIND}"), "Sign in to Codex, Northwind client"),
  ] {
    assert_eq!(screen.label(&id), spoken);
  }
}

fn has_version(stage: &Stage, agent: &str, version: &str, trial: Option<Trial>) {
  stage.change(|world| {
    world.installed.insert(agent.to_owned(), installed(version, trial));
  });
}

fn the_first_of(accounts: &[&'static str]) -> impl Fn(&Ask) -> bool + Send + Sync + 'static {
  let left = Mutex::new(accounts.to_vec());
  move |ask| {
    let Ask::Standing(asked) = ask else {
      return false;
    };
    let mut left = left.lock().unwrap();
    let at = left.iter().position(|account| account == asked);
    at.map(|at| left.remove(at)).is_some()
  }
}

fn looks_again(screen: &mut Screen) {
  screen.desk.places.in_front().set(false);
  screen.desk.places.in_front().set(true);
  screen.settle();
}

fn breaks() -> Option<Trial> {
  Some(Trial::Breaks("Pictures don’t reach it. The rest works.".to_owned()))
}

const NOT_TRIED: &str = "Claude Code version 2.2.0, not tried with simpleharness yet";
const BREAKS: &str = "Codex version 0.190.0. Pictures don’t reach it. The rest works.";

#[test]
fn agents_say_which_version_was_not_tried_and_what_breaks() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  assert_eq!(says(&mut screen, "agent-Claude Code"), "Claude Code version 2.1.312");
  has_version(&stage, "Claude Code", "2.2.0", Some(Trial::NotTried));
  has_version(&stage, "Codex", "0.190.0", breaks());
  looks_again(&mut screen);
  assert_eq!(says(&mut screen, "agent-Claude Code"), NOT_TRIED);
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  assert!(says(&mut screen, CODEX).contains("Signed in with ChatGPT"));
  screen.picture("settings-agents-versions");
  screen.resize(900, 600);
  screen.settle();
  assert_eq!(screen.sticks_out_of("settings-page"), [""; 0]);

  has_version(&stage, "Claude Code", "2.2.1", None);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  screen.desk.places.go(Place::Settings(Page::Agents));
  screen.settle();
  assert_eq!(says(&mut screen, "agent-Claude Code"), "Claude Code version 2.2.1");
}

#[test]
fn agents_say_what_a_new_list_knows_of_their_versions_while_the_page_is_open() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  // What was asked before the list came is answered after it, and knows nothing of it.
  has_version(&stage, "Codex", "0.190.0", None);
  let early = stage.holds_replies(the_first_of(&[CODEX, NORTHWIND]));
  looks_again(&mut screen);
  has_version(&stage, "Codex", "0.190.0", breaks());
  stage.change(|world| world.update.versions = Some(1));
  screen.settle();
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  early.go();
  screen.settle();
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
}

#[test]
fn agents_say_the_version_that_an_account_has_told_which_was_added_while_the_page_was_open() {
  let stage = as_drawn();
  let mut added = None;
  stage.change(|world| {
    added = Some(account(world, NORTHWIND).clone());
    world.settings.accounts.retain(|account| account.id != NORTHWIND);
  });
  let mut screen = on(&stage);
  assert!(screen.is_there(CODEX) && !screen.is_there(NORTHWIND));
  stage.change(|world| {
    stands(world, NORTHWIND, Ok(works(None, Some("Plus"))));
    world.settings.accounts.extend(added);
  });
  screen.awaits_id(NORTHWIND);
  screen.settle();
  stage.change(|world| world.settings.accounts.retain(|account| account.id != CODEX));
  screen.settle();
  assert!(screen.is_there(NORTHWIND) && !screen.is_there(CODEX));

  has_version(&stage, "Codex", "0.190.0", breaks());
  looks_again(&mut screen);
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);

  stage.change(|world| stands(world, NORTHWIND, Err(not_installed())));
  looks_again(&mut screen);
  assert!(says(&mut screen, "agent-Codex").contains("Not installed"));
  assert!(!screen.is_there(NORTHWIND));
}

#[test]
fn agents_say_the_version_where_nobody_is_signed_in() {
  let stage = as_drawn();
  stage.change(|world| stands(world, CODEX, Err(signed_out())));
  has_version(&stage, "Codex", "0.190.0", breaks());
  let mut screen = on(&stage);
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  for account in [CODEX, NORTHWIND] {
    assert!(screen.is_there(&format!("sign-in-{account}")));
  }
}

#[test]
fn agents_say_the_version_that_was_asked_for_last() {
  let stage = as_drawn();
  let old = stage.holds_replies(the_first_of(&[CODEX, NORTHWIND]));
  let mut screen = on(&stage);
  assert_eq!(says(&mut screen, "agent-Codex"), "Codex");
  has_version(&stage, "Codex", "0.190.0", breaks());
  looks_again(&mut screen);
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  old.go();
  screen.settle();
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
}

const TOO_OLD: &str = "version 0.137.0 is too old. It has to be 0.164.0 or newer.";

fn too_old() -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: simpleharness_link::told!(
      "codex.too_old",
      version = "0.137.0",
      oldest = "0.164.0",
      path = r"C:\tools\codex.exe"
    ),
  }
}

#[test]
fn agents_say_that_a_program_became_too_old_and_that_it_no_longer_is() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  let update = "how-to-update-agent-Codex";
  assert!(screen.is_there(CODEX) && !screen.is_there(update));
  let of_both = |standing: Result<Standing, Refusal>| {
    stage.change(|world| {
      for account in [CODEX, NORTHWIND] {
        stands(world, account, standing.clone());
      }
    });
  };
  of_both(Err(too_old()));
  has_version(&stage, "Codex", "0.137.0", None);
  looks_again(&mut screen);
  assert!(says(&mut screen, "agent-Codex").contains(TOO_OLD));
  assert!(screen.is_there(update) && !screen.is_there(CODEX));

  of_both(Ok(works(None, None)));
  has_version(&stage, "Codex", "0.190.0", breaks());
  looks_again(&mut screen);
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  assert!(screen.is_there(CODEX) && !screen.is_there(update));
}

#[test]
fn agents_pass_over_a_late_refusal_that_is_about_the_program_before() {
  for refused in [too_old(), not_installed()] {
    let stage = as_drawn();
    stage.change(|world| {
      stands(world, CODEX, Err(refused));
      stands(world, NORTHWIND, Ok(works(None, Some("Plus"))));
    });
    let late = stage.holds_replies(the_first_of(&[CODEX]));
    let mut screen = on(&stage);
    stage.change(|world| stands(world, CODEX, Ok(works(None, None))));
    has_version(&stage, "Codex", "0.190.0", breaks());
    looks_again(&mut screen);
    assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
    late.go();
    screen.settle();
    assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
    let account = says(&mut screen, CODEX);
    assert!(account.contains("Signed in with ChatGPT"), "{account}");
    let asked = standings_asked(&stage);
    assert_eq!(asked.iter().filter(|id| *id == CODEX).count(), 2);
  }
}

#[test]
fn agents_on_the_first_page_go_by_the_same_answer_as_the_settings() {
  let stage = Stage::new();
  stage.change(|world| stands(world, "codex", Err(too_old())));
  has_version(&stage, "Codex", "0.137.0", None);
  let mut screen = first(&stage);
  let goes = |screen: &mut Screen, to: Place| {
    screen.desk.places.go(to);
    screen.settle();
  };
  goes(&mut screen, Place::Settings(Page::Agents));
  assert!(says(&mut screen, "agent-Codex").contains(TOO_OLD));
  goes(&mut screen, Place::NewChat { project: None });
  assert!(says(&mut screen, "agent-Codex").contains(TOO_OLD));
  assert!(screen.is_there("how-to-update-agent-Codex"));

  stage.change(|world| stands(world, "codex", Err(signed_out())));
  has_version(&stage, "Codex", "0.190.0", breaks());
  looks_again(&mut screen);
  let codex = says(&mut screen, "agent-Codex");
  assert!(codex.contains("Signed out") && !codex.contains("too old"), "{codex}");
  assert!(!screen.is_there("how-to-update-agent-Codex"));
  screen.click("sign-in-agent-Codex");
  screen.awaits("Waiting for your browser");
  stage.signs_in(&SignInTo::Account("codex".to_owned()));
  screen.settle();
  assert!(says(&mut screen, "agent-Codex").contains("Signed in"));

  goes(&mut screen, Place::Settings(Page::Agents));
  assert_eq!(says(&mut screen, "agent-Codex"), BREAKS);
  assert!(says(&mut screen, "codex").contains("Signed in"));
}

#[test]
fn agents_have_the_name_where_no_plan_is_known() {
  let stage = Stage::drawn();
  stage.change(|world| {
    stands(world, CLAUDE, Ok(works(None, None)));
    stands(world, PERSONAL, Ok(works(Some("kim@example.com"), None)));
    world.installed.clear();
    world.limits.clear();
  });
  let mut screen = on(&stage);
  assert!(says(&mut screen, CODEX).contains("work@example.com"));
  assert!(says(&mut screen, PERSONAL).contains("kim@example.com"));
  let nameless = says(&mut screen, CLAUDE);
  assert!(
    nameless.contains("Signed in") && !nameless.contains("ChatGPT"),
    "{nameless}"
  );
  let heading = says(&mut screen, "agent-Claude Code");
  assert!(!heading.contains("version"), "nobody has said one: {heading}");
}

#[test]
fn agents_say_as_much_of_a_limit_as_is_known() {
  let stage = Stage::drawn();
  let limit = |account: &str, model: Option<&str>, until| Limit {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    ran_as: Vec::new(),
    until,
  };
  stage.change(|world| {
    stands(world, CODEX, Ok(works(None, None)));
    world.limits = vec![
      limit(PERSONAL, None, None),
      limit(CLAUDE, Some("Opus"), Some(now() + HOUR)),
      limit(CODEX, None, Some(now() + HOUR)),
      limit(OPENROUTER, None, None),
    ];
  });
  let mut screen = on(&stage);
  for (id, text) in [
    (PERSONAL, "Max plan. Reached its limit"),
    (CLAUDE, "Team plan"),
    (CODEX, "Reached its limit, back at"),
    (OPENROUTER, "Reached its limit"),
  ] {
    let said = says(&mut screen, id);
    assert!(said.contains(text), "{id}: {said}");
    assert!(screen.is_there(&format!("model-{id}")), "{id}");
  }
  assert!(!says(&mut screen, PERSONAL).contains("back"));
  assert!(
    !says(&mut screen, CLAUDE).contains("limit"),
    "only one of its models is used up"
  );

  stage.wait(Duration::from_millis(HOUR));
  screen.settle();
  assert!(!says(&mut screen, CODEX).contains("limit"), "it is back by now");
}

#[test]
fn agents_need_a_key_only_where_the_api_wants_one() {
  let stage = Stage::drawn();
  stage.change(|world| {
    account(world, TEAM).key = None;
  });
  let mut screen = on(&stage);
  let team = says(&mut screen, TEAM);
  assert!(team.contains("No key") && !team.contains("accept"), "{team}");
  assert!(screen.is_there(&format!("add-key-{TEAM}")));
  assert!(says(&mut screen, OLLAMA).contains("No key"));
  assert!(!screen.is_there(&format!("add-key-{OLLAMA}")));
  assert!(screen.is_there(&format!("model-{OLLAMA}")));
  screen.click(&format!("add-key-{TEAM}"));
  assert_eq!(
    dialog(&screen),
    Some(Dialog::Key {
      account: TEAM.to_owned()
    })
  );
}

#[test]
fn agents_have_the_words_of_the_runner_for_what_no_button_mends() {
  let stage = Stage::drawn();
  stage.change(|world| {
    stands(world, OLLAMA, Err(refusal(NOT_REACHED)));
    account(world, OLLAMA).model = None;
    let empty = fails(
      FailureKind::AtLimit { until: None },
      "The money of this account is used up.",
    );
    stands(world, OPENROUTER, Err(empty));
    world.models.insert(OLLAMA.to_owned(), Err(refusal(NOT_REACHED)));
  });
  let provides = |ctx: &mut Ctx| {
    let page = page(ctx);
    Column::new().width(800.0).child(page).into()
  };
  let mut screen = Screen::of(&stage, (800, 900), provides);
  screen.settle();
  let said = says(&mut screen, OLLAMA);
  assert!(said.contains(NOT_REACHED) && said.contains("Default model"), "{said}");
  assert!(screen.is_there(&format!("model-{OLLAMA}")));
  assert!(says(&mut screen, OPENROUTER).contains("The money of this account is used up."));
  assert!(screen.is_there(&format!("model-{OPENROUTER}")));
  assert_eq!(screen.sticks_out_of("agents-page"), [""; 0]);
  assert_eq!(screen.bounds(OLLAMA).height, 36.0, "it is cut and takes no second line");
  assert!(under_the_pointer_at(&mut screen, OLLAMA).contains(NOT_REACHED));
}

#[test]
fn empty_pc_first_start_and_update_instructions() {
  let stage = Stage::new();
  stage.change(|world| {
    stands(world, "claude-code", Err(not_installed()));
    stands(world, "codex", Err(not_installed()));
  });
  let mut screen = first(&stage);
  assert!(screen.shows("One is enough. With a key for DeepSeek or another API there is nothing to install."));
  assert!(screen.is_there("add-key-agent-DeepSeek"));
  screen.picture("empty-pc-first-start");
  screen.click("how-to-install-agent-Claude Code");
  screen.awaits("Install Claude Code");
  let (command, place) = if IS_A_MAC {
    (
      "curl -fsSL https://claude.ai/install.sh | bash",
      "Run this in Terminal.",
    )
  } else {
    ("irm https://claude.ai/install.ps1 | iex", "Run this in PowerShell.")
  };
  assert!(
    screen.shows(command) && screen.texts().contains(place),
    "{}",
    screen.texts()
  );
  assert!(screen.is_there("agent-copy-command"));
  assert_eq!(screen.sticks_out_of("agent-install"), [""; 0]);
  screen.picture("empty-pc-install");
  assert!(stage.shown().is_empty());

  let stage = Stage::new();
  stage.change(|world| {
    stands(world, "codex", Err(too_old()));
  });
  let mut screen = on(&stage);
  assert!(
    screen.shows("version 0.137.0 is too old. It has to be 0.164.0 or newer."),
    "{}",
    screen.texts()
  );
  screen.picture("empty-pc-too-old");
  screen.click("how-to-update-agent-Codex");
  screen.awaits("Update Codex");
  assert!(screen.shows("codex update"));
  screen.picture("empty-pc-update");
}

#[test]
fn agents_that_are_not_installed_have_no_accounts_but_a_way_to_get_them() {
  let stage = Stage::new();
  stage.change(|world| {
    let project = Project {
      folder: FERRY_TIMES.to_owned(),
      ..Project::default()
    };
    world.settings.projects = vec![project];
    stands(world, "claude-code", Err(signed_out()));
    stands(world, "codex", Err(not_installed()));
  });
  let mut screen = on(&stage);
  assert!(says(&mut screen, "claude-code").contains("Signed out"));
  let codex = says(&mut screen, "agent-Codex");
  assert!(codex.contains("Not installed") && !screen.is_there("codex"), "{codex}");
  let deepseek = says(&mut screen, "agent-DeepSeek");
  assert!(deepseek.contains("No key yet"), "{deepseek}");
  assert!(screen.shows("A helper uses its agent’s first account unless the agent that asks for it chooses another."));
  assert!(!screen.shows("The menu on the right"));

  screen.click("how-to-install-agent-Codex");
  screen.awaits_id("agent-instructions");
  assert!(stage.shown().is_empty());
  screen.click("agent-instructions");
  assert_eq!(stage.shown(), ["https://developers.openai.com/codex/cli"]);
  screen.key("Esc");
  screen.settle();
  stage.change(|world| stands(world, "codex", Ok(works(None, Some("Plus")))));
  screen.desk.places.in_front().set(false);
  let held = stage.holds(|ask| matches!(ask, Ask::Standing(_)));
  screen.desk.places.in_front().set(true);
  screen.awaits("Checking");
  assert!(screen.is_there("how-to-install-agent-Codex") && !screen.is_there("codex"));
  held.go();
  screen.settle();
  assert!(says(&mut screen, "codex").contains("Plus plan"));
  assert!(!screen.is_there("how-to-install-agent-Codex"));
}

#[test]
fn agents_that_are_not_installed_get_no_account_until_they_are() {
  let stage = Stage::drawn();
  stage.change(|world| {
    for account in [PERSONAL, CLAUDE] {
      stands(world, account, Err(not_installed()));
    }
  });
  let mut screen = on(&stage);
  let claude = says(&mut screen, "agent-Claude Code");
  assert!(claude.contains("Not installed") && screen.is_there("how-to-install-agent-Claude Code"));

  screen.click("agents-add");
  screen.settle();
  assert_eq!(
    screen.text("account-agent-label"),
    "Codex",
    "the first that is installed"
  );
  screen.click("account-agent");
  screen.settle();
  let (claude, codex) = ("add-to-Claude Code", "add-to-Codex");
  let says_beside = |screen: &mut Screen, id: &str| screen.said(id, "a11y_description");
  assert_eq!(says_beside(&mut screen, claude).as_deref(), Some("Not installed"));
  assert_eq!(says_beside(&mut screen, codex), None);
  screen.picture("add-account-not-installed");
  screen.click(claude);
  screen.settle();
  assert_eq!(screen.text("account-agent-label"), "Codex");
  screen.key("Esc");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("add-account"));

  stage.change(|world| {
    for account in [PERSONAL, CLAUDE] {
      stands(world, account, Ok(works(None, Some("Max"))));
    }
  });
  screen.wait(DOUBLE);
  screen.desk.places.go(Place::NewChat { project: None });
  screen.settle();
  screen.desk.dialogs.open(Dialog::AddAccount { agent: None });
  screen.settle();
  assert_eq!(
    screen.text("account-agent-label"),
    "Claude Code",
    "it is looked for each time"
  );
  screen.click("account-agent");
  screen.settle();
  assert_eq!(says_beside(&mut screen, claude), None);
}

#[test]
fn agents_that_were_installed_show_what_has_answered_while_a_slow_account_is_asked() {
  let stage = Stage::drawn();
  stage.change(|world| {
    stands(world, PERSONAL, Err(not_installed()));
    stands(world, CLAUDE, Err(not_installed()));
  });
  let mut screen = on(&stage);
  let install = "how-to-install-agent-Claude Code";
  assert!(screen.is_there(install) && !screen.is_there(PERSONAL) && !screen.is_there(CLAUDE));

  stage.change(|world| {
    stands(world, PERSONAL, Ok(works(None, Some("Max"))));
    stands(world, CLAUDE, Ok(works(None, Some("Team"))));
  });
  let slow = stage.holds(|ask| matches!(ask, Ask::Standing(account) if account == CLAUDE));
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  in_front.set(true);
  screen.awaits_id(PERSONAL);
  screen.settle();
  assert!(says(&mut screen, PERSONAL).contains("Max plan"));
  let asked = says(&mut screen, CLAUDE);
  assert!(
    asked.contains("Checking") && !asked.contains("How to install"),
    "{asked}"
  );
  assert!(!screen.is_there(install));
  slow.go();
  screen.settle();
  assert!(says(&mut screen, CLAUDE).contains("Team plan"));
}

#[test]
fn agents_go_by_the_newest_answer_when_a_program_was_removed() {
  let stage = Stage::drawn();
  stage.change(|world| stands(world, PERSONAL, Err(signed_out())));
  let mut screen = on(&stage);
  assert!(says(&mut screen, CLAUDE).contains("Team plan"));
  let in_front = screen.desk.places.in_front().clone();
  let looks_again = |screen: &mut Screen| {
    in_front.set(false);
    in_front.set(true);
    screen.settle();
  };
  stage.change(|world| stands(world, PERSONAL, Err(not_installed())));
  looks_again(&mut screen);
  assert!(says(&mut screen, "agent-Claude Code").contains("Not installed"));
  assert!(!screen.is_there(PERSONAL) && !screen.is_there(CLAUDE));

  stage.change(|world| stands(world, PERSONAL, Err(signed_out())));
  looks_again(&mut screen);
  assert!(says(&mut screen, PERSONAL).contains("Signed out"));
  assert!(says(&mut screen, CLAUDE).contains("Team plan"));
}

#[test]
fn agents_without_an_account_can_get_one() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.clear());
  let mut screen = on(&stage);
  for (agent, text, button, opens) in [
    ("Claude Code", "No account", "add-account", Some("Claude Code")),
    ("Codex", "No account", "add-account", Some("Codex")),
    ("DeepSeek", "No key yet", "add-key", None),
  ] {
    let said = says(&mut screen, &format!("agent-{agent}"));
    assert!(said.contains(text), "{agent}: {said}");
    screen.click(&format!("{button}-agent-{agent}"));
    let expected = match opens {
      Some(agent) => Dialog::AddAccount {
        agent: Some(agent.to_owned()),
      },
      None => Dialog::DeepSeekKey,
    };
    assert_eq!(dialog(&screen), Some(expected));
    let opened = screen.desk.dialogs.all().get_untracked();
    screen.desk.dialogs.close(&opened[0]);
    screen.settle();
  }
  assert!(!screen.is_there("agent-OpenRouter"));
  screen.click("agents-add");
  assert_eq!(dialog(&screen), Some(Dialog::AddAccount { agent: None }));
}

#[test]
fn agents_wait_for_the_browser_and_are_asked_afterwards() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let (row, to) = (NORTHWIND, SignInTo::Account(NORTHWIND.to_owned()));
  screen.click(&format!("sign-in-{row}"));
  screen.awaits("Waiting for your browser");
  screen.settle();
  assert_eq!(stage.shown(), [SIGN_IN_PAGE]);
  assert!(!screen.is_there(&format!("model-{row}")));
  screen.click(&format!("cancel-{row}"));
  screen.settle();
  assert!(
    !says(&mut screen, row).contains("Signed out"),
    "a double click is one press"
  );
  screen.wait(DOUBLE);
  screen.click(&format!("cancel-{row}"));
  screen.settle();
  assert!(says(&mut screen, row).contains("Signed out"));
  let cancelled = stage.asked(|ask| matches!(ask, Ask::CancelSignIn(_)).then_some(()));
  assert_eq!(cancelled.len(), 1);

  screen.wait(DOUBLE);
  screen.click(&format!("sign-in-{row}"));
  screen.awaits("Waiting for your browser");
  stage.sign_in_fails(&to, "The browser was closed before anybody had signed in.");
  screen.awaits("The browser was closed before anybody had signed in.");
  let said = says(&mut screen, row);
  assert!(
    said.contains("Signed out") && screen.is_there(&format!("sign-in-{row}")),
    "{said}"
  );

  screen.click(&format!("sign-in-{row}"));
  screen.awaits("Waiting for your browser");
  assert!(!screen.shows("The browser was closed"));
  stage.forget_asked();
  stage.change(|world| stands(world, NORTHWIND, Ok(works(Some("kim@northwind.example"), Some("Team")))));
  stage.signs_in(&to);
  screen.until("it was asked again", |screen| {
    says(screen, NORTHWIND).contains("Team plan")
  });
  screen.settle();
  assert_eq!(standings_asked(&stage), [NORTHWIND]);
  assert!(screen.is_there(&format!("model-{row}")));
}

fn sorted<const N: usize>(mut accounts: [&'static str; N]) -> [&'static str; N] {
  accounts.sort_unstable();
  accounts
}

/// The chat before has asked for its account, but its program can be another by now.
fn all_and_that_of_the_chat() -> [&'static str; 9] {
  sorted([
    PERSONAL, CLAUDE, CLAUDE, CODEX, NORTHWIND, DEEPSEEK, TEAM, OPENROUTER, OLLAMA,
  ])
}

fn broken_or_with_a_program() -> [&'static str; 5] {
  sorted([PERSONAL, CLAUDE, CODEX, NORTHWIND, TEAM])
}

#[test]
fn agents_that_do_not_work_are_asked_again_when_somebody_looks() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  assert_eq!(standings_asked(&stage), all_and_that_of_the_chat());
  stage.forget_asked();
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  screen.settle();
  assert_eq!(standings_asked(&stage), [""; 0]);

  let held = stage.holds(|ask| matches!(ask, Ask::Standing(_)));
  in_front.set(true);
  screen.awaits("Checking");
  let asked = says(&mut screen, TEAM);
  assert!(
    asked.contains("Checking") && screen.is_there(&format!("replace-key-{TEAM}")),
    "its button stays: {asked}"
  );
  assert!(says(&mut screen, DEEPSEEK).contains("Key saved"));
  held.go();
  screen.settle();
  assert_eq!(standings_asked(&stage), broken_or_with_a_program());

  stage.change(|world| stands(world, NORTHWIND, Ok(works(None, Some("Plus")))));
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  stage.forget_asked();
  screen.desk.places.go(Place::Settings(Page::Agents));
  screen.settle();
  assert_eq!(standings_asked(&stage), broken_or_with_a_program());
  assert!(says(&mut screen, NORTHWIND).contains("Plus plan"));
}

#[test]
fn agents_are_all_asked_at_once_and_a_slow_one_keeps_nobody_waiting() {
  let stage = Stage::drawn();
  let slow = stage.holds(|ask| matches!(ask, Ask::Standing(account) if account == PERSONAL));
  let mut screen = on(&stage);
  assert_eq!(standings_asked(&stage), all_and_that_of_the_chat());
  assert!(says(&mut screen, PERSONAL).contains("Checking"));
  assert!(says(&mut screen, CLAUDE).contains("Team plan"));
  assert!(says(&mut screen, "agent-Claude Code").contains("version 2.1.312"));
  assert!(says(&mut screen, OLLAMA).contains("No key"));
  slow.go();
  screen.settle();
  assert!(says(&mut screen, PERSONAL).contains("Max plan"));
}

#[test]
fn agents_accounts_are_renamed_in_their_row() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  opens_the_menu(&mut screen, NORTHWIND);
  screen.click(&format!("rename-{NORTHWIND}"));
  screen.settle();
  let field = format!("name-{NORTHWIND}");
  assert_eq!(screen.focus().as_ref(), Some(&field));
  assert_eq!(screen.value(&field), "Northwind client");

  screen.write("Work");
  screen.key("Enter");
  screen.awaits(TAKEN);
  assert_eq!(screen.value(&field), "Work");
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(&field) && !screen.shows(TAKEN));
  assert_eq!(screen.focus(), Some(format!("options-{NORTHWIND}")));

  opens_the_menu(&mut screen, NORTHWIND);
  screen.click(&format!("rename-{NORTHWIND}"));
  screen.settle();
  assert!(!screen.shows(TAKEN));
  let news = stage.holds_news();
  screen.write("Harbour");
  screen.key("Enter");
  screen.turn();
  screen.stage.settle();
  assert!(
    !says(&mut screen, NORTHWIND).contains("Northwind client"),
    "the old name is not shown once more"
  );
  news.go();
  screen.until("it has its name", |screen| !screen.is_there(&field));
  assert!(says(&mut screen, NORTHWIND).contains("Harbour"));
}

#[test]
fn agents_accounts_get_the_name_that_was_typed_last() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let (field, rename) = (format!("name-{NORTHWIND}"), format!("rename-{NORTHWIND}"));
  let names = |stage: &Stage| {
    changes(stage, |change| match change {
      Change::RenameAccount { name, .. } => Some(name.clone()),
      _ => None,
    })
  };
  let types = |screen: &mut Screen, name: &str| {
    screen.key("Ctrl+a");
    screen.write(name);
    screen.key("Enter");
    screen.settle();
  };
  opens_the_menu(&mut screen, NORTHWIND);
  screen.click(&rename);
  screen.settle();
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  for name in ["Harbour", "Office", "Northwind client"] {
    types(&mut screen, name);
  }
  assert_eq!(names(&stage), ["Harbour"]);
  held.go();
  screen.until("the last one is there", |screen| !screen.is_there(&field));
  assert_eq!(
    names(&stage),
    ["Harbour", "Northwind client"],
    "the old name is one as well"
  );
  assert!(says(&mut screen, NORTHWIND).contains("Northwind client"));

  opens_the_menu(&mut screen, NORTHWIND);
  screen.click(&rename);
  screen.settle();
  stage.forget_asked();
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  types(&mut screen, "Harbour");
  types(&mut screen, "Office");
  screen.write("Quay");
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there(&field));
  opens_the_menu(&mut screen, NORTHWIND);
  screen.click(&rename);
  screen.settle();
  assert!(screen.is_there(&rename) && !screen.is_there(&field), "it is off");
  held.go();
  screen.settle();
  assert_eq!(
    names(&stage),
    ["Harbour", "Office"],
    "Esc gives up only what was not entered"
  );
  assert!(says(&mut screen, NORTHWIND).contains("Office"));
  screen.click(&rename);
  screen.settle();
  assert!(screen.is_there(&field));
}

#[test]
fn agents_accounts_have_a_menu_for_all_that_is_done_with_them() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  opens_the_menu(&mut screen, TEAM);
  let entries = |account: &str| ["rename", "put-first", "key", "remove"].map(|entry| format!("{entry}-{account}"));
  let has = |screen: &Screen, account: &str| entries(account).map(|entry| screen.is_there(&entry));
  assert_eq!(has(&screen, TEAM), [true; 4]);
  assert_eq!(screen.label(&format!("key-{TEAM}")), "Replace key");
  screen.hover(&format!("key-{TEAM}"));
  screen.click(&format!("key-{TEAM}"));
  screen.settle();
  assert_eq!(
    dialog(&screen),
    Some(Dialog::Key {
      account: TEAM.to_owned()
    })
  );
  let opened = screen.desk.dialogs.all().get_untracked();
  screen.desk.dialogs.close(&opened[0]);
  screen.settle();

  opens_the_menu(&mut screen, PERSONAL);
  assert_eq!(has(&screen, PERSONAL), [true, false, false, true]);
  screen.key("Escape");
  opens_the_menu(&mut screen, OLLAMA);
  assert_eq!(screen.label(&format!("key-{OLLAMA}")), "Add key");
  screen.key("Escape");

  opens_the_menu(&mut screen, CLAUDE);
  screen.click(&format!("put-first-{CLAUDE}"));
  screen.settle();
  assert!(screen.bounds(CLAUDE).y < screen.bounds(PERSONAL).y);
  opens_the_menu(&mut screen, CLAUDE);
  assert_eq!(has(&screen, CLAUDE), [true, false, false, true]);
}

#[test]
fn agents_say_in_the_row_what_the_runner_refuses() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  opens_the_menu(&mut screen, CLAUDE);
  screen.click(&format!("put-first-{CLAUDE}"));
  screen.awaits(why);
  assert!(says(&mut screen, CLAUDE).contains(why));
  assert!(screen.bounds(CLAUDE).y > screen.bounds(PERSONAL).y);
  stage.obeys();
  opens_the_menu(&mut screen, CLAUDE);
  screen.click(&format!("put-first-{CLAUDE}"));
  screen.settle();
  assert!(!screen.shows(why));
  assert!(screen.bounds(CLAUDE).y < screen.bounds(PERSONAL).y);
}

#[test]
fn agents_are_put_first_once_at_a_time() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  let put_first = format!("put-first-{CLAUDE}");
  for is_off in [false, true] {
    opens_the_menu(&mut screen, CLAUDE);
    screen.click(&put_first);
    screen.settle();
    assert_eq!(
      screen.is_there(&put_first),
      is_off,
      "only one that is off leaves the menu open"
    );
  }
  assert_eq!(changes(&stage, |_| Some(())).len(), 1);
  held.go();
  screen.settle();
  assert!(screen.bounds(CLAUDE).y < screen.bounds(PERSONAL).y);
}

/// Without the arrow, which is a letter of a font of its own.
fn chosen(screen: &mut Screen, account: &str) -> String {
  let label = screen.label(&format!("model-{account}"));
  label
    .trim_end_matches(|char| char == ' ' || ('\u{e000}'..='\u{f8ff}').contains(&char))
    .to_owned()
}

#[test]
fn agents_show_a_model_at_once_that_was_chosen_in_the_menu() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let button = format!("model-{CLAUDE}");
  assert_eq!(chosen(&mut screen, CLAUDE), "Opus 5.6 High");
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  screen.click(&button);
  screen.awaits("Haiku 5.5");
  screen.picture("agents-model-menu");
  screen.click("model-claude-sonnet-5-6");
  screen.settle();
  assert_eq!(chosen(&mut screen, CLAUDE), "Sonnet 5.6 High");
  assert!(!screen.is_there("model-claude-sonnet-5-6"), "the menu is closed");
  screen.click(&button);
  screen.settle();
  screen.click("effort");
  screen.settle();
  screen.click("effort-low");
  screen.settle();
  assert_eq!(chosen(&mut screen, CLAUDE), "Sonnet 5.6 Low");

  let kept = || {
    stage.world(|world| {
      let account = world.settings.account(CLAUDE).unwrap();
      (account.model.clone().unwrap(), account.effort.clone().unwrap())
    })
  };
  assert_eq!(kept(), ("claude-opus-5-6".to_owned(), "high".to_owned()));
  held.go();
  screen.until("the runner has it", |_| {
    kept() == ("claude-sonnet-5-6".to_owned(), "low".to_owned())
  });
  screen.settle();
  assert_eq!(chosen(&mut screen, CLAUDE), "Sonnet 5.6 Low");
  assert_eq!(chosen(&mut screen, PERSONAL), "Opus 5.6 High");
}

#[test]
fn agents_name_a_model_once_another_account_has_told_its_name() {
  for is_added_later in [false, true] {
    let stage = Stage::drawn();
    let other = stage.change(|world| {
      let refused = fails(FailureKind::Other, "Claude Code did not give its list of models.");
      let models = world.models.insert(CLAUDE.to_owned(), Err(refused)).unwrap();
      world.models.insert(PERSONAL.to_owned(), models);
      let accounts = &mut world.settings.accounts;
      let at = accounts.iter().position(|account| account.id == PERSONAL).unwrap();
      is_added_later.then(|| accounts.remove(at))
    });
    let held = stage.holds(|ask| matches!(ask, Ask::Models(account) if account == PERSONAL));
    let mut screen = on(&stage);
    stage.change(|world| world.settings.accounts.extend(other));
    screen.awaits_id(PERSONAL);
    screen.settle();
    assert_eq!(chosen(&mut screen, CLAUDE), "claude-opus-5-6 High");
    held.go();
    screen.until("the other account has told it", |screen| {
      chosen(screen, CLAUDE) == "Opus 5.6 High"
    });
  }
}

#[test]
fn agents_name_the_model_of_a_slow_account_as_another_one_does() {
  let stage = Stage::drawn();
  let held = |account: &'static str| stage.holds(move |ask| matches!(ask, Ask::Models(own) if own == account));
  let (slow, other) = (held(CLAUDE), held(PERSONAL));
  let mut screen = on(&stage);
  assert_eq!(chosen(&mut screen, CLAUDE), "claude-opus-5-6 High");
  other.go();
  screen.until("the other account has told it", |screen| {
    chosen(screen, CLAUDE) == "Opus 5.6 High"
  });
  slow.go();
  screen.settle();
  assert_eq!(chosen(&mut screen, CLAUDE), "Opus 5.6 High");
}

#[test]
fn agents_show_that_what_claude_code_takes_by_itself_is_used_up() {
  let stage = Stage::drawn();
  stage.change(|world| scene::takes_default(world, Some("Opus"), vec![scene::opus_is_used_up("opus")]));
  let mut screen = on(&stage);
  for (account, detail) in [(CLAUDE, "back on Monday at 09:00"), (PERSONAL, "default")] {
    screen.click(&format!("model-{account}"));
    screen.settle();
    let line = says(&mut screen, "model-default");
    assert!(line.contains(&format!("Default (Opus 5.6) {detail}")), "{line}");
    screen.key("Escape");
    screen.settle();
  }
}

#[test]
fn agents_begin_with_the_model_that_was_chosen_last() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let begins = Choice::of(&desk, "begins with");
  let with = |model: &str, effort: Option<&str>| With {
    account: CLAUDE.to_owned(),
    model: Some(model.to_owned()),
    effort: effort.map(str::to_owned),
  };
  let sent = |stage: &Stage| {
    changes(stage, |change| match change.clone() {
      Change::AccountModel { account, model, effort } => Some(With { account, model, effort }),
      _ => None,
    })
  };
  let (first, last) = (with("claude-opus-5-6", Some("low")), with("claude-haiku-5", None));
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  choose(&begins, first.clone());
  stage.settle();
  choose(&begins, with("claude-sonnet-5-6", Some("high")));
  choose(&begins, last.clone());
  stage.settle();
  assert_eq!(begins.chosen(), Some(last.clone()));
  assert_eq!(sent(&stage).len(), 1);
  held.go();
  stage.until("all is answered", || !begins.is_busy());
  assert_eq!(sent(&stage), [first, last.clone()]);
  let kept = |stage: &Stage| {
    stage.world(|world| {
      let account = world.settings.account(CLAUDE).unwrap();
      (account.model.clone(), account.effort.clone())
    })
  };
  assert_eq!(kept(&stage), (last.model.clone(), None));
  assert_eq!(begins.chosen(), None);

  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  choose(&begins, with("claude-opus-5-6", None));
  choose(&begins, with("claude-sonnet-5-6", None));
  assert_eq!(begins.why_refused(), None);
  held.go();
  stage.until("all is answered", || !begins.is_busy());
  assert_eq!(begins.why_refused().unwrap().told.sentence, why);
  assert_eq!(begins.chosen(), None);
  assert_eq!(kept(&stage), (last.model, None));
}

#[test]
fn agents_ask_before_an_account_is_removed() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  opens_the_menu(&mut screen, CLAUDE);
  screen.click(&format!("remove-{CLAUDE}"));
  screen.awaits("Remove this account?");
  screen.settle();
  let asked = screen.text("remove-account");
  for text in [
    "Work",
    "Claude Code",
    "Team plan",
    "Its sign-in is deleted from this computer.",
    STAY,
  ] {
    assert!(asked.contains(text), "{text} is not in {asked}");
  }
  assert_eq!(screen.focus().as_deref(), Some("cancel"));
  screen.key("Enter");
  screen.settle();
  assert!(!screen.is_there("remove-account") && screen.is_there(CLAUDE));
  assert_eq!(screen.focus(), Some(format!("options-{CLAUDE}")));

  let begins = |screen: &Screen| {
    let settings = screen.desk.known.settings().get_untracked();
    settings
      .beginning(FERRY_TIMES)
      .account
      .map(|account| account.id.clone())
  };
  assert_eq!(begins(&screen).as_deref(), Some(CLAUDE));
  opens_the_menu(&mut screen, CLAUDE);
  screen.click(&format!("remove-{CLAUDE}"));
  screen.settle();
  let why = "The folder of the account cannot be deleted: a program uses it.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  screen.key("Shift+Tab");
  screen.key("Enter");
  screen.awaits(why);
  assert!(screen.text("remove-account").contains(why));
  stage.obeys();
  screen.key("Enter");
  screen.settle();
  assert!(!screen.is_there("remove-account") && !screen.is_there(CLAUDE));
  assert_eq!(begins(&screen).as_deref(), Some(PERSONAL));
  assert_eq!(screen.focus(), Some(format!("options-{CODEX}")));
}

#[test]
fn agents_give_the_focus_to_the_next_account_once_one_is_removed() {
  let stage = as_drawn();
  let mut screen = on(&stage);
  let accounts = |screen: &Screen| {
    let accounts = screen.desk.known.agents().into_iter().flat_map(|agent| agent.accounts);
    accounts.map(|account| account.id).collect::<Vec<_>>()
  };
  let removes = |screen: &mut Screen, account: &str| {
    opens_the_menu(screen, account);
    screen.click(&format!("remove-{account}"));
    screen.settle();
    screen.click("remove");
    let what = format!("{account} is gone");
    screen.until(&what, |screen| !screen.is_there(account) && dialog(screen).is_none());
    screen.settle();
  };
  let before = accounts(&screen);
  removes(&mut screen, &before[1]);
  assert_eq!(
    screen.focus(),
    Some(format!("options-{}", before[2])),
    "though it is that of another agent"
  );

  opens_the_menu(&mut screen, &before[2]);
  screen.click(&format!("remove-{}", before[2]));
  screen.settle();
  stage.change(|world| world.settings.accounts.retain(|account| account.id != before[2]));
  screen.until("the question has closed", |screen| dialog(screen).is_none());
  screen.settle();
  assert_eq!(
    screen.focus(),
    Some(format!("options-{}", before[3])),
    "another window has removed it"
  );

  screen.click(&format!("options-{}", before[0]));
  screen.key("Esc");
  screen.settle();
  stage.change(|world| world.settings.accounts.retain(|account| account.id != before[3]));
  screen.settle();
  assert_eq!(
    screen.focus(),
    Some(format!("options-{}", before[0])),
    "nobody has asked for that"
  );

  let last = accounts(&screen).last().cloned().unwrap();
  removes(&mut screen, &last);
  assert_eq!(screen.focus().as_deref(), Some("agents-add"));
}

#[test]
fn agents_say_what_goes_with_an_account() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let (key, api) = ("Its key is deleted from this computer.", "It is the only account of");
  for (id, says, not) in [
    (
      PERSONAL,
      &["Claude Code itself stays signed in on this computer."][..],
      &["deleted", api][..],
    ),
    (
      CODEX,
      &["Codex itself stays signed in on this computer."],
      &["deleted", api],
    ),
    (NORTHWIND, &[], &["deleted", "itself", api]),
    (TEAM, &[key], &[api]),
    (
      OPENROUTER,
      &[
        key,
        "It is the only account of OpenRouter, so OpenRouter is removed too.",
      ],
      &[],
    ),
    (OLLAMA, &["so Ollama in the studio is removed too."], &["deleted"]),
  ] {
    screen
      .desk
      .dialogs
      .open(Dialog::RemoveAccount { account: id.to_owned() });
    screen.settle();
    let asked = screen.text("remove-account");
    assert!(asked.contains(STAY), "{id}: {asked}");
    assert!(says.iter().all(|text| asked.contains(text)), "{id}: {asked}");
    assert!(!not.iter().any(|text| asked.contains(text)), "{id}: {asked}");
    screen.key("Escape");
    screen.settle();
  }
  stage.change(|world| world.settings.accounts.retain(|account| account.id != TEAM));
  screen.desk.dialogs.open(Dialog::RemoveAccount {
    account: DEEPSEEK.to_owned(),
  });
  screen.settle();
  assert!(
    !screen.text("remove-account").contains(api),
    "DeepSeek stays in the list"
  );
  stage.change(|world| world.settings.accounts.retain(|account| account.id != DEEPSEEK));
  screen.settle();
  assert!(!screen.is_there("remove-account"), "another window has removed it");
}

#[test]
fn agents_that_a_person_has_added_can_be_changed_and_go_with_their_last_account() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let has_edit = |agent: &str| screen.is_there(&format!("edit-agent-{agent}"));
  let agents = ["Claude Code", "Codex", "DeepSeek", "OpenRouter", "Ollama in the studio"];
  assert_eq!(agents.map(has_edit), [false, false, false, true, true]);
  screen.desk.dialogs.open(Dialog::RemoveAccount {
    account: OPENROUTER.to_owned(),
  });
  screen.settle();
  screen.click("remove");
  screen.settle();
  assert!(!screen.is_there("agent-OpenRouter") && !screen.is_there(OPENROUTER));
  screen.click("edit-agent-Ollama in the studio");
  let name = "Ollama in the studio".to_owned();
  assert_eq!(dialog(&screen), Some(Dialog::EditApi { name }));
}

#[test]
fn agents_may_hand_work_to_each_other() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  assert!(has_delegation(&mut screen));
  screen.click("delegation");
  screen.settle();
  assert!(!has_delegation(&mut screen));
  assert!(!stage.world(|world| world.settings.general.delegation));
  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::Delegation(_))), why);
  screen.click("delegation");
  screen.awaits(why);
  assert!(!has_delegation(&mut screen));
}

#[test]
fn agents_may_hand_work_to_each_other_as_the_switch_was_turned_last() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let sent = |stage: &Stage| {
    changes(stage, |change| match change {
      Change::Delegation(is_on) => Some(*is_on),
      _ => None,
    })
  };
  let held = stage.holds(|ask| matches!(ask, Ask::Change(_)));
  for is_on in [false, true, false, true] {
    screen.click("delegation");
    screen.settle();
    assert_eq!(has_delegation(&mut screen), is_on);
  }
  assert_eq!(sent(&stage), [false]);
  held.go();
  screen.settle();
  assert_eq!(sent(&stage), [false, true]);
  assert!(has_delegation(&mut screen));
  assert!(stage.world(|world| world.settings.general.delegation));
}

#[test]
fn agents_can_do_nothing_on_the_first_page_without_a_runner() {
  let stage = Stage::new();
  stage.change(|world| stands(world, "codex", Err(signed_out())));
  let mut screen = first(&stage);
  let renders = screen.renders(loses_the_runner);
  for name in ["AddsProject", "YourAgents", "FirstAccount"] {
    assert_eq!(renders.get(name), None, "{renders:?}");
  }
  let buttons = ["first-project", "sign-in-agent-Codex", "add-key-agent-DeepSeek"];
  for button in buttons {
    screen.click(button);
    screen.settle();
    assert_ne!(screen.focus().as_deref(), Some(button));
  }
  assert_eq!(dialog(&screen), None);
  assert!(screen.shows("Signed out"));
  for _ in 0..8 {
    screen.key("Tab");
    let focus = screen.focus().unwrap_or_default();
    assert!(!buttons.contains(&&*focus), "{focus}");
  }
  screen.picture("first-start-without-a-runner");

  has_the_runner_again(&mut screen);
  screen.wait(DOUBLE);
  screen.click("add-key-agent-DeepSeek");
  assert_eq!(dialog(&screen), Some(Dialog::DeepSeekKey));
}

#[test]
fn agents_have_no_open_menu_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  for button in [format!("model-{CLAUDE}"), format!("options-{CLAUDE}")] {
    assert!(screen.hears_a_key_on_the_page());
    screen.click(&button);
    screen.settle();
    assert!(!screen.hears_a_key_on_the_page(), "{button}");
    loses_the_runner(&mut screen);
    assert!(screen.hears_a_key_on_the_page(), "{button}");
    assert!(!screen.is_there(&format!("rename-{CLAUDE}")));
    has_the_runner_again(&mut screen);
  }
}

#[test]
fn agents_have_no_open_menu_of_an_account_that_is_found_signed_out() {
  for (account, kind, helps) in [
    (CLAUDE, FailureKind::SignedOut, "sign-in"),
    (CODEX, FailureKind::SignedOut, "sign-in"),
    (DEEPSEEK, FailureKind::KeyRefused, "replace-key"),
  ] {
    let stage = as_drawn();
    let mut screen = on(&stage);
    let (button, helps) = (format!("model-{account}"), format!("{helps}-{account}"));
    screen.wait(FEW_MINUTES);
    let stood = stage.change(|world| {
      let refused = Err(fails(kind, "It does not work any more."));
      world.standings.insert(account.to_owned(), refused).unwrap()
    });
    let held = stage.holds_replies(|ask| matches!(ask, Ask::Standing(_)));
    screen.click(&button);
    screen.settle();
    assert!(screen.is_there("model-menu") && !screen.hears_a_key_on_the_page());
    held.go();
    screen.awaits_id(&helps);
    screen.settle();
    assert!(!screen.is_there(&button) && !screen.is_there("model-menu"));
    assert!(screen.hears_a_key_on_the_page(), "{account}");

    stage.change(|world| stands(world, account, stood));
    screen.desk.known.ask_again(account);
    screen.awaits_id(&button);
    screen.settle();
    assert!(!screen.is_there("model-menu"), "{account}: nobody has opened it");
    screen.wait(DOUBLE);
    screen.click(&button);
    screen.settle();
    assert!(screen.is_there("model-menu"));
  }
}

#[test]
fn agents_keep_their_accounts_without_a_runner() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  screen.desk.dialogs.open(Dialog::RemoveAccount {
    account: CLAUDE.to_owned(),
  });
  screen.settle();
  loses_the_runner(&mut screen);
  screen.click("remove");
  screen.settle();
  assert_eq!(changes(&stage, |_| Some(())), []);
  assert!(screen.is_there("remove-account") && !screen.shows("is not there"));
  screen.picture("remove-account-without-a-runner");
  screen.click("cancel");
  screen.settle();
  assert!(!screen.is_there("remove-account"));

  has_the_runner_again(&mut screen);
  screen.desk.dialogs.open(Dialog::RemoveAccount {
    account: CLAUDE.to_owned(),
  });
  screen.settle();
  screen.click("remove");
  screen.settle();
  assert!(!screen.is_there("remove-account") && !screen.is_there(CLAUDE));
}

#[test]
fn first_start_describes_the_mode_for_new_chats() {
  use simpleharness_link::approval::Mode;
  let stage = Stage::new();
  let mut screen = first(&stage);
  assert!(screen.shows("without asking, even outside the folder"));
  assert!(screen.shows("Settings under General"));
  stage.change(|world| world.settings.general.mode = Mode::Write);
  screen.awaits("ask you before they run a command");
  stage.change(|world| world.settings.general.mode = Mode::Read);
  screen.awaits("ask before they change files or run commands");
}

#[test]
fn agents_stand_on_the_page_of_the_first_start() {
  let stage = Stage::new();
  stage.change(only_claude_is_signed_in);
  let mut screen = first(&stage);
  for (agent, text) in [
    ("agent-Claude Code", "Max plan"),
    ("agent-Codex", "Signed out"),
    ("agent-DeepSeek", "No key yet"),
  ] {
    let said = says(&mut screen, agent);
    assert!(said.contains(text), "{agent}: {said}");
  }
  assert!(screen.shows("Add a project to begin") && screen.shows("Your agents"));
  screen.click("add-key-agent-DeepSeek");
  assert_eq!(dialog(&screen), Some(Dialog::DeepSeekKey));
  let opened = screen.desk.dialogs.all().get_untracked();
  screen.desk.dialogs.close(&opened[0]);
  screen.settle();

  screen.click("sign-in-agent-Codex");
  screen.awaits("Waiting for your browser");
  assert!(screen.is_there("cancel-agent-Codex"));
  let to = SignInTo::Account("codex".to_owned());
  stage.signs_in(&to);
  screen.until("it was asked again", |screen| {
    says(screen, "agent-Codex").contains("Signed in with ChatGPT")
  });

  let router = AgentKind::Api {
    name: "OpenRouter".to_owned(),
    address: Url::parse("https://openrouter.ai/api/v1").unwrap(),
    images: false,
  };
  let added = |id: &str, agent| Account {
    id: id.to_owned(),
    name: "Main".to_owned(),
    agent,
    key: Some(format!("{id}/key")),
    model: None,
    effort: None,
  };
  stage.change(|world| {
    let accounts = [
      added("api-1", router.clone()),
      added("api-2", router),
      added("api-3", deepseek()),
    ];
    world.settings.accounts.extend(accounts);
    stands(world, "api-2", Err(refusal(NOT_REACHED)));
  });
  screen.awaits("OpenRouter");
  screen.settle();
  assert!(
    says(&mut screen, "agent-OpenRouter").contains("Key saved"),
    "the first one counts"
  );
  assert!(says(&mut screen, "agent-DeepSeek").contains("Key saved"));
  assert_eq!(screen.ids("edit-"), [""; 0]);

  stage.change(|world| {
    let project = Project {
      folder: FERRY_TIMES.to_owned(),
      ..Project::default()
    };
    world.settings.projects.push(project);
  });
  screen.settle();
  assert!(!screen.is_there("first-project"), "it goes with the first project");
}

#[test]
fn agents_stand_below_what_the_runner_says_of_a_folder_on_the_first_page() {
  let stage = Stage::new();
  let why = "The folder can’t be read: access is denied.";
  stage.change(|world| world.folders.insert(r"E:\secret".to_owned(), Err(refusal(why))));
  let mut screen = first(&stage);
  for folder in [r"E:\secret", FERRY_TIMES] {
    stage.picks(folder);
  }
  screen.click("first-project");
  screen.awaits(why);
  assert_eq!(changes(&stage, |_| Some(())).len(), 0);
  screen.click("first-project");
  screen.settle();
  let of_the_project = Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  };
  assert_eq!(screen.desk.places.now().get_untracked(), of_the_project);
  assert!(!screen.shows(why) && !screen.is_there("first-project"));
}

#[test]
fn agents_on_the_first_page_are_asked_again_as_well() {
  let stage = Stage::new();
  stage.change(|world| stands(world, "codex", Err(signed_out())));
  let mut screen = first(&stage);
  assert_eq!(standings_asked(&stage), ["claude-code", "codex"]);
  let in_front = screen.desk.places.in_front().clone();
  stage.change(|world| stands(world, "codex", Err(not_installed())));
  in_front.set(false);
  in_front.set(true);
  screen.settle();
  assert!(says(&mut screen, "agent-Codex").contains("Not installed"));
  screen.click("how-to-install-agent-Codex");
  screen.awaits_id("agent-instructions");
  assert!(stage.shown().is_empty());
  screen.click("agent-instructions");
  assert_eq!(stage.shown(), ["https://developers.openai.com/codex/cli"]);
  screen.key("Esc");
  screen.settle();

  stage.forget_asked();
  stage.change(|world| stands(world, "codex", Ok(works(None, Some("Plus")))));
  in_front.set(false);
  in_front.set(true);
  screen.settle();
  assert_eq!(standings_asked(&stage), ["codex"]);
  assert!(says(&mut screen, "agent-Codex").contains("Plus plan"));
}

#[test]
fn agents_of_the_first_page_are_in_the_middle_and_scroll_in_a_low_window() {
  let stage = Stage::new();
  stage.change(|world| stands(world, "codex", Err(signed_out())));
  let draws = |ctx: &mut Ctx| ctx.mount::<FirstStart>(());
  let mut screen = Screen::of(&stage, (1000, 800), draws);
  screen.settle();
  let (button, card) = (screen.bounds("first-project"), screen.bounds("agent-Claude Code"));
  assert_eq!(button.x + button.width / 2.0, 500.0);
  assert_eq!((card.x, card.width), (220.0, 560.0));
  // The title and the three lines of the note stand above the button.
  let (above, last) = (button.y - 122.0, screen.bounds("first-agent-note"));
  let below = 800.0 - 40.0 - (last.y + last.height);
  assert!((above - below).abs() <= 1.0, "{above} above and {below} below");

  screen.resize(360, 260);
  screen.settle();
  assert!(!screen.in_view("add-key-agent-DeepSeek"));
  for _ in 0..3 {
    screen.key("Tab");
    screen.settle();
  }
  assert_eq!(screen.focus().as_deref(), Some("add-key-agent-DeepSeek"));
  assert!(screen.in_view("add-key-agent-DeepSeek"));
  for (down, end, other) in [
    (2000.0, "first-agent-note", "first-project"),
    (-2000.0, "first-project", "first-agent-note"),
  ] {
    screen.scroll("agent-DeepSeek", down);
    screen.settle();
    assert!(screen.in_view(end) && !screen.in_view(other), "{end}");
  }
}

#[test]
fn agents_are_used_with_the_keyboard_alone() {
  let stage = Stage::drawn();
  let mut screen = Screen::of(&stage, (800, 900), page);
  screen.settle();
  for id in [
    "agents-add",
    "model-claude-personal",
    "options-claude-personal",
    "model-claude-work",
  ] {
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.key("Tab");
  screen.key("Enter");
  screen.settle();
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert!(screen.bounds(CLAUDE).y < screen.bounds(PERSONAL).y, "it was put first");
  assert_eq!(screen.focus(), Some(format!("options-{CLAUDE}")));
  screen.key("Enter");
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus(), Some(format!("name-{CLAUDE}")));
  screen.write("Office");
  screen.key("Enter");
  screen.settle();
  assert!(says(&mut screen, CLAUDE).contains("Office"));
  assert_eq!(screen.focus(), Some(format!("options-{CLAUDE}")));

  let signs_in = format!("sign-in-{NORTHWIND}");
  for _ in 0..5 {
    screen.key("Tab");
  }
  assert_eq!(screen.focus().as_ref(), Some(&signs_in));
  screen.key("Enter");
  screen.awaits("Waiting for your browser");
  screen.settle();
  assert_eq!(screen.focus(), Some(format!("cancel-{NORTHWIND}")));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.focus(), Some(signs_in));
}

#[test]
fn agents_render_only_the_row_that_changes() {
  let stage = Stage::drawn();
  let mut screen = on(&stage);
  let renders = screen.renders(|screen| {
    stage.change(|world| account(world, CLAUDE).name = "Office".to_owned());
    screen.awaits("Office");
    screen.settle();
  });
  assert_eq!(renders.get("AccountLine"), Some(&1), "{renders:?}");
  assert_eq!(renders.get("AgentGroup"), Some(&1), "{renders:?}");
  assert_eq!(renders.get("AgentsPage"), None, "{renders:?}");

  let renders = screen.renders(|screen| {
    screen.click("delegation");
    screen.settle();
  });
  for name in ["AccountLine", "AgentGroup", "Accounts", "Note", "AgentsPage"] {
    assert_eq!(renders.get(name), None, "{renders:?}");
  }

  let renders = screen.renders(|screen| {
    screen.click(&format!("sign-in-{NORTHWIND}"));
    screen.awaits("Waiting for your browser");
    screen.settle();
  });
  assert_eq!(renders.get("AccountLine"), Some(&1), "{renders:?}");
  assert_eq!(renders.get("AgentGroup"), None, "{renders:?}");
}

#[test]
fn agents_fit_into_a_narrow_window_with_all_that_is_long_or_strange() {
  let stage = Stage::drawn();
  let name = "Harbour office ".repeat(14);
  let strange = "\u{202e}evil\u{200b}\nאבג دفتر ";
  stage.change(|world| {
    account(world, PERSONAL).name = name.clone();
    account(world, CODEX).name = strange.to_owned();
    account(world, CLAUDE).model = Some("a-model-with-a-name-".repeat(10));
    stands(world, CLAUDE, Ok(works(Some(&name), Some(&name))));
    stands(world, OLLAMA, Err(refusal(NOT_REACHED)));
    account(world, OLLAMA).agent = AgentKind::Api {
      name: name.clone(),
      address: Url::parse(&format!("https://{}example.com/v1", "models-of-the-office.".repeat(10))).unwrap(),
      images: false,
    };
  });
  for width in [440, 720, 800] {
    let mut screen = Screen::of(&stage, (width, 900), page);
    screen.settle();
    assert_eq!(screen.sticks_out_of("agents-page"), [""; 0], "{width}");
    assert!(!screen.texts().contains('\u{202e}') && !screen.texts().contains('\u{200b}'));
  }
  let mut screen = on(&stage);
  for id in [PERSONAL, OLLAMA, CODEX] {
    screen
      .desk
      .dialogs
      .open(Dialog::RemoveAccount { account: id.to_owned() });
    screen.settle();
    assert_eq!(screen.sticks_out_of("remove-account"), [""; 0], "{id}");
    screen.key("Escape");
    screen.settle();
  }
}
