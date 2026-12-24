use std::time::Duration;

use serde_json::{Value, json};

use super::commands::ALL_PASS;
use super::files::{self, glance};
use crate::scene::Scene;

const PLAN: [&str; 10] = [
  "Look at how the import reads a file",
  "Write down the three cases that go wrong",
  "Skip blank lines",
  "Keep the last row without a line end",
  "Say in which line a value is wrong",
  "Add tests for the three cases",
  "Run the tests",
  "Try it with the timetable of the harbour",
  "Say in the README what a file has to look like",
  "Look through all of it once more",
];

pub async fn question(scene: &mut Scene<'_>) {
  scene.say("One thing I have to know before I begin.").await;
  let asked = json!([which_way()]);
  ask(scene, asked).await;
}

pub async fn questions(scene: &mut Scene<'_>) {
  scene
    .say("That can go several ways, and it changes what your users see.")
    .await;
  let asked = json!([
    which_way(),
    {
      "question": "Which files should the tests cover?",
      "multi_select": true,
      "options": [
        {"label": "Without a last line end", "description": "The case that you have reported."},
        {"label": "Only a header", "description": "Nobody sails on that day."},
        {"label": "With blank lines", "description": "Some spreadsheets write them at the end."},
        {"label": "Not a timetable at all"},
      ],
    },
    {"question": "What should the log be called?"},
  ]);
  ask(scene, asked).await;
}

fn which_way() -> Value {
  json!({
    "question": "What should happen with a line that cannot be read?",
    "options": [
      {"label": "Stop and say which one", "description": "Nothing of the file is imported."},
      {"label": "Skip it and write it down", "description": "The other rows are imported, and the log has the rest."},
      {"label": "Skip it"},
    ],
  })
}

async fn ask(scene: &mut Scene<'_>, questions: Value) {
  if let Some(answer) = scene.try_to("ask_user", json!({"questions": questions})).await {
    // As a quotation, so that one sees what arrived.
    let answer: String = answer.lines().map(|line| format!("> {line}\n")).collect();
    scene
      .say(&format!("Thanks. This is what I was told:\n\n{answer}"))
      .await;
  }
}

pub async fn plan(scene: &mut Scene<'_>) {
  scene.say("This takes several steps.").await;
  for at in 0..=PLAN.len() {
    let steps = PLAN.iter().zip(0..).map(|(step, number)| {
      let status = match number {
        number if number < at => "completed",
        number if number == at => "in_progress",
        _ => "pending",
      };
      json!({"step": step, "status": status})
    });
    let steps: Vec<_> = steps.collect();
    if scene.try_to("update_plan", json!({"plan": steps})).await.is_none() {
      return;
    }
    if at < PLAN.len() {
      glance(scene, at).await;
      scene.think(Duration::from_millis(500)).await;
    }
  }
  scene
    .say("All ten steps are done. No file was changed: this was only the plan.")
    .await;
}

pub async fn propose(scene: &mut Scene<'_>) {
  if !scene.has("present_plan") {
    let why = "I am a helper, and a plan is shown only by the one who works for you.";
    return scene.say(why).await;
  }
  scene
    .say("I look at it first, and then I show you what I would do.")
    .await;
  glance(scene, 0).await;
  let mut plan =
    "A file without a line end behind its last row loses that row: the loop in `src/import/csv.rs` only keeps \
                  lines that end with one.\n\n\
                  1. Let the loop go on until nothing more comes.\n\
                  2. Add `tests/csv_rows.rs` with three tests: a line end at the end, none, and only a header.\n\n\
                  Two files change. What can be read today gives the same rows as before."
      .to_owned();
  loop {
    let shown = json!({"title": "Keep the last row of a file", "plan": plan});
    let Some(answer) = scene.try_to("present_plan", shown).await else {
      return;
    };
    let Some(different) = different(&answer) else {
      break;
    };
    plan += "\n\nNew in it is what you wanted to be different:\n\n";
    plan.extend(different.lines().map(|line| format!("> {line}\n")));
    scene.say("I have changed the plan.").await;
  }
  files::edit(scene).await;
}

/// The words stand between two paragraphs that are for the agent.
fn different(answer: &str) -> Option<&str> {
  let (before, rest) = answer.split_once("\n\n")?;
  let (words, _) = rest.rsplit_once("\n\n")?;
  before.contains("not approved").then_some(words)
}

pub async fn delegate(scene: &mut Scene<'_>) {
  let others = scene.choices("delegate", "agent");
  let mut wanted = ["DeepSeek", "Claude Code"]
    .into_iter()
    .filter(|other| *other != scene.name);
  let other = wanted.find(|other| others.iter().any(|known| known == other));
  let Some(other) = other else {
    let why =
      "There is nobody here whom I could give a task: it is switched off in the settings, or I am a helper myself.";
    return scene.say(why).await;
  };
  scene
    .say(&format!("{other} can run the tests while I look at the rest."))
    .await;
  let task = json!({
    "agent": other,
    "name": "tests",
    "task": "command: run the tests for CSV files in this project, and say which of them fail. Change no file.",
  });
  let Some(answer) = scene.try_to("delegate", task).await else {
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
