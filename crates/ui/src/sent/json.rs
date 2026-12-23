use std::borrow::Cow;
use std::iter;

use serde_json::Value;

pub(crate) fn said(sent: &Value) -> String {
  match sent {
    Value::Null => String::new(),
    Value::Object(sent) if sent.is_empty() => String::new(),
    Value::String(sent) => sent.clone(),
    sent => serde_json::to_string_pretty(sent).unwrap_or_else(|_| sent.to_string()),
  }
}

/// Only the room between its parts changes: what it says stays in its order, and a long number keeps all its digits.
/// What is no JSON stays as it is.
pub(crate) fn indented(text: &str) -> Cow<'_, str> {
  let (json, rest) = match text.rfind("\n\n[") {
    Some(at) if text.ends_with(']') && !is_json(text) => text.split_at(at),
    _ => (text, ""),
  };
  match json.trim_start().starts_with(['{', '[']) && is_json(json) {
    true => Cow::Owned(with_room(json) + rest),
    false => Cow::Borrowed(text),
  }
}

/// Also if its end is missing, for the runner cuts what is too long.
fn is_json(text: &str) -> bool {
  match serde_json::from_str::<Value>(text) {
    Ok(_) => true,
    Err(error) => error.is_eof(),
  }
}

fn with_room(json: &str) -> String {
  let mut indented = String::with_capacity(json.len() * 2);
  let mut deep = 0;
  let mut last = None;
  let (mut in_text, mut is_escaped) = (false, false);
  for char in json.chars() {
    if in_text {
      indented.push(char);
      in_text = is_escaped || char != '"';
      is_escaped = char == '\\' && !is_escaped;
      continue;
    }
    if char.is_ascii_whitespace() {
      continue;
    }
    let (opens, closes) = (matches!(last, Some('{' | '[')), matches!(char, '}' | ']'));
    deep = if closes { usize::saturating_sub(deep, 1) } else { deep };
    if opens != closes || last == Some(',') {
      indented.push('\n');
      indented.extend(iter::repeat_n("  ", deep));
    }
    indented.push(char);
    match char {
      '{' | '[' => deep += 1,
      ':' => indented.push(' '),
      '"' => in_text = true,
      _ => {}
    }
    last = Some(char);
  }
  indented
}
