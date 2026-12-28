use lurq::app::events::ClipboardContent;
use simpleharness::place::{Page, Place};
use simpleharness_link::approval::{Approval, Need, Offer};
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::commands::Whose;
use simpleharness_link::messages::Ask;
use simpleharness_link::scripts::{Program, Script, ScriptAsks, Secret, Since, ToRun, Want};
use simpleharness_link::settings::{Change, KeptSecret};
use simpleharness_link::turn::ToolCall;

use crate::support::conversation::who;
use crate::support::scene::{CSV, FERRY_TIMES, PHOTO_SORTER};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const VALUE: &str = "made-up/Value.4711";

fn kept(id: &str, name: &str, purpose: &str, project: Option<&str>, used: Option<u64>) -> KeptSecret {
  KeptSecret {
    id: id.to_owned(),
    key: format!("secret/{id}"),
    name: name.to_owned(),
    purpose: purpose.to_owned(),
    project: project.map(str::to_owned),
    used,
  }
}

fn stage() -> Stage {
  let stage = Stage::drawn();
  let now = Screen::on(&stage).desk.clock.now();
  stage.change(|world| {
    world.settings.secrets = vec![
      kept(
        "a",
        "GITHUB_TOKEN",
        "publishes releases",
        Some(FERRY_TIMES),
        Some(now - 5 * 60_000),
      ),
      kept("b", "FERRY_API_KEY", "timetables of the harbours", None, None),
      kept("c", "PHOTO_KEY", "", Some(PHOTO_SORTER), None),
    ];
  });
  stage
}

fn page(stage: &Stage, page: Page) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(page));
  screen.settle();
  screen
}

fn changes(stage: &Stage) -> Vec<Change> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => Some(change.clone()),
    _ => None,
  })
}

/// Without its symbols, which are letters of a font.
fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |letter: &char| ('\u{e000}'..='\u{f8ff}').contains(letter);
  let text: String = screen.text(id).chars().filter(|letter| !is_symbol(letter)).collect();
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn types(screen: &mut Screen, id: &str, text: &str) {
  screen.click(id);
  screen.write(text);
  screen.settle();
}

#[test]
fn secrets_of_a_project_and_of_every_project_stand_on_their_pages() {
  let stage = stage();
  let mut screen = page(&stage, Page::Project(FERRY_TIMES.to_owned()));
  screen.picture("secrets-of-a-project");
  assert_eq!(
    says(&screen, "secret-a"),
    "GITHUB_TOKEN · publishes releases used 5 min ago"
  );
  assert_eq!(
    says(&screen, "secret-b"),
    "FERRY_API_KEY · timetables of the harbours, in every project never used"
  );
  assert!(!screen.is_there("secret-c"));
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert!(!screen.is_there("secret-a"));
  assert_eq!(
    says(&screen, "secret-b"),
    "FERRY_API_KEY · timetables of the harbours never used"
  );
  stage.change(|world| world.settings.secrets.clear());
  screen.settle();
  assert!(says(&screen, "secrets").starts_with("No secrets yet."));
}

#[test]
fn secrets_are_added_with_a_value_that_nobody_sees_again() {
  let stage = stage();
  let mut screen = page(&stage, Page::Project(FERRY_TIMES.to_owned()));
  screen.click("add-secret");
  screen.settle();
  types(&mut screen, "secret-name", "NPM_TOKEN");
  types(&mut screen, "secret-value", "short");
  types(&mut screen, "secret-purpose", "publishes packages");
  screen.picture("add-secret");
  screen.click("secret-save");
  screen.until("the runner has refused it", |screen| {
    screen.text("secret-form").contains("6 characters at least")
  });
  screen.click("secret-value");
  screen.key("Ctrl+A");
  screen.write(VALUE);
  screen.settle();
  assert!(!screen.text("secret-form").contains("6 characters at least"));
  screen.click("secret-save");
  screen.until("it is saved", |screen| !screen.is_there("secret-form"));
  let Some(Change::AddSecret(new)) = changes(&stage).pop() else {
    panic!("nothing was added")
  };
  assert_eq!((&*new.name, new.value.reveal()), ("NPM_TOKEN", VALUE));
  assert_eq!(new.purpose, "publishes packages");
  assert_eq!(new.project.as_deref(), Some(FERRY_TIMES));
  let own = stage.world(|world| world.settings.secrets.last().unwrap().id.clone());
  screen.settle();
  assert!(says(&screen, &format!("secret-{own}")).starts_with("NPM_TOKEN · publishes packages"));

  // The same name for every project is another secret.
  screen.click("add-secret");
  screen.settle();
  assert!(!screen.text("secret-form").contains(VALUE));
  types(&mut screen, "secret-name", "NPM_TOKEN");
  types(&mut screen, "secret-value", VALUE);
  screen.click("secret-save");
  screen.until("the name is taken here", |screen| {
    screen.text("secret-form").contains("in the same place already")
  });
  screen.click("secret-where-segment-2");
  screen.settle();
  screen.click("secret-save");
  screen.until("it is saved", |screen| !screen.is_there("secret-form"));
  let Some(Change::AddSecret(new)) = changes(&stage).pop() else {
    panic!("nothing was added")
  };
  assert_eq!(new.project, None);
}

#[test]
fn secrets_of_several_lines_keep_them_when_they_are_pasted() {
  let stage = stage();
  let mut screen = page(&stage, Page::General);
  screen.click("add-secret");
  screen.settle();
  assert!(!screen.is_there("secret-where"));
  types(&mut screen, "secret-name", "KEY");
  screen.click("secret-value");
  let key = "-----BEGIN KEY-----\nfirst-line\nsecond\n-----END KEY-----";
  screen.paste(ClipboardContent::text(key));
  screen.settle();
  screen.key("Enter");
  screen.until("it is saved", |screen| !screen.is_there("secret-form"));
  let Some(Change::AddSecret(new)) = changes(&stage).pop() else {
    panic!("nothing was added")
  };
  assert_eq!((new.value.reveal(), new.project), (key, None));
}

#[test]
fn secrets_are_replaced_and_removed_from_their_menu() {
  let stage = stage();
  let mut screen = page(&stage, Page::Project(FERRY_TIMES.to_owned()));
  let picks = |screen: &mut Screen, line: &str| {
    screen.click("options-secret-a");
    screen.settle();
    screen.click(line);
    screen.settle();
  };
  picks(&mut screen, "replace-secret-a");
  assert!(screen.text("secret-form").contains("GITHUB_TOKEN"));
  assert!(!screen.is_there("secret-name") && !screen.is_there("secret-purpose"));
  types(&mut screen, "secret-value", VALUE);
  screen.click("secret-save");
  screen.until("it is saved", |screen| !screen.is_there("secret-form"));
  let Some(Change::ReplaceSecret { secret, value }) = changes(&stage).pop() else {
    panic!("nothing was replaced")
  };
  assert_eq!((&*secret, value.reveal()), ("a", VALUE));

  picks(&mut screen, "remove-secret-a");
  screen.picture("remove-secret");
  assert!(screen.text("remove-secret").contains("nobody can bring it back"));
  screen.click("cancel");
  screen.settle();
  assert!(screen.is_there("secret-a"));
  picks(&mut screen, "remove-secret-a");
  screen.click("remove");
  screen.until("it is gone", |screen| !screen.is_there("secret-a"));
  assert!(matches!(changes(&stage).pop(), Some(Change::RemoveSecret(id)) if id == "a"));
}

#[test]
fn secrets_go_with_their_project_and_the_question_says_so() {
  let stage = stage();
  let mut screen = page(&stage, Page::Project(FERRY_TIMES.to_owned()));
  screen.click("remove-from-list");
  screen.settle();
  assert!(screen.text("secrets-go").starts_with("Its secret goes too"));
  screen.click("cancel");
  stage.change(|world| world.settings.secrets.clear());
  screen.settle();
  screen.click("remove-from-list");
  screen.settle();
  assert!(!screen.is_there("secrets-go"));
}

#[test]
fn secrets_are_named_in_the_question_about_their_command() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let command = "gh release create v1.4.0 --generate-notes";
  let names = |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
  for (secrets, says_so) in [
    (names(&["GITHUB_TOKEN"]), "with the secret GITHUB_TOKEN"),
    (
      names(&["GITHUB_TOKEN", "NPM_TOKEN"]),
      "with the secrets GITHUB_TOKEN, NPM_TOKEN",
    ),
  ] {
    let approval = Approval {
      call: ToolCall {
        id: "call".to_owned(),
        tool: "run_command".to_owned(),
        arguments: serde_json::json!({"command": command, "secrets": secrets}),
      },
      needs: vec![Need::Command {
        command: command.to_owned(),
        shell: "PowerShell".to_owned(),
        folder: FERRY_TIMES.to_owned(),
        is_own_folder: true,
        background: false,
        secrets: secrets.clone(),
      }],
      changes: Vec::new(),
      offers: vec![Offer::Secrets(secrets)],
    };
    let question = stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::Approval(approval)));
    screen.settle();
    let body = says(&screen, "approval-body");
    assert!(body.contains(command) && body.ends_with(says_so), "{body}");
    screen.picture("approval-with-a-secret");
    stage.chat(CSV, |chat| chat.answered(question, Reply::Dropped));
    screen.settle();
  }
}

fn wanted(stage: &Stage) -> u64 {
  let mut by = who("/release");
  by.script = Some(Script {
    run: 10,
    name: "release".into(),
    whose: Whose::Project,
  });
  let secret = Secret {
    name: "NPM_TOKEN".into(),
    purpose: "publishes packages".into(),
  };
  stage.chat(CSV, |chat| {
    chat.asks(by, Question::OfScript(ScriptAsks::Secret(secret)))
  })
}

fn answers(stage: &Stage) -> Vec<(u64, Reply)> {
  stage.asked(|ask| match ask {
    Ask::Answer { question, reply, .. } => Some((*question, reply.clone())),
    _ => None,
  })
}

#[test]
fn secrets_that_a_command_waits_for_are_asked_for_at_once() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let question = wanted(&stage);
  screen.until("the dialog", |screen| screen.is_there("secret-form"));
  screen.settle();
  screen.picture("secret-wanted");
  assert!(screen.text("secret-form").contains("/release needs this secret"));
  assert_eq!(screen.focus().as_deref(), Some("secret-value"));
  screen.write(VALUE);
  screen.settle();
  screen.key("Enter");
  screen.until("it is saved", |screen| !screen.is_there("secret-form"));
  let Some(Change::AddSecret(new)) = changes(&stage).pop() else {
    panic!("nothing was added")
  };
  assert_eq!((&*new.name, &*new.purpose), ("NPM_TOKEN", "publishes packages"));
  assert_eq!(new.project.as_deref(), Some(FERRY_TIMES));
  screen.settle();
  assert!(answers(&stage).is_empty(), "the runner sees it in the settings");
  stage.chat(CSV, |chat| chat.answered(question, Reply::Dropped));
  screen.settle();

  stage.change(|world| world.settings.secrets.clear());
  let question = wanted(&stage);
  screen.until("the dialog", |screen| screen.is_there("secret-form"));
  screen.settle();
  screen.click("secret-cancel");
  screen.until("the no", |_| !answers(&stage).is_empty());
  assert_eq!(answers(&stage), [(question, Reply::Dropped)]);
}

#[test]
fn secrets_are_named_before_a_command_runs_for_the_first_time() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let secret = |name: &str, purpose: &str| Secret {
    name: name.into(),
    purpose: purpose.into(),
  };
  let mut by = who("/release");
  by.script = Some(Script {
    run: 10,
    name: "release".into(),
    whose: Whose::Project,
  });
  let both = vec![
    secret("GITHUB_TOKEN", "publishes releases"),
    secret("NPM_TOKEN", "publishes packages"),
  ];
  let first = ToRun {
    file: "release.js".into(),
    wants: vec![
      Want::Run(Program {
        command: "gh release".into(),
        only: None,
      }),
      Want::Secrets(both),
    ],
    trusted_folders: 0,
    since: None,
    code: Vec::new(),
  };
  let question = stage.chat(CSV, |chat| chat.asks(by.clone(), Question::ToRun(first.clone())));
  screen.settle();
  screen.picture("first-run-with-secrets");
  let warning = says(&screen, "approval-warning");
  assert!(
    warning.contains("Use your secrets GITHUB_TOKEN, NPM_TOKEN"),
    "{warning}"
  );
  let body = says(&screen, "approval-body");
  assert!(body.contains("NPM_TOKEN It says: publishes packages"), "{body}");
  stage.chat(CSV, |chat| chat.answered(question, Reply::Dropped));

  let changed = ToRun {
    since: Some(Since {
      new: vec![Want::Secrets(vec![secret("NPM_TOKEN", "publishes packages")])],
      gone: Vec::new(),
    }),
    ..first
  };
  stage.chat(CSV, |chat| chat.asks(by, Question::ToRun(changed)));
  screen.settle();
  let warning = says(&screen, "approval-warning");
  assert!(warning.contains("New, use your secrets NPM_TOKEN"), "{warning}");
  assert!(warning.contains("Use your secrets GITHUB_TOKEN"), "{warning}");
}
