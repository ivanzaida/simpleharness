use lurq::app::events::ClipboardContent;
use serde::Serialize;
use serde_json::{Value as Json, json};
use simpleharness::known::SignInTo;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::agent::LoginMethod::{self, Console, Sso, Subscription};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::settings::{Account, AgentKind, Change, NewAccount, Typed, deepseek};
use simpleharness_link::told::{Told, Value};
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::presses::DOUBLE;

use crate::support::scene::{CSV, DEEPSEEK, NORTHWIND, OLLAMA, OPENROUTER, TEAM};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, SIGN_IN_PAGE, Stage};

pub const KEY: &str = "sk-1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c";
const STUDIO: &str = "http://192.168.1.20:11434/v1";
pub const NO_ANSWER: &str =
  "Ollama in the studio cannot be reached at http://192.168.1.20:11434/v1: nobody answers there.";

fn opens(stage: &Stage, dialog: Dialog) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  asks_for(&mut screen, dialog);
  screen
}

fn asks_for(screen: &mut Screen, dialog: Dialog) {
  screen.desk.dialogs.open(dialog);
  screen.settle();
}

pub fn add_to(agent: &str) -> Dialog {
  Dialog::AddAccount {
    agent: Some(agent.to_owned()),
  }
}

pub fn key_of(account: &str) -> Dialog {
  Dialog::Key {
    account: account.to_owned(),
  }
}

pub fn edit(api: &str) -> Dialog {
  Dialog::EditApi { name: api.to_owned() }
}

pub fn types(screen: &mut Screen, id: &str, text: &str) {
  screen.click(id);
  screen.key("Ctrl+A");
  screen.key("Delete");
  screen.write(text);
}

fn presses(screen: &mut Screen, id: &str) {
  screen.click(id);
  screen.settle();
}

fn chooses(screen: &mut Screen, item: &str) {
  presses(screen, "account-agent");
  presses(screen, item);
}

fn is_open(screen: &Screen) -> bool {
  !screen.desk.dialogs.all().get_untracked().is_empty()
}

fn names(stage: &Stage) -> Vec<String> {
  let name = |account: &Account| format!("{}, {}", account.agent.name(), account.name);
  stage.world(|world| world.settings.accounts.iter().map(name).collect())
}

pub fn newest(stage: &Stage) -> Account {
  let last = stage.world(|world| world.settings.accounts.last().cloned());
  last.expect("it was added")
}

fn sent(what: &impl Serialize) -> Json {
  serde_json::to_value(what).expect("it is sent to the runner")
}

fn added(stage: &Stage) -> Vec<Json> {
  stage.asked(|ask| match ask {
    Ask::Change(Change::AddAccount(new)) => Some(sent(new)),
    _ => None,
  })
}

fn changes(stage: &Stage) -> Vec<Json> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => Some(sent(change)),
    _ => None,
  })
}

fn cancelled(stage: &Stage) -> usize {
  let cancelled = stage.asked(|ask| matches!(ask, Ask::CancelSignIn(_)).then_some(()));
  cancelled.len()
}

fn is_of_a_new_one(ask: &Ask) -> bool {
  matches!(ask, Ask::Standing(account) if account.starts_with("api-"))
}

fn no(kind: FailureKind, sentence: &str) -> Refusal {
  Refusal {
    kind,
    told: Told::said(sentence),
  }
}

pub fn new_ones_are(stage: &Stage, kind: FailureKind, sentence: &str) {
  let refusal = no(kind, sentence);
  stage.answers(move |ask| is_of_a_new_one(ask).then(|| Err(refusal.clone())));
}

fn standing_of(stage: &Stage, account: &str, kind: FailureKind, sentence: &str) {
  let (account, refusal) = (account.to_owned(), no(kind, sentence));
  stage.answers(move |ask| match ask {
    Ask::Standing(asked) if *asked == account => Some(Err(refusal.clone())),
    _ => None,
  });
}

fn waits_for_the_browser<'s>(stage: &'s Stage, agent: &str) -> (Screen<'s>, SignInTo) {
  let mut screen = opens(stage, add_to(agent));
  types(&mut screen, "account-name", "Freelance");
  presses(&mut screen, "account-add");
  screen.awaits("Waiting for your browser");
  let to = SignInTo::Account(newest(stage).id);
  (screen, to)
}

pub fn has_an_api_filled_in(screen: &mut Screen) {
  types(screen, "account-name", "Ollama in the studio");
  types(screen, "account-address", STUDIO);
  types(screen, "account-model", "qwen3-coder:30b");
}

pub fn drawn_without_ollama() -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.accounts.retain(|account| account.id != OLLAMA));
  stage
}

fn offers(stage: &Stage, methods: &[LoginMethod]) {
  let methods = methods.to_vec();
  stage.answers(move |ask| matches!(ask, Ask::ClaudeLogins).then(|| Ok(Reply::LoginMethods(methods.clone()))));
}

fn requested(stage: &Stage) -> Vec<LoginMethod> {
  stage.asked(|ask| match ask {
    Ask::SignInWith(_, method) => Some(*method),
    _ => None,
  })
}

#[test]
fn empty_pc_add_account_sends_the_login_method_that_was_chosen() {
  let stage = Stage::drawn();
  offers(&stage, &[Subscription, Console, Sso]);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::ClaudeLogins));
  let mut screen = opens(&stage, add_to("Claude Code"));
  types(&mut screen, "account-name", "Freelance");
  screen.key("Enter");
  screen.settle();
  presses(&mut screen, "account-add");
  assert!(added(&stage).is_empty());
  assert!(!screen.shows("Waiting for your browser"));
  held.go();
  screen.awaits("Anthropic Console");
  screen.click("account-login-method-segment-3");
  screen.settle();
  screen.picture("empty-pc-login");
  presses(&mut screen, "account-add");
  screen.awaits("Waiting for your browser");
  assert_eq!(requested(&stage), [Sso]);
}

#[test]
fn empty_pc_add_account_finds_claude_installed_while_the_dialog_is_open() {
  use crate::agents::{not_installed, on, signed_out, stands};
  use crate::support::scene::{CLAUDE, PERSONAL};

  let stage = Stage::drawn();
  for account in [CLAUDE, PERSONAL] {
    stage.change(|world| stands(world, account, Err(not_installed())));
  }
  let mut screen = on(&stage);
  presses(&mut screen, "agents-add");
  assert_eq!(screen.text("account-agent-label"), "Codex");
  chooses(&mut screen, "add-to-Codex");
  types(&mut screen, "account-name", "Freelance");

  screen.desk.places.in_front().set(false);
  for account in [CLAUDE, PERSONAL] {
    stage.change(|world| stands(world, account, Err(signed_out())));
  }
  offers(&stage, &[Subscription, Console, Sso]);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::ClaudeLogins));
  screen.desk.places.in_front().set(true);
  screen.awaits_id(PERSONAL);
  screen.settle();
  chooses(&mut screen, "add-to-Claude Code");
  assert_eq!(screen.text("account-agent-label"), "Claude Code");
  assert!(!screen.is_there("account-login-method"));
  screen.click("account-name");
  screen.key("Enter");
  screen.settle();
  presses(&mut screen, "account-add");
  assert!(added(&stage).is_empty());

  held.go();
  screen.awaits("Anthropic Console");
  presses(&mut screen, "account-login-method-segment-3");
  presses(&mut screen, "account-add");
  screen.awaits("Waiting for your browser");
  assert_eq!(requested(&stage), [Sso]);
}

#[test]
fn empty_pc_add_account_ignores_late_login_methods_after_reselection() {
  use std::sync::atomic::{AtomicBool, Ordering};

  let stage = Stage::drawn();
  let first = AtomicBool::new(true);
  let old = stage.holds_replies(move |ask| matches!(ask, Ask::ClaudeLogins) && first.swap(false, Ordering::Relaxed));
  let mut screen = opens(&stage, Dialog::AddAccount { agent: None });
  screen.until("the first lookup began", |_| {
    !stage
      .asked(|ask| matches!(ask, Ask::ClaudeLogins).then_some(()))
      .is_empty()
  });
  chooses(&mut screen, "add-to-Codex");
  offers(&stage, &[Subscription, Console, Sso]);
  chooses(&mut screen, "add-to-Claude Code");
  screen.awaits("Anthropic Console");
  presses(&mut screen, "account-login-method-segment-3");
  old.go();
  screen.settle();
  assert!(screen.shows("Anthropic Console"));
  offers(&stage, &[Console]);
  chooses(&mut screen, "add-to-Claude Code");
  screen.until("only Console remains", |screen| {
    screen.shows("Anthropic Console") && !screen.is_there("account-login-method-segment-2")
  });
  types(&mut screen, "account-name", "Freelance");
  screen.key("Enter");
  screen.awaits("Waiting for your browser");
  assert_eq!(requested(&stage), [Console]);
}

#[test]
fn accounts_a_sign_in_adds_one() {
  let own = [
    ("Claude Code", AgentKind::ClaudeCode { own_folder: true }),
    ("Codex", AgentKind::Codex { own_folder: true }),
  ];
  for (agent, kind) in own {
    let stage = Stage::drawn();
    let (mut screen, to) = waits_for_the_browser(&stage, agent);
    assert_eq!(
      added(&stage),
      [sent(&NewAccount {
        name: "Freelance".to_owned(),
        agent: kind,
        key: None,
        model: None,
        effort: None,
      })]
    );
    assert_eq!(stage.shown(), [SIGN_IN_PAGE]);
    assert!(screen.shows("This closes by itself when you’re done."));
    assert!(is_open(&screen));

    stage.signs_in(&to);
    screen.until("the dialog has closed", |screen| !is_open(screen));
    screen.settle();
    assert!(names(&stage).contains(&format!("{agent}, Freelance")));
    assert_eq!(cancelled(&stage), 0);
  }
}

#[test]
fn accounts_a_sign_in_can_be_given_up_and_begun_afresh() {
  for way in ["account-cancel", "dialog-close", "Esc"] {
    let stage = Stage::drawn();
    let before = names(&stage);
    let (mut screen, _) = waits_for_the_browser(&stage, "Claude Code");
    match way {
      "Esc" => screen.key("Esc"),
      button => screen.click(button),
    }
    screen.settle();
    assert!(!is_open(&screen), "{way}");
    assert_eq!((names(&stage), cancelled(&stage)), (before, 1), "{way}");

    asks_for(&mut screen, add_to("Claude Code"));
    assert_eq!(screen.value("account-name"), "", "{way}");
    types(&mut screen, "account-name", "Freelance");
    presses(&mut screen, "account-add");
    screen.awaits("Waiting for your browser");
    stage.signs_in(&SignInTo::Account(newest(&stage).id));
    screen.until("the dialog has closed", |screen| !is_open(screen));
    assert!(names(&stage).contains(&"Claude Code, Freelance".to_owned()), "{way}");
  }
}

#[test]
fn accounts_a_sign_in_that_failed_says_why() {
  let stage = Stage::drawn();
  let before = names(&stage);
  let (mut screen, to) = waits_for_the_browser(&stage, "Claude Code");
  stage.sign_in_fails(&to, "Claude Code did not finish its sign-in: the page was closed.");
  screen.awaits_id("account-refused");
  screen.settle();
  assert_eq!(
    screen.text("account-refused"),
    "The sign-in didn’t finish, so no account was added. Claude Code did not finish its sign-in: the page was closed."
  );
  assert_eq!(screen.text("account-add"), "Try again");
  assert_eq!(names(&stage), before);
  assert_eq!(screen.value("account-name"), "Freelance");

  presses(&mut screen, "account-add");
  screen.awaits("Waiting for your browser");
  stage.signs_in(&SignInTo::Account(newest(&stage).id));
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert!(names(&stage).contains(&"Claude Code, Freelance".to_owned()));
}

#[test]
fn accounts_a_sign_in_that_is_over_has_to_have_succeeded() {
  let stage = Stage::drawn();
  let before = names(&stage);
  let (mut screen, to) = waits_for_the_browser(&stage, "Codex");
  let SignInTo::Account(account) = &to else {
    unreachable!("it is that of an account");
  };
  standing_of(&stage, account, FailureKind::SignedOut, "Codex is signed out.");
  stage.signs_in(&to);
  screen.awaits_id("account-refused");
  screen.settle();
  assert!(screen.text("account-refused").ends_with("Codex is signed out."));
  assert_eq!(names(&stage), before);

  let (mut screen, _) = waits_for_the_browser(&stage, "Codex");
  stage.crash();
  screen.awaits_id("account-refused");
  screen.until("it has been given up", |_| names(&stage) == before);
}

#[test]
fn accounts_a_key_is_tried_at_once() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  assert!(!screen.shows("optional"));
  types(&mut screen, "account-name", "  Freelance ");
  types(&mut screen, "account-key", &format!(" {KEY} "));
  let held = stage.holds(is_of_a_new_one);
  screen.key("Enter");
  screen.awaits("Checking");
  assert_eq!(
    added(&stage),
    [sent(&NewAccount {
      name: "Freelance".to_owned(),
      agent: deepseek(),
      key: Some(Typed::new(KEY.to_owned())),
      model: Some("deepseek-flash".to_owned()),
      effort: None,
    })]
  );
  screen.key("Enter");
  screen.click("account-add");
  assert!(is_open(&screen));

  held.go();
  screen.until("the dialog has closed", |screen| !is_open(screen));
  screen.settle();
  assert_eq!(added(&stage).len(), 1);
  assert!(names(&stage).contains(&"DeepSeek, Freelance".to_owned()));
}

#[test]
fn accounts_first_one_of_an_agent_leaves_the_model_to_the_runner() {
  let stage = Stage::new();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-name", "Freelance");
  types(&mut screen, "account-key", KEY);
  presses(&mut screen, "account-add");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  let account = newest(&stage);
  assert_eq!((account.agent, account.model), (deepseek(), None));
}

#[test]
fn accounts_a_refused_key_leaves_nothing_but_what_was_typed() {
  let stage = Stage::drawn();
  let before = names(&stage);
  new_ones_are(
    &stage,
    FailureKind::KeyRefused,
    "DeepSeek does not accept the key (401).",
  );
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-name", "Freelance");
  types(&mut screen, "account-key", KEY);
  presses(&mut screen, "account-add");
  screen.awaits("DeepSeek doesn’t accept this key. Is all of it there?");
  screen.settle();
  assert!(!screen.shows("(401)"));
  assert!(!screen.is_there("account-refused"));
  assert_eq!(screen.text("account-add"), "Try again");
  assert_eq!(names(&stage), before);
  assert_eq!(
    (screen.value("account-name"), screen.value("account-key")),
    ("Freelance".to_owned(), KEY.to_owned())
  );

  screen.click("account-key");
  screen.write("6");
  assert!(!screen.shows("Is all of it there?"));
  assert_eq!(screen.text("account-add"), "Add account");
  stage.obeys();
  screen.key("Enter");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  screen.settle();
  assert!(names(&stage).contains(&"DeepSeek, Freelance".to_owned()));
}

#[test]
fn accounts_what_is_wrong_with_neither_name_nor_key_stands_above_the_buttons() {
  let stage = Stage::drawn();
  let before = names(&stage);
  let why = "DeepSeek cannot be reached at https://api.deepseek.com/: no such host is known.";
  new_ones_are(&stage, FailureKind::Other, why);
  for agent in ["DeepSeek", "OpenRouter"] {
    let mut screen = opens(&stage, add_to(agent));
    types(&mut screen, "account-name", "Freelance");
    types(&mut screen, "account-key", KEY);
    presses(&mut screen, "account-add");
    screen.awaits_id("account-refused");
    screen.settle();
    assert_eq!(screen.text("account-refused"), why);
    assert_eq!(names(&stage), before);
  }

  stage.obeys();
  let why = "This cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::AddAccount(_))), why);
  let mut screen = opens(&stage, add_to("Codex"));
  types(&mut screen, "account-name", "Freelance");
  presses(&mut screen, "account-add");
  screen.awaits_id("account-refused");
  assert_eq!(screen.text("account-refused"), why);
}

#[test]
fn accounts_that_are_being_tried_go_with_their_dialog() {
  for is_added in [false, true] {
    let stage = Stage::drawn();
    let before = names(&stage);
    let mut screen = opens(&stage, add_to("DeepSeek"));
    types(&mut screen, "account-name", "Freelance");
    types(&mut screen, "account-key", KEY);
    let held = match is_added {
      true => stage.holds(is_of_a_new_one),
      false => stage.holds_replies(|ask| matches!(ask, Ask::Change(Change::AddAccount(_)))),
    };
    screen.click("account-add");
    screen.awaits("Checking");
    screen.key("Esc");
    held.go();
    screen.until("it has been given up", |_| names(&stage) == before);
    assert!(!is_open(&screen));
  }
}

#[test]
fn accounts_that_are_being_tried_go_with_the_window() {
  for by_key in [false, true] {
    let stage = Stage::drawn();
    let before = names(&stage);
    let held = by_key.then(|| stage.holds(is_of_a_new_one));
    let screen = match by_key {
      false => waits_for_the_browser(&stage, "Codex").0,
      true => {
        let mut screen = opens(&stage, add_to("DeepSeek"));
        types(&mut screen, "account-name", "Freelance");
        types(&mut screen, "account-key", KEY);
        screen.click("account-add");
        screen.awaits("Checking");
        screen
      }
    };
    let id = newest(&stage).id;
    let desk = screen.desk.clone();
    drop(screen);
    stage.block_on(desk.known.leave());
    drop(desk);
    let left = stage.world(|world| world.remembered.clone()).unwrap();
    assert!(names(&stage) == before || left["tried"] == json!([id]), "{left}");

    let mut next = Screen::on(&stage);
    next.until("it is removed", |_| names(&stage) == before);
    // Nobody hears the answer any more in a program that has ended.
    drop(held);
    next.desk.places.go(Place::Settings(Page::Agents));
    next.settle();
    assert!(!next.shows("Freelance"));
  }
}

#[test]
fn accounts_another_api_changes_the_fields_there_and_back() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, Dialog::AddAccount { agent: None });
  assert_eq!(screen.text("account-agent-label"), "Claude Code");
  types(&mut screen, "account-name", "Freelance");
  let fields = ["account-key", "account-address", "account-model", "account-sees"];
  let shown = |screen: &Screen| fields.map(|id| screen.is_there(id));
  assert_eq!(shown(&screen), [false; 4]);

  chooses(&mut screen, "add-to-DeepSeek");
  assert_eq!(shown(&screen), [true, false, false, false]);
  types(&mut screen, "account-key", KEY);

  chooses(&mut screen, "add-another-api");
  assert_eq!(shown(&screen), [true; 4]);
  assert_eq!(screen.text("account-agent-label"), "Another API");
  assert_eq!(screen.value("account-name"), "Freelance");
  assert_eq!(
    screen.value("account-key"),
    "",
    "a key is for the site it was typed in for"
  );
  types(&mut screen, "account-address", STUDIO);
  types(&mut screen, "account-model", "qwen3-coder:30b");
  presses(&mut screen, "account-sees");

  chooses(&mut screen, "add-to-OpenRouter");
  assert_eq!(shown(&screen), [true, false, true, false]);
  assert_eq!(screen.value("account-key"), "");

  chooses(&mut screen, "add-to-DeepSeek");
  assert_eq!(screen.value("account-key"), KEY);
  chooses(&mut screen, "add-another-api");
  assert_eq!(
    ["account-name", "account-address", "account-model"].map(|id| screen.value(id)),
    ["Freelance", STUDIO, "qwen3-coder:30b"]
  );
  assert_eq!(screen.said("account-sees", "a11y_checked").as_deref(), Some("true"));
  assert_eq!(added(&stage).len(), 0);

  let screen = opens(&stage, Dialog::AddApi);
  assert_eq!(shown(&screen), [true; 4]);
  assert_eq!(screen.text("account-agent-label"), "Another API");
}

#[test]
fn accounts_a_key_does_not_come_to_another_agent_by_undoing() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-key", KEY);
  chooses(&mut screen, "add-to-OpenRouter");
  screen.click("account-key");
  screen.key("Ctrl+Z");
  assert_eq!(screen.value("account-key"), "");
}

#[test]
fn accounts_a_name_is_looked_at_before_anything_is_asked() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("Codex"));
  presses(&mut screen, "account-add");
  assert!(screen.shows("The name is missing."));
  types(&mut screen, "account-name", " northwind CLIENT ");
  assert!(!screen.shows("The name is missing."));
  presses(&mut screen, "account-add");
  assert!(screen.shows("Codex has an account northwind CLIENT already. Take another name, to tell them apart."));
  assert_eq!(screen.text("account-add"), "Sign in");

  chooses(&mut screen, "add-another-api");
  assert!(!screen.shows("Take another name"));
  types(&mut screen, "account-address", STUDIO);
  types(&mut screen, "account-model", "qwen3-coder:30b");
  for name in ["claude code", "Codex", "deepseek", "OPENROUTER"] {
    types(&mut screen, "account-name", name);
    presses(&mut screen, "account-add");
    let says = format!("There is an agent {name} already. Take another name.");
    assert!(screen.shows(&says), "{name}");
  }
  assert_eq!(added(&stage).len(), 0);
}

#[test]
fn accounts_say_all_that_is_wrong_at_once_and_lead_to_the_first() {
  const NAME: &str = "The name is missing.";
  const ADDRESS: &str = "The address is missing.";
  const KEY_MISSING: &str = "The key is missing.";
  const MODEL: &str = "The model is missing.";
  let wrong = |screen: &mut Screen| {
    let fields = ["account-name", "account-address", "account-key", "account-model"];
    let is_wrong = |id: &&str| screen.is_there(id) && screen.said(id, "a11y_invalid").as_deref() == Some("true");
    fields.into_iter().filter(is_wrong).collect::<Vec<_>>()
  };
  let stage = drawn_without_ollama();
  let mut screen = opens(&stage, Dialog::AddApi);
  screen.click("account-model");
  screen.key("Enter");
  screen.settle();
  for says in [NAME, ADDRESS, MODEL] {
    assert!(screen.shows(says), "{says}");
  }
  assert!(!screen.shows(KEY_MISSING), "not every API wants one");
  assert_eq!(wrong(&mut screen), ["account-name", "account-address", "account-model"]);
  assert_eq!(screen.focus().as_deref(), Some("account-name"));
  screen.picture("add-another-api-all-missing");

  screen.write("OpenRouter");
  screen.settle();
  assert_eq!(wrong(&mut screen), ["account-address", "account-model"]);
  screen.key("Enter");
  screen.settle();
  assert!(screen.shows("There is an agent OpenRouter already. Take another name."));
  assert_eq!(wrong(&mut screen), ["account-name", "account-address", "account-model"]);
  types(&mut screen, "account-name", "Ollama in the studio");
  for _ in 0..2 {
    screen.click("account-model");
    screen.key("Enter");
    screen.settle();
    assert_eq!(wrong(&mut screen), ["account-address", "account-model"]);
    assert_eq!(
      screen.focus().as_deref(),
      Some("account-address"),
      "also when the same is wrong again"
    );
  }

  chooses(&mut screen, "add-to-DeepSeek");
  assert_eq!(wrong(&mut screen), [""; 0]);
  types(&mut screen, "account-name", "team");
  screen.key("Enter");
  screen.settle();
  assert!(screen.shows("DeepSeek has an account team already. Take another name, to tell them apart."));
  assert!(screen.shows(KEY_MISSING));
  assert_eq!(wrong(&mut screen), ["account-name", "account-key"]);
  assert_eq!(screen.focus().as_deref(), Some("account-name"));

  let mut screen = opens(&stage, key_of(TEAM));
  screen.key("Tab");
  presses(&mut screen, "key-save");
  assert!(screen.shows(KEY_MISSING));
  assert_eq!(screen.focus().as_deref(), Some("key"));

  let mut screen = opens(&stage, edit("OpenRouter"));
  types(&mut screen, "api-address", "openrouter.ai");
  presses(&mut screen, "api-save");
  assert!(screen.shows("The address has to begin with https:// or http://."));
  assert_eq!(screen.focus().as_deref(), Some("api-address"));
  assert_eq!((added(&stage).len(), changes(&stage).len()), (0, 0));
}

#[test]
fn accounts_lead_to_the_field_that_the_runner_refuses() {
  let stage = Stage::drawn();
  new_ones_are(&stage, FailureKind::KeyRefused, "The key is not accepted (401).");
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-key", KEY);
  types(&mut screen, "account-name", "Freelance");
  presses(&mut screen, "account-add");
  screen.awaits("Is all of it there?");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("account-key"));

  let mut screen = opens(&stage, edit("OpenRouter"));
  types(&mut screen, "api-address", "https://eu.openrouter.ai/api/v1");
  let why = "This cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), why);
  presses(&mut screen, "api-save");
  screen.awaits(why);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("api-address"));
}

#[test]
fn accounts_a_name_that_the_runner_refuses_is_said_at_the_name() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-name", "Freelance");
  types(&mut screen, "account-key", KEY);
  let told = Told::new(
    "account.has_that_name",
    [("agent", Value::from("DeepSeek")), ("name", Value::from("Freelance"))],
  );
  let says = told.sentence.replace('`', "");
  stage.answers(move |ask| {
    let refusal = Refusal {
      kind: FailureKind::Other,
      told: told.clone(),
    };
    matches!(ask, Ask::Change(Change::AddAccount(_))).then(|| Err(refusal))
  });
  presses(&mut screen, "account-add");
  screen.awaits("Take another name");
  assert!(screen.texts().replace('`', "").contains(&says), "{}", screen.texts());
  assert!(!screen.is_there("account-refused"));
  let (name, key) = (screen.bounds("account-name").y, screen.bounds("account-key").y);
  assert!(key - name > 100.0, "it stands between the two");
}

#[test]
fn accounts_what_the_runner_refuses_is_said_in_the_words_of_the_window() {
  let refuses = || {
    let refusal = Refusal {
      kind: FailureKind::Other,
      told: Told {
        sentence: "Only for the log.".to_owned(),
        ..Told::new("account.gone", [])
      },
    };
    let stage = Stage::drawn();
    stage.answers(move |ask| {
      matches!(ask, Ask::Standing(_) | Ask::Change(Change::Api { .. })).then(|| Err(refusal.clone()))
    });
    stage
  };
  let stage = refuses();
  let (mut screen, to) = waits_for_the_browser(&stage, "Codex");
  stage.signs_in(&to);
  screen.awaits("The sign-in didn’t finish, so no account was added. This account is no longer there.");

  let (name, key) = (("account-name", "Freelance"), ("account-key", KEY));
  let dialogs = [
    (
      add_to("OpenRouter"),
      vec![name, key],
      "account-add",
      "This account is no longer there.",
    ),
    (
      key_of(TEAM),
      vec![("key", KEY)],
      "key-save",
      "The new key has taken the place of the old one, but it could not be tried. This account is no longer there.",
    ),
    (
      key_of(OLLAMA),
      vec![("key", KEY)],
      "key-save",
      "The key is saved, but it could not be tried. This account is no longer there.",
    ),
    (
      edit("OpenRouter"),
      vec![],
      "api-save",
      "This account is no longer there.",
    ),
  ];
  for (dialog, typed, button, says) in dialogs {
    let stage = refuses();
    let mut screen = opens(&stage, dialog);
    for (field, text) in typed {
      types(&mut screen, field, text);
    }
    presses(&mut screen, button);
    screen.awaits(says);
  }
}

#[test]
fn accounts_an_api_needs_a_model_and_begins_with_that_of_its_first() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("OpenRouter"));
  assert_eq!(screen.value("account-model"), "anthropic/claude-sonnet-5.6");
  assert!(screen.shows("optional"));
  types(&mut screen, "account-name", "Team");
  types(&mut screen, "account-model", " ");
  presses(&mut screen, "account-add");
  assert!(screen.shows("The model is missing."));
  assert_eq!(added(&stage).len(), 0);

  types(&mut screen, "account-model", "openai/gpt-6.3");
  presses(&mut screen, "account-add");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  let account = newest(&stage);
  assert_eq!((account.key, account.model.as_deref()), (None, Some("openai/gpt-6.3")));
  assert!(names(&stage).contains(&"OpenRouter, Team".to_owned()));
}

#[test]
fn accounts_a_key_that_is_missing_is_said_at_the_key() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-name", "Freelance");
  presses(&mut screen, "account-add");
  assert!(screen.shows("The key is missing."));
  assert_eq!(added(&stage).len(), 0);

  new_ones_are(&stage, FailureKind::KeyRefused, "OpenRouter does not accept the key.");
  chooses(&mut screen, "add-to-OpenRouter");
  presses(&mut screen, "account-add");
  screen.awaits("OpenRouter needs a key.");
}

#[test]
fn accounts_another_api_is_added_once_it_answers() {
  let stage = drawn_without_ollama();
  let before = names(&stage);
  new_ones_are(&stage, FailureKind::Other, NO_ANSWER);
  let mut screen = opens(&stage, Dialog::AddApi);
  has_an_api_filled_in(&mut screen);
  presses(&mut screen, "account-sees");
  presses(&mut screen, "account-add");
  screen.awaits(NO_ANSWER);
  screen.settle();
  assert!(!screen.is_there("account-refused"));
  assert_eq!(names(&stage), before);

  stage.obeys();
  screen.key("Enter");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  screen.settle();
  let account = newest(&stage);
  assert_eq!(account.name, "Main");
  assert_eq!(account.model.as_deref(), Some("qwen3-coder:30b"));
  assert_eq!(account.key, None);
  assert_eq!(
    account.agent,
    AgentKind::Api {
      name: "Ollama in the studio".to_owned(),
      address: STUDIO.parse().unwrap(),
      images: true,
    }
  );
}

const WRONG_ADDRESSES: [(&str, &str); 8] = [
  ("  ", "The address is missing."),
  ("192.168.1.20", "The address has to begin with https:// or http://."),
  (
    "localhost:11434/v1",
    "The address has to begin with https:// or http://.",
  ),
  (
    "ftp://openrouter.ai",
    "The address has to begin with https:// or http://.",
  ),
  ("https://", "There is a mistake in this address."),
  (
    "https://kim:secret@openrouter.ai",
    "The address has a name or a password in it.",
  ),
  (
    "https://openrouter.ai/api/v1?key=1",
    "only up to what comes before /chat/completions.",
  ),
  (
    "https://openrouter.ai/api/v1#models",
    "only up to what comes before /chat/completions.",
  ),
];

#[test]
fn accounts_an_address_is_looked_at_before_anything_is_asked() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, Dialog::AddApi);
  types(&mut screen, "account-name", "Together");
  for (address, says) in WRONG_ADDRESSES {
    types(&mut screen, "account-address", address);
    presses(&mut screen, "account-add");
    assert!(screen.shows(says), "{address}");
  }
  let mut screen = opens(&stage, edit("OpenRouter"));
  for (address, says) in WRONG_ADDRESSES {
    types(&mut screen, "api-address", address);
    assert!(!screen.shows("another site"), "{address}");
    presses(&mut screen, "api-save");
    assert!(screen.shows(says), "{address}");
    assert_eq!(screen.text("api-save"), "Save");
  }
  assert_eq!(changes(&stage), [Json::Null; 0]);
}

#[test]
fn accounts_an_address_is_kept_without_the_end_of_one_question() {
  let address_of = |stage: &Stage, api: &str| {
    stage.world(|world| {
      let mut kinds = world.settings.accounts.iter().map(|account| &account.agent);
      match kinds.find(|kind| kind.name() == api) {
        Some(AgentKind::Api { address, .. }) => address.to_string(),
        _ => panic!("there is no API {api}"),
      }
    })
  };
  for (typed, kept) in [
    (
      "https://openrouter.ai/api/v1/chat/completions",
      "https://openrouter.ai/api/v1",
    ),
    (
      "https://openrouter.ai/api/v1/chat/completions/",
      "https://openrouter.ai/api/v1",
    ),
    ("https://openrouter.ai/api/v1/models", "https://openrouter.ai/api/v1"),
    (" https://openrouter.ai/api/v1// ", "https://openrouter.ai/api/v1"),
    ("https://openrouter.ai/", "https://openrouter.ai"),
    ("http://models", "http://models"),
    ("http://chat/completions", "http://chat/completions"),
  ] {
    let stage = Stage::drawn();
    let mut screen = opens(&stage, Dialog::AddApi);
    types(&mut screen, "account-name", "Together");
    types(&mut screen, "account-address", typed);
    types(&mut screen, "account-model", "qwen3-coder:30b");
    let held = stage.holds(is_of_a_new_one);
    presses(&mut screen, "account-add");
    assert_eq!(screen.value("account-address"), kept, "{typed}");
    held.go();
    screen.until("the dialog has closed", |screen| !is_open(screen));
    assert_eq!(address_of(&stage, "Together").trim_end_matches('/'), kept);

    asks_for(&mut screen, edit("Together"));
    assert_eq!(screen.value("api-address"), kept, "{typed}");
    types(&mut screen, "api-address", typed);
    let held = stage.holds(|ask| matches!(ask, Ask::Change(Change::Api { .. })));
    presses(&mut screen, "api-save");
    assert_eq!(screen.value("api-address"), kept, "{typed}");
    held.go();
    screen.until("the dialog has closed", |screen| !is_open(screen));
    assert_eq!(address_of(&stage, "Together").trim_end_matches('/'), kept);
  }
}

#[test]
fn accounts_another_site_loses_its_keys_once_it_is_saved() {
  let new = "https://eu.openrouter.ai/api/v1";
  let without = |account: &str| {
    sent(&Change::AccountKey {
      account: account.to_owned(),
      key: None,
    })
  };
  let changed = Change::Api {
    name: "OpenRouter".to_owned(),
    address: new.parse().unwrap(),
    images: true,
  };
  let second = |stage: &Stage| {
    stage.change(|world| {
      let mut team = world.settings.account(OPENROUTER).unwrap().clone();
      team.id = "openrouter-team".to_owned();
      team.name = "Team".to_owned();
      world.settings.accounts.push(team);
    });
  };

  let stage = Stage::drawn();
  let mut screen = opens(&stage, edit("OpenRouter"));
  assert_eq!(screen.value("api-address"), "https://openrouter.ai/api/v1");
  types(&mut screen, "api-address", "https://openrouter.ai/api/v2");
  assert!(!screen.shows("another site"));
  types(&mut screen, "api-address", new);
  assert!(screen.shows("This is another site, so the key is removed. Add it again in the list."));
  second(&stage);
  screen.awaits("This is another site, so the keys are removed. Add them again in the list.");
  assert_eq!(changes(&stage), [Json::Null; 0]);

  presses(&mut screen, "api-sees");
  screen.click("api-address");
  screen.key("Enter");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert_eq!(
    changes(&stage),
    [without(OPENROUTER), without("openrouter-team"), sent(&changed)]
  );
  let (key, agent) = stage.world(|world| {
    let account = world.settings.account(OPENROUTER).unwrap();
    (account.key.clone(), account.agent.clone())
  });
  assert_eq!(key, None);
  assert!(matches!(agent, AgentKind::Api { address, images: true, .. } if address.as_str() == new));
}

#[test]
fn accounts_an_address_is_saved_whole_also_without_its_dialog() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, edit("OpenRouter"));
  types(&mut screen, "api-address", "https://eu.openrouter.ai/api/v1");
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Change(Change::AccountKey { .. })));
  screen.click("api-save");
  screen.until("the key is removed", |_| changes(&stage).len() == 1);
  screen.key("Esc");
  assert!(!is_open(&screen));
  held.go();
  screen.until("the address is saved", |_| changes(&stage).len() == 2);
}

#[test]
fn accounts_an_address_without_keys_says_nothing_of_them() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, edit("Ollama in the studio"));
  types(&mut screen, "api-address", "http://192.168.1.21:11434/v1");
  screen.settle();
  assert!(!screen.shows("another site"));
  presses(&mut screen, "api-save");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert_eq!(changes(&stage).len(), 1);

  let mut screen = opens(&stage, edit("OpenRouter"));
  types(&mut screen, "api-address", "https://openrouter.ai/api/v2");
  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::Api { .. })), why);
  presses(&mut screen, "api-save");
  screen.awaits(why);
  assert!(is_open(&screen));
  screen.click("api-address");
  screen.write("3");
  assert!(!screen.shows(why));
  let key = stage.world(|world| world.settings.account(OPENROUTER).unwrap().key.clone());
  assert!(key.is_some(), "the same site keeps it");
}

#[test]
fn accounts_first_key_of_deepseek_makes_its_first_one() {
  let stage = Stage::new();
  let mut screen = opens(&stage, Dialog::DeepSeekKey);
  assert!(screen.shows("Add key"));
  assert!(screen.shows("Key for DeepSeek"));
  presses(&mut screen, "key-save");
  assert!(screen.shows("The key is missing."));
  new_ones_are(&stage, FailureKind::KeyRefused, "DeepSeek does not accept the key.");
  types(&mut screen, "key", KEY);
  screen.key("Enter");
  screen.awaits("DeepSeek doesn’t accept this key. Is all of it there?");
  screen.settle();
  assert_eq!(names(&stage), ["Claude Code, Main", "Codex, Main"]);
  assert_eq!(screen.value("key"), KEY);

  stage.obeys();
  presses(&mut screen, "key-save");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert_eq!(names(&stage), ["Claude Code, Main", "Codex, Main", "DeepSeek, Main"]);
}

#[test]
fn accounts_a_key_that_is_refused_has_taken_the_place_of_the_old_one() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, key_of(TEAM));
  assert!(screen.shows("New key for DeepSeek, Team"));
  assert_eq!(screen.text("key-save"), "Replace key");
  presses(&mut screen, "key-save");
  assert!(screen.shows("The key is missing."));
  assert_eq!(changes(&stage), [Json::Null; 0]);

  standing_of(
    &stage,
    TEAM,
    FailureKind::KeyRefused,
    "DeepSeek does not accept the key.",
  );
  types(&mut screen, "key", KEY);
  let before = stage.world(|world| world.settings.account(TEAM).unwrap().key.clone());
  presses(&mut screen, "key-save");
  screen.awaits("DeepSeek doesn’t accept this key, and the old one is gone. Is all of it there?");
  assert_eq!(
    changes(&stage),
    [sent(&Change::AccountKey {
      account: TEAM.to_owned(),
      key: Some(Typed::new(KEY.to_owned())),
    })]
  );
  assert_ne!(
    stage.world(|world| world.settings.account(TEAM).unwrap().key.clone()),
    before
  );
  assert_eq!(screen.value("key"), KEY);

  stage.obeys();
  standing_of(&stage, TEAM, FailureKind::Other, "DeepSeek cannot be reached.");
  presses(&mut screen, "key-save");
  screen.awaits("could not be tried");
  assert_eq!(
    screen.text("key-refused"),
    "The new key has taken the place of the old one, but it could not be tried. DeepSeek cannot be reached."
  );

  stage.obeys();
  stage.refuses(
    |ask| matches!(ask, Ask::Change(Change::AccountKey { .. })),
    "Keys can be neither saved nor removed now.",
  );
  presses(&mut screen, "key-save");
  screen.until("the old one is still there", |screen| {
    screen.is_there("key-refused") && screen.text("key-refused") == "Keys can be neither saved nor removed now."
  });

  stage.obeys();
  presses(&mut screen, "key-save");
  screen.until("the dialog has closed", |screen| !is_open(screen));
}

#[test]
fn accounts_the_next_key_takes_the_place_of_one_that_is_refused() {
  const NEXT: &str = "sk-another-one-of-these";
  let refused = FailureKind::KeyRefused;
  for (dialog, key, button) in [
    (add_to("DeepSeek"), "account-key", "account-add"),
    (add_to("OpenRouter"), "account-key", "account-add"),
    (key_of(OLLAMA), "key", "key-save"),
    (key_of(TEAM), "key", "key-save"),
  ] {
    let stage = Stage::drawn();
    new_ones_are(&stage, refused.clone(), "It is refused.");
    let mut screen = opens(&stage, dialog);
    if key == "account-key" {
      types(&mut screen, "account-name", "Freelance");
    }
    for account in [OLLAMA, TEAM] {
      standing_of(&stage, account, refused.clone(), "It is refused.");
    }
    types(&mut screen, key, "sk-only-half-of-");
    screen.key("Enter");
    screen.awaits("accept this key");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(key));
    screen.picture(&format!("{key}-refused"));
    screen.paste(ClipboardContent::text(KEY));
    assert_eq!(screen.value(key), KEY);
    assert!(!screen.shows("accept this key"));

    screen.wait(DOUBLE);
    screen.click(button);
    screen.awaits("accept this key");
    screen.settle();
    screen.write(NEXT);
    assert_eq!(screen.value(key), NEXT);
  }
}

#[test]
fn accounts_a_first_key_of_one_that_is_there_replaces_nothing() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, key_of(OLLAMA));
  assert!(screen.shows("Key for Ollama in the studio, Main"));
  assert!(!screen.shows("New key"));
  assert_eq!(screen.text("key-save"), "Add key");
  types(&mut screen, "key", KEY);
  standing_of(&stage, OLLAMA, FailureKind::Other, NO_ANSWER);
  presses(&mut screen, "key-save");
  screen.awaits_id("key-refused");
  assert!(
    screen
      .text("key-refused")
      .starts_with("The key is saved, but it could not be tried. ")
  );
  screen.settle();
  assert!(screen.shows("Key for Ollama in the studio, Main") && !screen.shows("New key"));

  stage.obeys();
  standing_of(&stage, OLLAMA, FailureKind::KeyRefused, "It is refused.");
  presses(&mut screen, "key-save");
  screen.awaits("Ollama in the studio doesn’t accept this key. Is all of it there?");
}

#[test]
fn accounts_key_of_one_that_is_gone_is_refused() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, key_of("nobody"));
  types(&mut screen, "key", KEY);
  presses(&mut screen, "key-save");
  screen.awaits("This account is no longer there.");

  let mut screen = opens(&stage, key_of(DEEPSEEK));
  stage.change(|world| world.settings.accounts.retain(|account| account.id != DEEPSEEK));
  screen.settle();
  assert!(screen.shows("New key for DeepSeek, Main"));
  types(&mut screen, "key", KEY);
  presses(&mut screen, "key-save");
  screen.awaits("This account is no longer there.");
}

#[test]
fn accounts_a_sign_in_of_one_that_is_there_needs_no_dialog() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  let to = SignInTo::Account(NORTHWIND.to_owned());
  screen.desk.known.sign_in(to.clone());
  screen.settle();
  assert_eq!(stage.shown(), [SIGN_IN_PAGE]);
  assert!(!is_open(&screen));
  stage.signs_in(&to);
}

#[test]
fn accounts_a_key_is_nowhere_to_be_read() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, add_to("DeepSeek"));
  types(&mut screen, "account-name", "Freelance");
  screen.click("account-key");
  screen.paste(ClipboardContent::text(KEY));
  assert_eq!(screen.value("account-key"), KEY);
  screen.paste(ClipboardContent::text("another text"));
  screen.key("Ctrl+Z");
  assert_eq!(screen.value("account-key"), KEY);
  for keys in ["Ctrl+C", "Ctrl+X"] {
    screen.key("Ctrl+A");
    screen.key(keys);
    assert_eq!(screen.copied().as_deref(), Some("another text"), "{keys}");
  }
  assert_ne!(screen.label("account-key"), KEY);
  presses(&mut screen, "account-add");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert!(!stage.asked(|ask| Some(format!("{ask:?}"))).concat().contains(KEY));

  asks_for(&mut screen, add_to("DeepSeek"));
  assert_eq!(screen.value("account-key"), "");
}

#[test]
fn accounts_nothing_can_be_changed_while_it_is_tried() {
  let stage = drawn_without_ollama();
  let mut screen = opens(&stage, Dialog::AddApi);
  has_an_api_filled_in(&mut screen);
  types(&mut screen, "account-key", KEY);
  let held = stage.holds(is_of_a_new_one);
  presses(&mut screen, "account-add");
  for (id, value) in [
    ("account-name", "Ollama in the studio"),
    ("account-address", STUDIO),
    ("account-key", KEY),
    ("account-model", "qwen3-coder:30b"),
  ] {
    screen.click(id);
    screen.write("x");
    screen.key("Backspace");
    assert_eq!(screen.value(id), value, "{id}");
  }
  presses(&mut screen, "account-agent");
  assert!(!screen.is_there("add-another-api"));
  presses(&mut screen, "account-sees");
  assert_eq!(screen.said("account-sees", "a11y_checked").as_deref(), Some("false"));
  held.go();
  screen.until("the dialog has closed", |screen| !is_open(screen));

  let mut screen = opens(&stage, edit("OpenRouter"));
  let held = stage.holds(|ask| matches!(ask, Ask::Change(Change::Api { .. })));
  presses(&mut screen, "api-save");
  screen.click("api-address");
  screen.write("x");
  assert_eq!(screen.value("api-address"), "https://openrouter.ai/api/v1");
  held.go();
  screen.until("the dialog has closed", |screen| !is_open(screen));
}

#[test]
fn accounts_nothing_is_asked_of_a_runner_that_is_not_there() {
  let stage = Stage::drawn();
  for (dialog, field, button) in [
    (add_to("DeepSeek"), "account-key", "account-add"),
    (key_of(TEAM), "key", "key-save"),
    (edit("OpenRouter"), "api-address", "api-save"),
  ] {
    let mut screen = opens(&stage, dialog);
    stage.reach(Reach::Fails("It is not there.".to_owned()));
    stage.crash();
    screen.until("the runner is away", |screen| screen.desk.known.is_away());
    screen.settle();
    stage.forget_asked();
    screen.click(field);
    screen.key("Enter");
    screen.click(button);
    screen.settle();
    assert!(!screen.shows("is missing"), "{button}");
    assert_eq!(changes(&stage), [Json::Null; 0], "{button}");
    screen.key("Esc");
    screen.settle();
    assert!(!is_open(&screen), "{button}");
    stage.reach(Reach::Works);
  }
}

#[test]
fn accounts_can_be_added_with_the_keyboard_alone() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, Dialog::AddAccount { agent: None });
  assert_eq!(screen.focus().as_deref(), Some("account-agent"));
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("add-another-api"), "{:?}", screen.focus());
  screen.key("End");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.text("account-agent-label"), "Another API");
  assert_eq!(screen.focus().as_deref(), Some("account-agent"));
  let mut order = Vec::new();
  for _ in 0..8 {
    screen.key("Tab");
    order.extend(screen.focus());
  }
  assert_eq!(
    order,
    [
      "account-name",
      "account-address",
      "account-key",
      "account-model",
      "account-sees",
      "account-cancel",
      "account-add",
      "dialog-close",
    ]
  );
}

#[test]
fn accounts_dialogs_hold_long_and_strange_names() {
  let long = "Buchhaltung und Verwaltung ".repeat(8);
  let strange = "حساب العميل \u{202e}الرئيسي".to_owned();
  let address: String = format!("https://example.com/{}", "deep/".repeat(46));
  for name in [long, "W".repeat(200), strange] {
    let stage = Stage::drawn();
    stage.change(|world| {
      for account in &mut world.settings.accounts {
        if let AgentKind::Api {
          name: own, address: at, ..
        } = &mut account.agent
          && own == "OpenRouter"
        {
          (*own, *at) = (name.clone(), address.parse().unwrap());
          account.name.clone_from(&name);
        }
      }
    });
    let refusal = format!("{name} cannot be reached at {address}: it does not answer.");
    new_ones_are(&stage, FailureKind::Other, &refusal);
    standing_of(&stage, OPENROUTER, FailureKind::KeyRefused, &refusal);
    for size in [(900, 600), (720, 480)] {
      let checks = |screen: &mut Screen, root: &str, button: &str| {
        screen.settle();
        assert_eq!(screen.sticks_out_of(root), [""; 0], "{root}, {name}, {size:?}");
        assert!(screen.in_view(button), "{button}, {name}, {size:?}");
      };
      let mut screen = opens(&stage, add_to(&name));
      screen.resize(size.0, size.1);
      types(&mut screen, "account-name", &name);
      presses(&mut screen, "account-add");
      checks(&mut screen, "add-account", "account-add");
      presses(&mut screen, "account-add");
      types(&mut screen, "account-name", "Team");
      presses(&mut screen, "account-add");
      screen.awaits_id("account-refused");
      checks(&mut screen, "add-account", "account-add");
      presses(&mut screen, "account-agent");
      assert!(screen.in_view("add-to-Claude Code"));

      let mut screen = opens(&stage, key_of(OPENROUTER));
      screen.resize(size.0, size.1);
      types(&mut screen, "key", KEY);
      presses(&mut screen, "key-save");
      screen.awaits("the old one is gone");
      checks(&mut screen, "key-of", "key-save");

      let mut screen = opens(&stage, edit(&name));
      screen.resize(size.0, size.1);
      types(&mut screen, "api-address", "https://example.org");
      checks(&mut screen, "edit-api", "api-save");
    }
  }
}

#[test]
fn accounts_a_letter_renders_no_dialog() {
  let stage = Stage::drawn();
  let mut screen = opens(&stage, Dialog::AddApi);
  let fields = ["account-name", "account-address", "account-key", "account-model"];
  for id in fields {
    screen.click(id);
    screen.write("h");
    let rendered = screen.renders(|screen| screen.write("t"));
    assert!(!rendered.contains_key("AddApi"), "{id}: {rendered:?}");
  }
  let mut screen = opens(&stage, edit("OpenRouter"));
  screen.click("api-address");
  screen.write("/");
  let rendered = screen.renders(|screen| screen.write("t"));
  assert!(!rendered.contains_key("EditApi"), "{rendered:?}");
}

#[test]
fn accounts_dialogs_open_over_a_chat() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  asks_for(&mut screen, key_of(TEAM));
  types(&mut screen, "key", KEY);
  screen.key("Enter");
  screen.until("the dialog has closed", |screen| !is_open(screen));
  assert_eq!(changes(&stage).len(), 1);
}

pub fn drawn(stage: &Stage, dialog: Dialog) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::Agents));
  asks_for(&mut screen, dialog);
  screen
}

#[test]
fn accounts_choose_an_agent_from_a_menu_as_wide_as_its_field() {
  let stage = Stage::drawn();
  let mut screen = drawn(&stage, add_to("DeepSeek"));
  presses(&mut screen, "account-agent");
  let bounds = ["account-agent", "account-agents"].map(|id| screen.bounds(id));
  assert_eq!(bounds.map(|bounds| bounds.width), [512.0; 2]);
  assert_eq!(bounds[1].y - bounds[0].y - bounds[0].height, 8.0);
}
