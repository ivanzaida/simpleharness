use serde_json::{Value, json};

use super::commands::FAILING;
use crate::scene::Scene;

const FILE: &str = "goal.md";
const FEW: u32 = 3;
const MANY: u32 = 1_000;
const STEP: &str = "- Step ";

#[cfg(windows)]
fn counts(all: u32) -> String {
  format!(
    "$steps = @(Select-String -Path {FILE} -Pattern '^{STEP}').Count; \"$steps of {all} steps are done\"; \
     if ($steps -lt {all}) {{ cmd /c 'exit 1' }}"
  )
}

#[cfg(not(windows))]
fn counts(all: u32) -> String {
  format!("steps=$(grep -c '^{STEP}' {FILE}); echo \"$steps of {all} steps are done\"; [ \"$steps\" -ge {all} ]")
}

pub async fn work(scene: &mut Scene<'_>, word: &str, anew: bool) {
  match word {
    "reach" => step(scene, FEW, anew).await,
    "onward" => step(scene, MANY, anew).await,
    _ => stuck(scene).await,
  }
}

async fn step(scene: &mut Scene<'_>, all: u32, anew: bool) {
  let read = scene.call("read_file", json!({"path": FILE})).await;
  let done = match anew {
    true => 0,
    false => read.text.lines().filter(|line| line.contains(STEP)).count(),
  };
  let steps: String = (1..=done + 1).map(|step| format!("{STEP}{step}\n")).collect();
  let content = format!("# Steps to the goal\n\nThis file is for practising, and can be removed.\n\n{steps}");
  let write = json!({"path": FILE, "content": content});
  if scene.try_to("write_file", write).await.is_none() {
    return;
  }
  let run = json!({"command": counts(all), "description": "Counts the steps"});
  let _ = scene.call("run_command", run).await;
  scene.say(&format!("Step {} is done.", done + 1)).await;
}

async fn stuck(scene: &mut Scene<'_>) {
  let run = json!({"command": FAILING, "description": "Runs the tests for CSV files"});
  let _ = scene.call("run_command", run).await;
  scene.say("The same test fails as before, and I change nothing.").await;
}

pub async fn judge(scene: &mut Scene<'_>, chat: &str) {
  let (holds, why) = verdict(chat);
  let _ = scene.call("judge", json!({"holds": holds, "why": why})).await;
}

fn verdict(chat: &str) -> (Value, String) {
  let newest = chat.lines().rev().find_map(|line| {
    if line.starts_with("test result: ok") {
      return Some((true, "All tests pass.".into()));
    }
    if line.starts_with("test result: FAILED") {
      return Some((false, "One of three tests fails.".into()));
    }
    let (done, all) = line.strip_suffix(" steps are done")?.split_once(" of ")?;
    let (done, all): (u32, u32) = (done.parse().ok()?, all.parse().ok()?);
    Some((done >= all, format!("{done} of {all} steps are done.")))
  });
  let (holds, why) = newest.unwrap_or((false, "No command in the chat shows it.".into()));
  (holds.into(), why)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn practice_judges_a_goal_by_the_last_result() {
    for (chat, holds, why) in [
      ("Hello.", false, "No command in the chat shows it."),
      ("2 of 3 steps are done\n\nMore.", false, "2 of 3 steps are done."),
      (
        "2 of 3 steps are done\n3 of 3 steps are done",
        true,
        "3 of 3 steps are done.",
      ),
      (
        "test result: ok. 3 passed\ntest result: FAILED. 2",
        false,
        "One of three tests fails.",
      ),
      (
        "test result: FAILED. 2\ntest result: ok. 3 passed",
        true,
        "All tests pass.",
      ),
    ] {
      assert_eq!(verdict(chat), (json!(holds), why.to_owned()), "{chat}");
    }
  }
}
