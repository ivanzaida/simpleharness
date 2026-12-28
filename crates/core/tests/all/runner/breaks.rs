//! Whoever sits at the computer must see no box, also not when a test fails. So nothing breaks here before the runner has
//! made sure that Windows shows none.

#[cfg(windows)]
use std::fs;
use std::path::Path;
use std::sync::Arc;

use futures_util::future::BoxFuture;
#[cfg(windows)]
use serde_json::json;
use simpleharness_core::agent::{Agent, Browser};
use simpleharness_core::browser;
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::work::Means;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::ChatId;
#[cfg(windows)]
use simpleharness_link::chat::What;
use simpleharness_link::told::Told;
use simpleharness_link::turn::Ended;
#[cfg(windows)]
use simpleharness_link::turn::Step;

use super::project;
use super::screen::{Screen, say, soon};
use super::stage::Stage;
use crate::support::model::{Model, Say};

const WITHOUT_ITS_LIBRARY: usize = 1;
const CRASHES: usize = 2;
const NO_BROWSER: &str = "browser.exe";

pub fn means(version: usize, folder: &Path) -> Option<Means> {
  if ![WITHOUT_ITS_LIBRARY, CRASHES].contains(&version) {
    return None;
  }
  // Otherwise it has what whoever runs the tests has set.
  #[cfg(windows)]
  SetErrorMode(0);
  let mut means = super::means(Arc::new(Breaking {
    crashes: version == CRASHES,
  }));
  means.browser = browser::Options {
    program: Some(folder.with_file_name(NO_BROWSER)),
    ..means.browser
  };
  Some(means)
}

struct Breaking {
  crashes: bool,
}

impl Agents for Breaking {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    if !shows_no_box() {
      let why = Told::said("Windows would show a box");
      return Box::pin(async { Err(SettingsError::Refused(why)) });
    }
    if self.crashes {
      std::process::abort();
    }
    OfSettings.agent(settings, account, browser)
  }
}

/// macOS shows one only for an app with windows of its own.
#[cfg(not(windows))]
fn shows_no_box() -> bool {
  true
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
  safe fn GetErrorMode() -> u32;
  safe fn SetErrorMode(mode: u32) -> u32;
}

#[cfg(windows)]
fn shows_no_box() -> bool {
  const SEM_FAILCRITICALERRORS: u32 = 1;
  const SEM_NOGPFAULTERRORBOX: u32 = 2;
  let both = SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX;
  GetErrorMode() & both == both
}

async fn up(stage: &Stage, version: usize, model: &Model) -> (Screen, ChatId, String) {
  let mut screen = Screen::following(&stage.local(version)).await;
  let account = screen.add_account("Main", &model.url).await;
  let folder = project(stage.folder().parent().unwrap());
  let project = screen.add_project(&folder).await;
  let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
  screen.open(chat).await;
  (screen, chat, account)
}

#[cfg(windows)]
#[tokio::test]
async fn runner_shows_no_box_for_programs_that_are_none() {
  let calls = [
    Say::call("web_fetch", json!({"url": "http://127.0.0.1:1/"})),
    Say::call(
      "run_command",
      json!({"command": "& ./without.exe; \"ended with $LASTEXITCODE\""}),
    ),
    Say::text("Done."),
  ];
  let (stage, model) = (Stage::new(), Model::start(calls).await);
  let (mut screen, chat, account) = up(&stage, WITHOUT_ITS_LIBRARY, &model).await;
  let beside = stage.folder().with_file_name(NO_BROWSER);
  fs::write(&beside, "this is no program").unwrap();
  let without = beside.with_file_name("ferry-times").join("without.exe");
  // PowerShell waits only for a program with a console, and in a release the runner has none.
  let with_console = env!("CARGO_BIN_EXE_simpleharness-practice");
  fs::write(without, without_a_library(fs::read(with_console).unwrap())).unwrap();

  screen.say(chat, &account, "go").await;
  screen.until_ended(chat, 1).await;
  assert_eq!(screen.open[&chat].ends(), [Ended::Done]);
  let answers = screen.open[&chat].entries.iter().filter_map(|entry| match &entry.what {
    What::Step(Step::ToolResult { answer, .. }) => Some(answer.text.clone()),
    _ => None,
  });
  let [browser, command] = answers.collect::<Vec<_>>().try_into().unwrap();
  assert!(browser.contains("The browser did not start"), "{browser}");
  const STATUS_DLL_NOT_FOUND: i32 = 0xC000_0135_u32 as i32;
  assert!(
    command.contains(&format!("ended with {STATUS_DLL_NOT_FOUND}")),
    "{command}"
  );
}

#[cfg(windows)]
fn without_a_library(mut program: Vec<u8>) -> Vec<u8> {
  let name = b"kernel32.dll\0";
  let mut found = 0;
  for at in 0..program.len() - name.len() {
    if matches!(program[at], b'k' | b'K') && program[at..][..name.len()].eq_ignore_ascii_case(name) {
      program[at] = b'x';
      found += 1;
    }
  }
  assert_ne!(found, 0);
  program
}

#[tokio::test]
async fn runner_that_crashes_is_not_kept_and_the_next_one_goes_on() {
  let (stage, model) = (Stage::new(), Model::start([Say::text("And on.")]).await);
  let (mut screen, chat, account) = up(&stage, CRASHES, &model).await;
  assert!(soon(screen.link.ask(say(chat, &account, "go"))).await.is_err());
  screen.until_lost().await;
  stage.ended(stage.started()[0]).await;

  let mut screen = screen.back(&stage.local(0)).await;
  screen.say(chat, &account, "go on").await;
  screen
    .until(|screen| screen.open[&chat].ends().contains(&Ended::Done))
    .await;
  assert_eq!(screen.open[&chat].text(), "And on.");
}
