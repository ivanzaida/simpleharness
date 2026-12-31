use std::borrow::Cow;
use std::iter;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::shortening::{Weight, cut};
use super::stream::Call;
use crate::agent::{Meanwhile, Part};
use crate::tools::{Image, computer};

pub const UNANSWERED: &str = "The turn ended before this call was answered. It may have been done, in part or not at \
                              all. Look before you do it again.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
  Person {
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
  },
  Told {
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
  },
  Model {
    text: String,
    /// DeepSeek answers 400 if it is missing where there was one, also when the person has long gone on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    calls: Vec<Call>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tokens_so_far: Option<u64>,
  },
  /// There has to be one for each call, directly after the message with the calls.
  Tool {
    call: String,
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
    // A rewrite after a refusal or a summary can remove the rounds that determined this number.
    #[serde(default, skip_serializing_if = "is_zero")]
    omitted: usize,
  },
  /// Has what programs have printed in it, so it must never be taken for something that the person has said.
  App { text: String },
  /// Only ever the first message.
  Summary {
    text: String,
    /// `None` if a message after this has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_said: Option<String>,
  },
}

/// New is what came after the last answer of the model. What the person says now is never left out.
#[derive(Clone, Copy, Debug)]
pub struct LeaveOut {
  /// The API need not have taken these yet: the model before may have seen no pictures.
  older_pictures: bool,
  texts: ToolTexts,
}

#[derive(Clone, Copy, Debug)]
enum ToolTexts {
  All,
  WithoutThoseOver(usize),
  /// The older ones too, for together they are what is too long, and what was told of the chat before.
  CutTo(usize),
}

const BYTES_OF_ITS_ROLE_AND_MARKS: u64 = 20;
const RECENT_SCREENSHOTS: usize = 4;
const MOST_SCREENSHOTS: usize = 6;
const SUMMED_UP: &str = prompt!("shortening/summed-up");
const SAID_LAST: &str = prompt!("shortening/said-last");
const GO_ON: &str = prompt!("shortening/go-on");
const LEFT_OUT: &str = "[The call was made, but the model's API refused what it gave, so that is left out here. It can \
                        be too long. Ask for less at once, such as a part of a file, or go on without it.]";
const CUT: &str = ", because all of it was too long for you. Ask for less at once, such as a part of a file";
const CUT_OF_THE_CHAT: &str = ", because all of it was too long for you";

fn is_zero(count: &usize) -> bool {
  *count == 0
}

pub fn shown(images: &[Image], omitted: usize) -> (Cow<'static, str>, &[Image]) {
  let marker = match omitted {
    0 => Cow::Borrowed(""),
    1 => Cow::Borrowed("\n\n[Picture 1 omitted from this older computer call.]"),
    n => Cow::Owned(format!(
      "\n\n[First {n} pictures omitted from this older computer call.]"
    )),
  };
  (marker, &images[omitted.min(images.len())..])
}

pub fn limit_screenshots(messages: &mut [Message], resumed: bool) {
  let mut screenshots = Vec::new();
  let mut shown = 0;
  let mut total = 0;
  // Replay whole rounds on resume. Between batches the prefix stays the same for the server's prompt cache.
  for round in messages.chunk_by_mut(|_, next| !matches!(next, Message::Model { .. })) {
    let [Message::Model { calls, .. }, answers @ ..] = round else {
      continue;
    };
    let mut current = 0;
    for (called, answer) in calls.iter().zip(answers) {
      if let Message::Tool {
        call, images, omitted, ..
      } = answer
        && called.tool == computer::NAME
        && called.id == *call
        && !images.is_empty()
      {
        let count = images.len().saturating_sub(*omitted);
        current += count;
        screenshots.push((omitted, count));
      }
    }
    total += current;
    shown += current;
    if shown > MOST_SCREENSHOTS {
      shown = RECENT_SCREENSHOTS.max(current);
    }
  }
  let mut left = total - shown;
  for (omitted, count) in screenshots {
    let skip = left.min(count);
    *omitted += skip;
    left -= skip;
  }
  // A different model may have received only text. Its count, like one before an eviction, no longer applies.
  if total > shown || (resumed && total > 0) {
    forget_counts(messages);
  }
}

pub fn forget_counts(messages: &mut [Message]) {
  for message in messages {
    if let Message::Model { tokens_so_far, .. } = message {
      *tokens_so_far = None;
    }
  }
}

impl LeaveOut {
  /// What costs the model least comes first.
  pub const STEPS: [Self; 5] = [
    Self::these(false, ToolTexts::All),
    Self::these(false, ToolTexts::WithoutThoseOver(2000)),
    Self::these(false, ToolTexts::WithoutThoseOver(0)),
    Self::these(true, ToolTexts::All),
    Self::these(true, ToolTexts::WithoutThoseOver(0)),
  ];
  pub const PICTURES: [Self; 2] = [Self::these(false, ToolTexts::All), Self::these(true, ToolTexts::All)];
  pub const IF_TOO_LONG: [Self; 2] = [
    Self::these(false, ToolTexts::CutTo(8000)),
    Self::these(true, ToolTexts::CutTo(1000)),
  ];

  const fn these(older_pictures: bool, texts: ToolTexts) -> Self {
    Self { older_pictures, texts }
  }

  /// A model that sees nothing was sent no picture, so none is left out for it: the next one may see.
  pub fn of(self, messages: &[Message], sees: bool) -> Vec<Message> {
    let mut messages = messages.to_vec();
    if let ToolTexts::CutTo(most) = self.texts {
      for message in &mut messages {
        match message {
          Message::Tool { text, .. } => *text = cut(text, most, CUT).into_owned(),
          Message::Told { text, .. } | Message::App { text } => {
            *text = cut(text, most, CUT_OF_THE_CHAT).into_owned();
          }
          _ => {}
        }
      }
    }
    let answered = |message: &Message| matches!(message, Message::Model { .. });
    let last = messages.iter().rposition(answered).unwrap_or(0);
    let (older, new) = messages.split_at_mut(last);
    if sees && self.older_pictures {
      let is_told = |message: &&mut Message| matches!(message, Message::Told { .. });
      let told = new.iter_mut().filter(is_told);
      older.iter_mut().chain(told).for_each(Message::leave_out_pictures);
    }
    for message in new {
      match message {
        Message::Person { .. } | Message::Told { .. } | Message::App { .. } | Message::Summary { .. } => {}
        // vLLM 0.10 reads the arguments, and cannot take the request if they are no JSON.
        Message::Model { calls, .. } => {
          let is_json = |call: &&mut Call| serde_json::from_str::<Value>(&call.arguments).is_ok();
          let broken = calls.iter_mut().filter(|call| !is_json(call));
          broken.for_each(|call| call.arguments = "{}".into());
        }
        Message::Tool { text, .. } => {
          if let ToolTexts::WithoutThoseOver(most) = self.texts
            && text.len() > most
            && text != UNANSWERED
          {
            *text = LEFT_OUT.into();
          }
          if sees {
            message.leave_out_pictures();
          }
        }
      }
    }
    messages
  }
}

impl Message {
  pub fn weight(&self, sees: bool) -> Weight {
    let marker;
    let (texts, images) = match self {
      Self::Person { text, images } | Self::Told { text, images } => (vec![text.as_str()], &images[..]),
      Self::App { text } => (vec![text.as_str()], &[][..]),
      Self::Model {
        text, reasoning, calls, ..
      } => {
        let calls = calls.iter().flat_map(|call| [&call.id, &call.tool, &call.arguments]);
        let texts = iter::once(text).chain(reasoning).chain(calls);
        (texts.map(String::as_str).collect(), &[][..])
      }
      Self::Tool {
        call,
        text,
        images,
        omitted,
      } => {
        let pictures;
        (marker, pictures) = shown(images, *omitted);
        (vec![call.as_str(), text, &marker], pictures)
      }
      Self::Summary { text, last_said } => {
        let said = last_said.as_deref().unwrap_or_default();
        (vec![SUMMED_UP, text, said, GO_ON], &[][..])
      }
    };
    let mut weight = Weight::of(&texts);
    weight.bytes += BYTES_OF_ITS_ROLE_AND_MARKS;
    match sees {
      true => weight.pictures = images.len() as u64,
      false => weight.bytes += images.iter().map(|image| unseen(image).len() as u64).sum::<u64>(),
    }
    weight
  }

  fn leave_out_pictures(&mut self) {
    let (text, images, from, instead) = match self {
      Self::Person { text, images } | Self::Told { text, images } => {
        (text, images, 0, "Ask for a smaller one if you need it.")
      }
      Self::Tool {
        text, images, omitted, ..
      } => (
        text,
        images,
        *omitted,
        "Make a smaller copy and look at that, or go on without it.",
      ),
      Self::Model { .. } | Self::App { .. } | Self::Summary { .. } => return,
    };
    for image in images.drain(from.min(images.len())..) {
      if !text.is_empty() {
        *text += "\n\n";
      }
      *text += &format!(
        "[There was an image here, {}, but the model's API refused it. It can be too large, or one too many. {instead}]",
        image.media_type
      );
    }
  }
}

impl From<Meanwhile> for Message {
  fn from(message: Meanwhile) -> Self {
    let Meanwhile {
      text,
      images,
      is_from_app,
      ..
    } = message;
    match is_from_app {
      true => Self::App { text },
      false => Self::Person { text, images },
    }
  }
}

impl From<Part> for Message {
  fn from(part: Part) -> Self {
    let Part {
      text,
      images,
      is_earlier,
      is_from_app,
    } = part;
    match (is_from_app, is_earlier) {
      (true, _) => Self::App { text },
      (false, true) => Self::Told { text, images },
      (false, false) => Self::Person { text, images },
    }
  }
}

pub fn written(instructions: &str, messages: &[Message], sees: bool, takes_parts: bool) -> Vec<Value> {
  let mut written = Vec::new();
  if !instructions.is_empty() {
    written.push(json!({"role": "system", "content": instructions}));
  }
  // In OpenAI's format only the person's messages can have pictures, so one from a tool waits here until every call has
  // its answer. Two messages of the person in a row become one, for the templates of some models do not take them. In it each
  // is a part of its own, unless the server has shown that it takes none.
  let mut parts = Vec::new();
  let mut said = 0;
  for message in messages {
    match message {
      Message::Person { text, images } | Message::Told { text, images } => {
        said += usize::from(matches!(message, Message::Person { .. }));
        if !text.is_empty() || images.is_empty() {
          parts.push(text_part(text));
        }
        parts.extend(images.iter().map(|image| match sees {
          true => image_part(image),
          false => text_part(&unseen(image)),
        }));
      }
      Message::App { text } => parts.push(text_part(text)),
      Message::Summary { text, last_said } => {
        let said = last_said
          .iter()
          .map(|said| format!("{SAID_LAST}\n\n<message>\n{said}\n</message>\n\n"));
        let said: String = said.collect();
        parts.push(text_part(&format!(
          "{SUMMED_UP}\n\n<summary>\n{text}\n</summary>\n\n{said}{GO_ON}"
        )));
      }
      Message::Model {
        text, reasoning, calls, ..
      } => {
        written.extend(person(std::mem::take(&mut parts), takes_parts && said > 1));
        said = 0;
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
      Message::Tool {
        call,
        text,
        images,
        omitted,
      } => {
        let mut text = text.clone();
        let (marker, images) = shown(images, *omitted);
        text += &marker;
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
  written.extend(person(parts, takes_parts && said > 1));
  written
}

/// A plain text if there is no picture, since not every server takes parts.
fn person(parts: Vec<Value>, stay_apart: bool) -> Option<Value> {
  if parts.is_empty() {
    return None;
  }
  let texts: Option<Vec<_>> = parts.iter().map(|part| part["text"].as_str()).collect();
  let content = match texts {
    Some(texts) if !stay_apart => texts.join("\n\n").into(),
    _ => Value::Array(parts),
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
