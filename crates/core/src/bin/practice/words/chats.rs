use serde_json::{Value, json};

use crate::project;
use crate::scene::Scene;
use crate::told::first_word;

const TALK: &str = "talk";

/// The one in which somebody has worked last.
async fn other(scene: &mut Scene<'_>) -> Option<u64> {
  let list = scene.try_to("list_chats", json!({})).await?;
  let mut others = list
    .lines()
    .filter(|line| !line.contains(", is this one") && !line.contains("Nobody has worked there yet"));
  let other = others.find_map(|line| {
    let (number, _) = line.strip_prefix("chat ")?.split_once(',')?;
    number.parse().ok()
  });
  if other.is_none() {
    let why = "In no other chat of this project has somebody worked. Begin one there, and give me this word again.";
    scene.say(why).await;
  }
  other
}

fn to(chat: u64, message: &str) -> Value {
  json!({"chat": chat, "message": message})
}

pub async fn list(scene: &mut Scene<'_>) {
  if let Some(list) = scene.try_to("list_chats", json!({})).await {
    let list: String = list.lines().map(|line| format!("- {line}\n")).collect();
    scene
      .say(&format!("These are the chats of this project:\n\n{list}"))
      .await;
  }
}

pub async fn write(scene: &mut Scene<'_>, word: &str) {
  let Some(other) = other(scene).await else { return };
  let message = match word {
    TALK => "talk: this is message 1 between us.",
    _ => "The import skips blank lines now, so your tests can have some.",
  };
  if scene.try_to("send_message", to(other, message)).await.is_some() {
    scene.say(&format!("I have written to chat {other}.")).await;
  }
}

pub async fn has_written(scene: &mut Scene<'_>, chat: u64, message: &str) {
  if first_word(message) != TALK {
    return scene.say(&format!("Chat {chat} wants no answer from me.")).await;
  }
  let last = message.split_whitespace().find_map(|word| word.parse::<u32>().ok());
  let next = last.unwrap_or_default().saturating_add(1);
  let answer = format!("talk: this is message {next} between us.");
  if scene.try_to("send_message", to(chat, &answer)).await.is_some() {
    scene.say(&format!("I have answered chat {chat}.")).await;
  }
}

pub async fn hold(scene: &mut Scene<'_>) {
  let files = json!({"files": [project::CODE], "reason": "I change how it reads a row"});
  if scene.try_to("hold_file", files).await.is_some() {
    let said = format!(
      "`{}` is held for this chat. With `edit` in another chat you see that it is refused there.",
      project::CODE
    );
    scene.say(&said).await;
  }
}

pub async fn release(scene: &mut Scene<'_>) {
  let files = json!({"files": [project::CODE], "release": true});
  if let Some(answer) = scene.try_to("hold_file", files).await {
    scene.say(&answer).await;
  }
}

pub async fn suggest(scene: &mut Scene<'_>) {
  scene
    .say("The timetables of the harbour are a task of their own, so I suggest a new chat for them.")
    .await;
  let chat = json!({
    "name": "Timetables of the harbour",
    "brief": "read the timetables of the harbour, and say what is in them.",
  });
  if let Some(answer) = scene.try_to("start_chat", chat).await {
    scene.say(&answer).await;
  }
}
