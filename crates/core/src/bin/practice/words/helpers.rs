use serde_json::{Value, json};

use super::commands::ALL_PASS;
use crate::project::REVIEWER;
use crate::scene::Scene;

/// Six begin at once, and those that end soon come first, so that one sees the others get their places.
const CROWD: [(&str, &str); 10] = [
  ("read", "read the project, and say what is in it."),
  ("limit", "limit: find out when the account can be used again."),
  ("broken", "broken: look what goes wrong."),
  ("question", "question: ask the user which way it should go."),
  ("story", "slow: tell how a timetable gets into the app."),
  ("plan", "plan the work on the import."),
  ("steps", "plan the work on the tests."),
  ("look", "read the timetables."),
  ("times", "slow: tell how the times are read."),
  ("rest", "read what is left."),
];

async fn other(scene: &mut Scene<'_>) -> Option<&'static str> {
  let others = scene.choices("delegate", "agent");
  let mut wanted = ["DeepSeek", "Claude Code"]
    .into_iter()
    .filter(|other| *other != scene.name);
  let other = wanted.find(|other| others.iter().any(|known| known == other));
  if other.is_none() {
    let why =
      "There is nobody here whom I could give a task: it is switched off in the settings, or I am a helper myself.";
    scene.say(why).await;
  }
  other
}

fn order(agent: &str, name: &str, task: &str) -> Value {
  json!({"agent": agent, "name": name, "task": task})
}

fn in_background(agent: &str, name: &str, task: &str, worktree: bool) -> Value {
  json!({"agent": agent, "name": name, "task": task, "background": true, "worktree": worktree})
}

pub async fn delegate(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  scene
    .say(&format!("{other} can run the tests while I look at the rest."))
    .await;
  let task = "command: run the tests for CSV files in this project, and say which of them fail. Change no file.";
  let Some(answer) = scene.try_to("delegate", order(other, "tests", task)).await else {
    return;
  };
  // A helper whose command was denied is done as well, and only its words tell.
  let said = match answer.contains(ALL_PASS) {
    true => format!("{other} is done with it: the tests pass."),
    false => format!(
      "{other} is done, but I do not know whether the tests pass. It says:\n\n> {}",
      answer.lines().last().unwrap_or_default()
    ),
  };
  scene.say(&said).await;
}

pub async fn pair(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  scene.say("Two can look at it at the same time.").await;
  let both = vec![
    order(other, "import", "read the import, and say what is in it."),
    order(other, "times", "plan how the times are read."),
  ];
  let answers = scene.call_at_once("delegate", both).await;
  let done = answers.iter().filter(|answer| !answer.failed).count();
  scene.say(&format!("{done} of 2 are done with it.")).await;
}

pub async fn in_worktrees(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  scene
    .say("Three can build at the same time, each in a worktree of its own.")
    .await;
  for (name, task) in [
    ("importer", "commit what the import needs."),
    ("routes", "commit what the routes need."),
    ("docs", "slow: write down how a timetable gets into the app."),
  ] {
    let order = in_background(other, name, task, true);
    if scene.try_to("delegate", order).await.is_none() {
      return;
    }
  }
  scene.say("They are at work. I go on when one of them is done.").await;
}

pub async fn crowd(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  scene.say("I give ten small things away.").await;
  for (name, task) in CROWD {
    let order = in_background(other, name, task, false);
    if scene.try_to("delegate", order).await.is_none() {
      return;
    }
  }
  look(scene).await;
}

pub async fn look(scene: &mut Scene<'_>) {
  if let Some(list) = scene.try_to("helpers", json!({})).await {
    scene.say(&format!("This is how they stand:\n\n{list}")).await;
  }
}

pub async fn review(scene: &mut Scene<'_>, word: &str) {
  let other = if word == "work-review" {
    "Claude Code"
  } else if word == "astra" {
    "Codex"
  } else {
    let Some(other) = other(scene).await else { return };
    other
  };
  scene.say("Somebody else should look at it, who changes nothing.").await;
  let mut order = order(
    other,
    "review",
    "edit: review what is there, and say what is wrong with it.",
  );
  order["read_only"] = json!(true);
  if word == "work-review" {
    order["account"] = json!("Work");
    order["model"] = json!("claude-sonnet-5-6");
    order["effort"] = json!("high");
  } else if word == "astra" {
    order["model"] = json!(crate::models::CODEX);
    order["effort"] = json!("high");
  }
  // Another project has no such role.
  if scene.choices("delegate", "role").iter().any(|role| role == REVIEWER) {
    order["role"] = json!(REVIEWER);
  }
  if let Some(answer) = scene.try_to("delegate", order).await {
    let said = answer.split_once("It says:\n\n").map_or(&*answer, |(_, said)| said);
    let said: String = said.lines().map(|line| format!("> {line}\n")).collect();
    scene.say(&format!("This is what the review says:\n\n{said}")).await;
  }
}
