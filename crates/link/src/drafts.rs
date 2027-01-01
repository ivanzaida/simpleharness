use serde_json::Value;

use crate::chat::ChatId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
  Chat(ChatId),
  New { project: Option<String> },
}

/// What the person has written and not sent, in what the window has the runner remember.
pub fn drafts(remembered: &mut Value) -> Vec<(Of, &mut String)> {
  let Value::Object(fields) = remembered else {
    return Vec::new();
  };
  let project = fields.get("unsent_new_in").and_then(Value::as_str).map(str::to_owned);
  let mut all = Vec::new();
  for (name, value) in fields {
    match (name.as_str(), value) {
      ("unsent_new", Value::String(text)) => {
        let project = project.clone();
        all.push((Of::New { project }, text));
      }
      ("unsent", Value::Object(chats)) => {
        for (chat, text) in chats {
          if let (Ok(chat), Value::String(text)) = (chat.parse(), text) {
            all.push((Of::Chat(chat), text));
          }
        }
      }
      ("changing", Value::Object(chats)) => {
        for (chat, changing) in chats {
          let Ok(chat) = chat.parse() else { continue };
          for one in changing.as_array_mut().into_iter().flatten() {
            if let Some(Value::String(text)) = one.get_mut("text") {
              all.push((Of::Chat(chat), text));
            }
          }
        }
      }
      _ => {}
    }
  }
  all
}
