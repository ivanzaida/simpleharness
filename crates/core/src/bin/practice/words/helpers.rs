use serde_json::{Value, json};
use simpleharness_core::tools::ToolAnswer;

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
  let is_done = |answer: &&ToolAnswer| !answer.failed && !still_works(&answer.text);
  let done = answers.iter().filter(is_done).count();
  if done == answers.len() {
    return scene.say("2 of 2 are done with it.").await;
  }
  let list = scene.call("helpers", json!({})).await.text;
  let stands: Vec<_> = answers.iter().map(|answer| how_it_stands(answer, &list)).collect();
  scene
    .say(&format!("{done} of 2 are done with it: {}.", stands.join(", ")))
    .await;
}

fn how_it_stands(answer: &ToolAnswer, list: &str) -> String {
  let Some(helper) = number(&answer.text) else {
    return "one could not begin".into();
  };
  let who = name_of(helper, list).map_or_else(|| format!("helper {helper}"), |name| format!("`{name}`"));
  if answer.failed {
    format!("{who} did not get it done")
  } else if still_works(&answer.text) {
    format!("{who} still works")
  } else {
    format!("{who} is done")
  }
}

/// A chat that has a helper of the wanted name already gives the next one another.
fn name_of(helper: u32, list: &str) -> Option<&str> {
  let begins = format!("- Helper {helper}, `");
  let rest = list.lines().find_map(|line| line.strip_prefix(&begins))?;
  rest.split_once('`').map(|(name, _)| name)
}

/// Only the first line is the app's: what a helper says itself comes below.
fn still_works(answer: &str) -> bool {
  let first = answer.lines().next().unwrap_or_default();
  first.contains("`, works on in the background.")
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

fn number(answer: &str) -> Option<u32> {
  let (_, rest) = answer.split_once("elper ")?;
  let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
  digits.parse().ok()
}

const DOUBT: &str = "doubt: read the winter files, and ask me what is not clear.";

pub async fn tell(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  let order = in_background(other, "winter", "plan how the winter files are read.", false);
  let Some(begun) = scene.try_to("delegate", order).await else {
    return;
  };
  let Some(helper) = number(&begun) else { return };
  scene.say("It is at work, and I have forgotten something.").await;
  let message = json!({"helper": helper, "message": "Leave the README as it is."});
  if scene.try_to("send_message", message).await.is_some() {
    scene
      .say(&format!("Helper {helper} reads that before its next step."))
      .await;
  }
}

pub async fn ask(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  let Some(answer) = scene.try_to("delegate", order(other, "winter", DOUBT)).await else {
    return;
  };
  let Some((about, question)) = answer.split_once("It asks:\n\n") else {
    return scene.say("It is done, and had no question.").await;
  };
  let Some(helper) = number(about) else { return };
  scene.say(&format!("It has a question:\n\n> {question}")).await;
  if let Some(answer) = self::answer(scene, helper).await {
    let last = answer.lines().last().unwrap_or_default();
    scene.say(&format!("Now it is done. It says:\n\n> {last}")).await;
  }
}

pub async fn ask_later(scene: &mut Scene<'_>) {
  let Some(other) = other(scene).await else { return };
  let order = in_background(other, "winter", DOUBT, false);
  if scene.try_to("delegate", order).await.is_some() {
    scene.say("It is at work. If it has a question, I am here.").await;
  }
}

pub async fn answer(scene: &mut Scene<'_>, helper: u32) -> Option<String> {
  let message = json!({"helper": helper, "message": "No, it is no row. Skip it."});
  scene.try_to("send_message", message).await
}

pub async fn doubt(scene: &mut Scene<'_>) {
  if !scene.has("send_message") || scene.takes("send_message", "helper") {
    let why = "I work for you, so there is no agent whom I could ask. `ask` gives this word to a helper.";
    return scene.say(why).await;
  }
  scene.say("One thing is not clear.").await;
  let question = json!({"message": "The last line of a file has only spaces: is that a row?"});
  if let Some(answer) = scene.try_to("send_message", question).await {
    let last = answer.lines().last().unwrap_or_default();
    scene.say(&format!("I go on with this: {last}")).await;
  }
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
