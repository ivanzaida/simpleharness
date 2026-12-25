use serde_json::{Value, json};

use crate::scene::Scene;

pub async fn later(scene: &mut Scene<'_>) {
  if !scene.has("find_tools") {
    let why = "I am a helper, and only the one who works for you plans messages.";
    return scene.say(why).await;
  }
  scene
    .say("I write to myself twice: once in two minutes, and then every five minutes, three times.")
    .await;
  let query = json!({"query": "send myself a message later"});
  if scene.try_to("find_tools", query).await.is_none() {
    return;
  }
  let once = json!({
    "action": "plan",
    "message": "read whether the timetable is still the same, and say so.",
    "at": "in 2 minutes",
  });
  let again = json!({
    "action": "plan",
    "message": "command: run the tests for CSV files once more.\nChange no file.",
    "every": "5 minutes",
    "times": 3,
  });
  for plan in [once, again] {
    let _ = schedule(scene, plan).await;
  }
  if let Some(list) = schedule(scene, json!({"action": "list"})).await {
    let list: String = list.lines().map(|line| format!("> {line}\n")).collect();
    scene.say(&format!("This is what is planned now:\n\n{list}")).await;
  }
}

async fn schedule(scene: &mut Scene<'_>, arguments: Value) -> Option<String> {
  let call = json!({"name": "schedule", "arguments": arguments});
  scene.try_to("call_tool", call).await
}
