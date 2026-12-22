//! The headers and variables a person has set for a server: filled in when they are needed, and hidden wherever the
//! server repeats them.

use std::sync::{Arc, PoisonError, RwLock};

use serde_json::Value as Json;

use crate::keys::Keys;
use crate::mcp::{Field, Value};
use crate::secret::Secret;

const MARK: &str = "[hidden]";
/// In bytes. To hide what is shorter would tear holes into every answer, and it could be guessed anyway.
const SHORTEST: usize = 4;

/// What nobody gets to see: the locked values of one server, and the tokens of its sign-in.
///
/// It has no `Debug`, so that it cannot show them itself.
#[derive(Clone, Default)]
pub struct Hidden(Arc<RwLock<Vec<String>>>);

impl Hidden {
  pub fn add(&self, secret: &Secret) {
    let whole = secret.reveal().trim();
    // A server repeats the key and not the `Bearer` before it, and of a key file maybe one line.
    let after_scheme = whole.split_once(' ').map(|(_, key)| key.trim());
    let lines = whole.lines().map(str::trim).filter(|line| line.len() >= 16);
    let forms = [whole].into_iter().chain(after_scheme).chain(lines);

    let mut hidden = self.0.write().unwrap_or_else(PoisonError::into_inner);
    for form in forms.filter(|form| form.len() >= SHORTEST).flat_map(written) {
      if !hidden.contains(&form) {
        hidden.push(form);
      }
    }
    // Where one is a part of another, the longer one goes first and leaves no rest.
    hidden.sort_by_key(|form| std::cmp::Reverse(form.len()));
  }

  pub fn text(&self, mut text: String) -> String {
    for form in self.forms().iter() {
      if text.contains(form.as_str()) {
        text = text.replace(form, MARK);
      }
    }
    text
  }

  /// In every text of a message, also in the names of its fields. A key of digits only may come back as a number.
  pub fn json(&self, value: &mut Json) {
    if self.forms().is_empty() {
      return;
    }
    match value {
      Json::String(text) => *text = self.text(std::mem::take(text)),
      Json::Array(values) => values.iter_mut().for_each(|value| self.json(value)),
      Json::Object(fields) => {
        *fields = std::mem::take(fields)
          .into_iter()
          .map(|(name, mut value)| {
            self.json(&mut value);
            (self.text(name), value)
          })
          .collect();
      }
      Json::Number(number) => {
        let number = number.to_string();
        if self.forms().contains(&number) {
          *value = MARK.into();
        }
      }
      Json::Null | Json::Bool(_) => {}
    }
  }

  fn bytes(&self, bytes: &mut Vec<u8>) {
    for form in self.forms().iter().map(String::as_bytes) {
      let mut from = 0;
      while let Some(at) = bytes[from..].windows(form.len()).position(|piece| piece == form) {
        let at = from + at;
        bytes.splice(at..at + form.len(), MARK.bytes());
        from = at + MARK.len();
      }
    }
  }

  fn longest(&self) -> usize {
    self.forms().first().map_or(0, String::len)
  }

  fn forms(&self) -> std::sync::RwLockReadGuard<'_, Vec<String>> {
    self.0.read().unwrap_or_else(PoisonError::into_inner)
  }
}

/// As it is, and as it looks inside JSON and in an address. A server that tells what it was sent does it in one of these.
fn written(form: &str) -> [String; 4] {
  let json = Json::from(form).to_string();
  let json = json[1..json.len() - 1].to_owned();
  // As PHP writes it.
  let slashed = json.replace('/', "\\/");
  let address = url::form_urlencoded::byte_serialize(form.as_bytes()).collect();
  [form.to_owned(), json, slashed, address]
}

/// The end of what a program writes, with nothing in it that is hidden.
pub struct Tail {
  hidden: Hidden,
  /// Long enough to be the beginning of something hidden, whose rest comes with the next piece.
  waiting: Vec<u8>,
  kept: Vec<u8>,
}

impl Tail {
  const KEPT: usize = 8 * 1024;

  pub fn new(hidden: Hidden) -> Self {
    Self {
      hidden,
      waiting: Vec::new(),
      kept: Vec::new(),
    }
  }

  pub fn add(&mut self, piece: &[u8]) {
    self.waiting.extend_from_slice(piece);
    self.hidden.bytes(&mut self.waiting);
    let ready = self.waiting.len().saturating_sub(self.hidden.longest());
    self.kept.extend(self.waiting.drain(..ready));
    self.kept.drain(..self.kept.len().saturating_sub(Self::KEPT));
  }

  pub fn text(&self) -> String {
    let all = [self.kept.as_slice(), &self.waiting].concat();
    let text = String::from_utf8_lossy(&all);
    // The first character may have been cut in two.
    text.trim_start_matches(char::REPLACEMENT_CHARACTER).trim().to_owned()
  }
}

/// The values of these headers or variables; `kind` says which of them they are. It blocks for a moment. The error is for
/// the person and names the field, never its value.
pub fn fill(kind: &str, fields: &[Field], keys: &dyn Keys, hidden: &Hidden) -> Result<Vec<(String, Secret)>, String> {
  let value = |field: &Field| match &field.value {
    Value::Open(text) => filled(text, |name| std::env::var(name).ok())
      .map(Secret::new)
      .map_err(|name| {
        format!(
          "The {kind} `{}` needs the variable `{name}`, which is not set.",
          field.name
        )
      }),
    Value::Locked(key) => match keys.read(key) {
      Ok(Some(secret)) => {
        hidden.add(&secret);
        Ok(secret)
      }
      Ok(None) => Err(format!(
        "The locked value of the {kind} `{}` is gone. Set it again.",
        field.name
      )),
      Err(error) => Err(format!(
        "The locked value of the {kind} `{}` cannot be read: {error}.",
        field.name
      )),
    },
  };
  fields
    .iter()
    .map(|field| Ok((field.name.clone(), value(field)?)))
    .collect()
}

/// Puts variables in for `${NAME}`. The error is the name of one that is not there.
fn filled(text: &str, variable: impl Fn(&str) -> Option<String>) -> Result<String, String> {
  let mut filled = String::new();
  let mut rest = text;
  while let Some((before, after)) = rest.split_once("${") {
    filled.push_str(before);
    let named = after.split_once('}').filter(|(name, _)| is_name(name));
    let Some((name, after)) = named else {
      filled.push_str("${");
      rest = after;
      continue;
    };
    filled.push_str(&variable(name).ok_or(name)?);
    rest = after;
  }
  filled.push_str(rest);
  Ok(filled)
}

fn is_name(name: &str) -> bool {
  // `ProgramFiles(x86)` is one too.
  let allowed = |c: char| c.is_alphanumeric() || "_()".contains(c);
  !name.is_empty() && name.chars().all(allowed)
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::{Hidden, Tail, filled};
  use crate::secret::Secret;

  fn hidden(secret: &str) -> Hidden {
    let hidden = Hidden::default();
    hidden.add(&Secret::new(secret));
    hidden
  }

  #[test]
  fn servers_fill_in_variables() {
    let variable = |name: &str| (name == "KEY" || name == "ProgramFiles(x86)").then(|| format!("<{name}>"));
    for (text, expected) in [
      ("Bearer ${KEY}", "Bearer <KEY>"),
      ("${KEY}${KEY}-${ProgramFiles(x86)}", "<KEY><KEY>-<ProgramFiles(x86)>"),
      ("$KEY ${} ${a b} ${KEY", "$KEY ${} ${a b} ${KEY"),
      ("${${KEY}", "${<KEY>"),
    ] {
      assert_eq!(filled(text, variable).as_deref(), Ok(expected));
    }
    assert_eq!(filled("${KEY} ${OTHER}", variable), Err("OTHER".into()));
    // What a variable holds is not filled in once more.
    assert_eq!(filled("${A}", |_| Some("${KEY}".into())).as_deref(), Ok("${KEY}"));
  }

  #[test]
  fn servers_hide_a_value_in_all_its_forms() {
    let hidden = hidden("Bearer key/of \"mine\"\n");
    hidden.add(&Secret::new("abc"));
    hidden.add(&Secret::new("123456"));
    let mut message = json!({"a key/of \"mine\"": ["Bearer key/of \"mine\"", {"n": 1, "abc": "abc"}, 123456]});
    hidden.json(&mut message);
    assert_eq!(
      message,
      json!({"a [hidden]": ["[hidden]", {"n": 1, "abc": "abc"}, "[hidden]"]})
    );

    let quoted = r#"{"key":"key\/of \"mine\""} key/of \"mine\" ?k=key%2Fof+%22mine%22"#;
    assert_eq!(hidden.text(quoted.into()), r#"{"key":"[hidden]"} [hidden] ?k=[hidden]"#);

    let lines = self::hidden("-----BEGIN KEY-----\nfirst-line-of-the-key\nshort\n-----END KEY-----");
    assert_eq!(lines.text("  first-line-of-the-key, short".into()), "  [hidden], short");
  }

  #[test]
  fn servers_hide_a_value_that_comes_in_pieces() {
    let secret = "a-secret-of-some-length";
    for size in 1..40 {
      let mut tail = Tail::new(hidden(secret));
      let written = format!("one {secret} two {secret}{secret} \u{fc}ber");
      written.as_bytes().chunks(size).for_each(|piece| tail.add(piece));
      assert_eq!(tail.text(), "one [hidden] two [hidden][hidden] \u{fc}ber");
    }
  }

  #[test]
  fn servers_keep_the_end_of_what_was_written_and_no_half_secret() {
    let secret = "s".repeat(3000);
    let mut tail = Tail::new(hidden(&secret));
    for _ in 0..50 {
      tail.add(format!("line \u{fc} {secret}\n").as_bytes());
    }
    tail.add(b"the end");
    let text = tail.text();
    assert!(text.ends_with("line \u{fc} [hidden]\nthe end"), "{text}");
    assert!(!text.contains("ss") && text.len() <= 12 * 1024);
  }
}
