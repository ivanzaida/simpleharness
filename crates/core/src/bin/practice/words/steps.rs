use std::time::Duration;

use serde_json::json;

use super::commands::pause;
use super::files::glance;
use crate::scene::Scene;

const PLAN: [&str; 3] = [
  "Look through the project",
  "Run what takes long",
  "Look at it once more",
];

pub async fn take(scene: &mut Scene<'_>) {
  scene
    .say("I look through all of it first, and then I give three commands together, which run one after the other.")
    .await;
  if !goes_along(scene, 0).await {
    return;
  }
  looks(scene, 12).await;
  if !goes_along(scene, 1).await {
    return;
  }
  scene.aloud().await;
  let all = [
    ("Builds the import", 2),
    ("Checks the timetable", 4),
    ("Compares the weeks", 6),
  ];
  let all = all.map(|(what, seconds)| json!({"command": pause(seconds, what), "description": what}));
  let answers = scene.call_at_once("run_command", all.into()).await;
  if let Some(answer) = answers.iter().find(|answer| answer.failed) {
    return scene.say_why(answer).await;
  }
  scene.say("All three went well. I look at it once more.").await;
  if !goes_along(scene, 2).await {
    return;
  }
  looks(scene, 12).await;
  if goes_along(scene, PLAN.len()).await {
    scene.say("Thirty-one steps, and nothing was changed.").await;
  }
}

async fn looks(scene: &mut Scene<'_>, times: usize) {
  for at in 0..times {
    glance(scene, at).await;
    let silent = if at % 4 == 3 { 1500 } else { 100 };
    scene.think(Duration::from_millis(silent)).await;
  }
}

async fn goes_along(scene: &mut Scene<'_>, at: usize) -> bool {
  let steps = PLAN.iter().zip(0..).map(|(step, number)| {
    let status = match number {
      number if number < at => "completed",
      number if number == at => "in_progress",
      _ => "pending",
    };
    json!({"step": step, "status": status})
  });
  let steps: Vec<_> = steps.collect();
  let plan = json!({"headline": "Look at the project before and after the commands", "plan": steps});
  scene.try_to("update_plan", plan).await.is_some()
}
