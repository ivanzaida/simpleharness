use serde_json::{Value, json};

use crate::scene::Scene;

const TOOL: &str = "chat_history";
const WORD: &str = "csv";
const FIRST: u32 = 3;

pub async fn search(scene: &mut Scene<'_>) {
  let answer = look_back(scene, json!({"search": WORD})).await;
  let Some(answer) = answer else { return };
  let places = answer.split(" in this chat").next().unwrap_or_default();
  scene
    .say(&format!(
      "I have searched all that was said in this chat for `{WORD}`, and found {places}."
    ))
    .await;
}

pub async fn read(scene: &mut Scene<'_>) {
  let answer = look_back(scene, json!({"from": 1, "to": FIRST})).await;
  let Some(answer) = answer else { return };
  let lines: String = answer.lines().map(|line| format!("> {line}\n")).collect();
  scene.say(&format!("So this chat began:\n\n{lines}")).await;
}

async fn look_back(scene: &mut Scene<'_>, arguments: Value) -> Option<String> {
  if scene.has(TOOL) {
    return scene.try_to(TOOL, arguments).await;
  }
  let query = json!({"query": "what was said earlier in this chat"});
  scene.try_to("find_tools", query).await?;
  let call = json!({"name": TOOL, "arguments": arguments});
  scene.try_to("call_tool", call).await
}
