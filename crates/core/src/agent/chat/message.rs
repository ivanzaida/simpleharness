//! The messages of a conversation, as they are saved and as the API wants them.
//!
//! They are saved in a form of our own, because the same message can have to be written in two ways: one model of an API
//! can look at a picture, and the next one cannot.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::stream::Call;
use crate::tools::Image;

/// What the model reads for a call that was not over when its turn ended.
pub const UNANSWERED: &str = "The turn ended before this call was answered. It may have been done, in part or not at \
                              all. Look before you do it again.";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
  Person {
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
  },
  Model {
    text: String,
    /// DeepSeek answers 400 if it is missing where there was one, also when the person has long gone on. Others need not
    /// know the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    calls: Vec<Call>,
  },
  /// What came back for a call. There is one for each call, directly after the message with the calls.
  Tool {
    call: String,
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
  },
}

/// What is left out of an answer of the tools that the API refuses. The later ones cost the model more.
#[derive(Clone, Copy, Debug)]
pub enum LeaveOut {
  /// Also the arguments of a call that are no JSON: vLLM 0.10 reads them, and cannot take the request then. The answer to
  /// the call tells the model what was wrong.
  Pictures,
  LongTexts,
  Texts,
}

/// In bytes. An answer that is shorter is hardly what makes a request too long.
const LONG: usize = 2000;
const LEFT_OUT: &str = "[The call was made, but the model's API refused what it gave, so that is left out here. It can \
                        be too long. Ask for less at once, such as a part of a file, or go on without it.]";

impl LeaveOut {
  pub const STEPS: [Self; 3] = [Self::Pictures, Self::LongTexts, Self::Texts];
}

impl Message {
  /// Puts a line in place of it, which says what the model can do instead. `false` if there is nothing of the kind.
  pub fn leave_out(&mut self, what: LeaveOut) -> bool {
    match (self, what) {
      (Self::Tool { text, images, .. }, LeaveOut::Pictures) if !images.is_empty() => {
        for image in images.drain(..) {
          *text += &format!(
            "\n\n[There was an image here, {}, but the model's API refused it. It can be too large, or one too many. Make a \
             smaller copy and look at that, or go on without it.]",
            image.media_type
          );
        }
        true
      }
      (Self::Model { calls, .. }, LeaveOut::Pictures) => {
        let is_json = |call: &&mut Call| serde_json::from_str::<Value>(&call.arguments).is_ok();
        let broken = calls.iter_mut().filter(|call| !is_json(call));
        broken.map(|call| call.arguments = "{}".into()).count() > 0
      }
      (Self::Tool { text, .. }, LeaveOut::LongTexts) if text.len() > LONG => {
        *text = LEFT_OUT.into();
        true
      }
      (Self::Tool { text, .. }, LeaveOut::Texts) if text != LEFT_OUT && text != UNANSWERED => {
        *text = LEFT_OUT.into();
        true
      }
      _ => false,
    }
  }
}

/// The messages of a request. `sees` is whether the model can look at pictures.
pub fn written(instructions: &str, messages: &[Message], sees: bool) -> Vec<Value> {
  let mut written = Vec::new();
  if !instructions.is_empty() {
    written.push(json!({"role": "system", "content": instructions}));
  }
  // What the person's next message will hold. In OpenAI's format no other message can have a picture in it, so one from
  // a tool goes there too, and has to wait until every call has its answer. It also joins two messages of the person
  // without an answer between them, which the templates of some models do not take.
  let mut parts = Vec::new();
  for message in messages {
    match message {
      Message::Person { text, images } => {
        if !text.is_empty() || images.is_empty() {
          parts.push(text_part(text));
        }
        parts.extend(images.iter().map(|image| match sees {
          true => image_part(image),
          false => text_part(&unseen(image)),
        }));
      }
      Message::Model { text, reasoning, calls } => {
        written.extend(person(std::mem::take(&mut parts)));
        let content = Some(text).filter(|text| !text.is_empty());
        let mut message = json!({"role": "assistant", "content": content});
        if !calls.is_empty() {
          let calls = calls.iter().map(|call| {
            let function = json!({"name": call.tool, "arguments": call.arguments});
            json!({"id": call.id, "type": "function", "function": function})
          });
          message["tool_calls"] = calls.collect();
        }
        if let Some(reasoning) = reasoning {
          message["reasoning_content"] = reasoning.as_str().into();
        }
        written.push(message);
      }
      Message::Tool { call, text, images } => {
        let mut text = text.clone();
        if sees && !images.is_empty() {
          parts.push(text_part(&format!("What the call `{call}` gave to look at:")));
          parts.extend(images.iter().map(image_part));
        } else {
          for image in images {
            text = format!("{text}\n\n{}", unseen(image));
          }
        }
        written.push(json!({"role": "tool", "tool_call_id": call, "content": text}));
      }
    }
  }
  written.extend(person(parts));
  written
}

/// One message with all of these. It is a plain text if there is no picture, since not every server takes parts.
fn person(parts: Vec<Value>) -> Option<Value> {
  if parts.is_empty() {
    return None;
  }
  let texts: Option<Vec<_>> = parts.iter().map(|part| part["text"].as_str()).collect();
  let content = match texts {
    Some(texts) => texts.join("\n\n").into(),
    None => Value::Array(parts),
  };
  Some(json!({"role": "user", "content": content}))
}

fn text_part(text: &str) -> Value {
  json!({"type": "text", "text": text})
}

fn image_part(image: &Image) -> Value {
  let url = format!(
    "data:{};base64,{}",
    image.media_type,
    BASE64_STANDARD.encode(&image.bytes)
  );
  json!({"type": "image_url", "image_url": {"url": url}})
}

fn unseen(image: &Image) -> String {
  format!(
    "[There was an image here, {}, but you cannot look at images.]",
    image.media_type
  )
}
