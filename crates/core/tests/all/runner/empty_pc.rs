use std::fs;
use std::process::Command;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::turn::FailureKind;
use simpleharness_link::worktree::{Obstacle, Worktrees};

use super::{means, near::near_in, project, screen::Screen};
use crate::support::model::{Model, Say};
use crate::support::program::{here, install};
use crate::web::Site;
use simpleharness_link::settings::{Change, Typed};

#[test]
fn empty_pc_runner_starts_without_each_program_or_network() {
  for missing in ["claude-code", "codex", "git", "browser", "network"] {
    let folder = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.env_clear().env("PATH", "").env("EMPTY_PC", missing);
    if cfg!(windows) {
      for variable in ["SystemRoot", "ComSpec", "WINDIR"] {
        child.env(variable, std::env::var_os(variable).unwrap());
      }
    }
    for variable in ["TEMP", "TMP", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"] {
      child.env(variable, folder.path());
    }
    let ran = child
      .current_dir(folder.path())
      .args(["--exact", "--ignored", "runner::empty_pc::isolated"])
      .output()
      .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
      ran.status.success() && said.contains("1 passed"),
      "{missing}: {said} {}",
      String::from_utf8_lossy(&ran.stderr)
    );
  }
}

#[test]
#[ignore = "started with an empty profile by empty_pc_runner"]
fn isolated() {
  let missing = std::env::var("EMPTY_PC").unwrap();
  let home = std::env::current_dir().unwrap();
  assert_eq!(std::env::var("PATH").unwrap(), "");
  let mut setup = means(Arc::new(OfSettings));
  setup.browser = Default::default();
  if cfg!(target_os = "macos") {
    // It is looked for in /Applications, which an empty environment does not hide.
    setup.browser.program = Some(home.join("no-browser"));
  }
  setup.home = Some(home.clone());
  setup.searchers = None;
  near_in(&home, setup, async |near| {
    let mut screen = Screen::following(near).await;
    match missing.as_str() {
      "claude-code" | "codex" => {
        let ask = || Ask::Standing(missing.clone());
        assert_eq!(screen.refused(ask()).await.kind, FailureKind::NotInstalled);
        let (name, folder, in_cmd, in_sh) = if missing == "claude-code" {
          (
            "claude",
            r".local\bin",
            r#"@echo off
if "%~1"=="--version" (echo 2.1.312 & exit 0)
echo {"loggedIn":true}
"#,
            r#"[ "$1" = --version ] && echo 2.1.312 && exit 0
echo '{"loggedIn":true}'
"#,
          )
        } else {
          (
            "codex",
            r"Programs\OpenAI\Codex\bin",
            r#"@echo off
if "%~1"=="--version" (echo codex-cli 0.164.0 & exit 0)
echo Logged in using ChatGPT 1>&2
"#,
            r#"[ "$1" = --version ] && echo codex-cli 0.164.0 && exit 0
echo Logged in using ChatGPT >&2
"#,
          )
        };
        let folder = home.join(here(folder, ".local/bin"));
        fs::create_dir_all(&folder).unwrap();
        install(&folder, name, here(&in_cmd.replace('\n', "\r\n"), in_sh));
        let answer = screen.ask(ask()).await.unwrap();
        assert!(matches!(answer, Reply::Standing(_)));
        let answer = screen.ask(Ask::Installed(missing.clone())).await.unwrap();
        assert!(matches!(answer, Reply::Installed(Some(_))));
      }
      "git" => {
        let folder = project(&home);
        fs::create_dir(folder.join(".git")).unwrap();
        let project = screen.add_project(&folder).await;
        assert!(
          matches!(screen.ask(Ask::Surroundings(project.clone())).await.unwrap(),Reply::Surroundings(s) if s.branch.is_none())
        );
        assert_eq!(
          screen.ask(Ask::Worktrees(project)).await,
          Ok(Reply::Worktrees(Worktrees::Impossible(Obstacle::GitNotInstalled)))
        );
      }
      "browser" => {
        let site = Site::of(&[("/page", "<h1>Ferry timetable</h1>")]).await;
        let (mut screen, model, account, project) = near
          .set_up([
            Say::call("web_fetch", json!({"url":site.url("/page")})),
            Say::call("browser", json!({"code":"show(await page.look())"})),
            Say::text("Finished"),
          ])
          .await;
        let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
        screen.open(chat).await;
        screen.say(chat, &account, "Read the timetable").await;
        screen.until_ended(chat, 1).await;
        let asked = model.asked();
        let body = asked.last().unwrap().body.to_string();
        assert!(
          body.contains("Ferry timetable") && body.contains("install Microsoft Edge or Google Chrome"),
          "{body}"
        );
      }
      "network" => {
        let account = screen.add_account("Local", "http://127.0.0.1:1/v1").await;
        let error = screen.refused(Ask::Standing(account.clone())).await;
        assert!(error.told.sentence.contains("cannot be reached"), "{error:?}");
        let model = Model::start([Say::text("Back online")]).await;
        screen
          .change(Change::Api {
            name: "Scripted".into(),
            address: model.url.parse().unwrap(),
            images: false,
          })
          .await;
        screen
          .change(Change::AccountKey {
            account: account.clone(),
            key: Some(Typed::new("test-key")),
          })
          .await;
        assert!(matches!(
          screen.ask(Ask::Standing(account.clone())).await,
          Ok(Reply::Standing(_))
        ));
        let project = screen.add_project(&project(&home)).await;
        let chat = screen.begin(&project, Some(Mode::Read)).await;
        screen.open(chat).await;
        screen.say(chat, &account, "Hello").await;
        screen.until_ended(chat, 1).await;
        assert_eq!(screen.open[&chat].text(), "Back online");
        assert_eq!(model.asked()[0].headers["authorization"], "Bearer test-key");
      }
      _ => unreachable!(),
    }
  });
}
