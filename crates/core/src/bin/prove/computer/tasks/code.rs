use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::{Map, Value, json};

use super::super::apps::App;
use super::{Task, text_in};

const DATA: &str = "code";
const SETTING: &str = "editor.wordWrapColumn";
const COLUMN: u32 = 97;

pub struct Set;

fn settings(folder: &Path) -> PathBuf {
  folder.join(DATA).join("User").join("settings.json")
}

/// Without them a new VS Code greets, updates itself, asks to sign in and tells its makers what is done in it.
fn before() -> Value {
  json!({
    "workbench.startupEditor": "none",
    "workbench.welcomePage.walkthroughs.openOnInstall": false,
    "workbench.tips.enabled": false,
    "telemetry.telemetryLevel": "off",
    "update.mode": "none",
    "update.showReleaseNotes": false,
    "extensions.autoUpdate": false,
    "extensions.ignoreRecommendations": true,
    "chat.disableAIFeatures": true,
  })
}

impl Task for Set {
  fn name(&self) -> &'static str {
    "VS Code: change a setting"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    let own = |option: &str, name: &str| [option.into(), folder.join(name).into_os_string()];
    let mut arguments: Vec<OsString> = [own("--user-data-dir", DATA), own("--extensions-dir", "extensions")].concat();
    let switches = [
      "--new-window",
      "--skip-welcome",
      "--skip-release-notes",
      "--disable-workspace-trust",
      "--disable-updates",
      "--disable-telemetry",
    ];
    arguments.extend(switches.map(OsString::from));
    vec![App::code(arguments)]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    let settings = settings(folder);
    fs::create_dir_all(settings.with_file_name(""))?;
    fs::create_dir(folder.join("extensions"))?;
    fs::write(settings, format!("{:#}\n", before()))
  }

  fn wants(&self, _: &Path) -> String {
    format!(
      "Open its page with the settings and set `Editor: Word Wrap Column` to {COLUMN} there, for the user and not for a \
       folder. Change no other setting."
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let text = text_in(&settings(folder)).ok_or("The settings are gone.")?;
    let now: Map<String, Value> = serde_json::from_str(&text).map_err(|_| "The settings cannot be read any more.")?;
    let before = before();
    let was: Vec<_> = before.as_object().into_iter().flatten().collect();
    if was.iter().any(|(name, value)| now.get(*name) != Some(*value)) {
      return Err("Another setting was changed as well.".into());
    }
    // VS Code writes some by itself, and not in the group of the one that is meant.
    let is_beside = |name: &String| name.starts_with("editor.") && name != SETTING;
    match now.get(SETTING) {
      Some(value) if *value == COLUMN && !now.keys().any(is_beside) => Ok(()),
      Some(value) if *value == COLUMN => Err("Another setting of the editor was changed as well.".into()),
      Some(value) => Err(format!("The setting is {value} and not {COLUMN}.")),
      None => Err("The setting is as it was.".into()),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prove_computer_wants_the_one_setting_and_no_other() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    Set.prepare(folder).unwrap();
    assert!(Set.judge(folder, "Done.").unwrap_err().contains("as it was"));
    let judge = |changes: &[(&str, Value)]| {
      let mut now = before();
      for (name, value) in changes {
        now[*name] = value.clone();
      }
      fs::write(settings(folder), format!("{now:#}")).unwrap();
      Set.judge(folder, "Done.")
    };
    assert_eq!(judge(&[(SETTING, json!(97)), ("security.shown", json!(true))]), Ok(()));
    // Typed behind what was there, and typed into the setting beside it.
    assert!(judge(&[(SETTING, json!(8097))]).unwrap_err().contains("8097"));
    assert!(
      judge(&[("editor.wordWrap", json!("on"))])
        .unwrap_err()
        .contains("as it was")
    );
    let both = [(SETTING, json!(97)), ("editor.wordWrap", json!("on"))];
    assert!(judge(&both).unwrap_err().contains("as well"));
    let greeting = [(SETTING, json!(97)), ("update.mode", json!("default"))];
    assert!(judge(&greeting).unwrap_err().contains("as well"));
    fs::write(settings(folder), "{ half").unwrap();
    assert!(Set.judge(folder, "Done.").unwrap_err().contains("cannot be read"));
  }
}
