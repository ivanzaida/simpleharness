//! The headers and variables a person has set for a server: filled in when they are needed, and hidden where the server
//! repeats them.

use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use serde_json::Value as Json;

use crate::keys::Keys;
use crate::mcp::{Field, Value};
use crate::secret::Secret;

pub const MARK: &str = "[hidden]";
/// In bytes. What is so long is a key.
const KEY: usize = 12;
/// In bytes, of a shorter value that is no plain word either.
const SHORTEST: usize = 6;
/// In bytes, of the beginning of a value at the place where a text was cut.
const SHORTEST_PIECE: usize = 4;

/// What nobody gets to read: the locked values of one server, and the tokens of its sign-in.
///
/// It hides them in texts. A name or an address stays as it is, for with something else in it nobody could use it; who has
/// one asks [`Self::is_in`] whether it may be shown.
///
/// It has no `Debug`, so that it cannot show them itself.
#[derive(Clone, Default)]
pub struct Hidden(Arc<RwLock<Vec<Form>>>);

/// One way to write a value.
struct Form {
  text: String,
  /// The value is a [`KEY`], however long this way of writing it is.
  is_key: bool,
}

impl Hidden {
  pub fn add(&self, secret: &Secret) {
    let whole = secret.reveal().trim();
    // A server repeats the key and not the `Bearer` before it, and of a key file maybe one line. `-----BEGIN PRIVATE KEY-----`
    // is in every such file, and tools are described with it.
    let after_scheme = whole.split_once(' ').map(|(_, key)| key.trim());
    let lines = whole.lines().map(str::trim);
    let lines = lines.filter(|line| line.len() >= 16 && !line.starts_with("-----"));
    let values = [whole].into_iter().chain(after_scheme).chain(lines);

    let mut forms = self.0.write().unwrap_or_else(PoisonError::into_inner);
    for value in values.filter(|value| hides_something(value)) {
      let is_key = value.len() >= KEY;
      for text in written(value) {
        match forms.iter_mut().find(|form| form.text == text) {
          Some(known) => known.is_key |= is_key,
          None => forms.push(Form { text, is_key }),
        }
      }
    }
    // Where one is a part of another, the longer one goes first and leaves no rest.
    forms.sort_by_key(|form| std::cmp::Reverse(form.text.len()));
  }

  pub fn text(&self, mut text: String) -> String {
    for form in self.forms().iter() {
      if text.contains(&form.text) {
        text = text.replace(&form.text, MARK);
      }
    }
    text
  }

  /// In a text that somebody has cut, maybe in the middle of a value. What is there of that goes too.
  pub fn cut_text(&self, text: &str) -> String {
    let mut text = self.text(text.to_owned());
    let begun = |Form { text: form, .. }: &Form| {
      let mut ends = (SHORTEST_PIECE..form.len())
        .rev()
        .filter(|end| form.is_char_boundary(*end));
      ends.find(|end| text.ends_with(&form[..*end]))
    };
    let begun = self.forms().iter().filter_map(begun).max();
    text.truncate(text.len() - begun.unwrap_or_default());
    text
  }

  /// In every text of some data, also in the names of its fields. A key of digits only may come back as a number.
  pub fn json(&self, value: &mut Json) {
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
        if self.has_key(&number.to_string()) {
          *value = MARK.into();
        }
      }
      Json::Null | Json::Bool(_) => {}
    }
  }

  /// Whether a key stands in here. A shorter value does not count: it could be there by chance, and be guessed.
  pub fn has_key(&self, text: &str) -> bool {
    self.forms().iter().any(|form| form.is_key && text.contains(&form.text))
  }

  /// The same for all texts of some data and the names of its fields.
  pub fn is_in(&self, value: &Json) -> bool {
    match value {
      Json::String(text) => self.has_key(text),
      Json::Array(values) => values.iter().any(|value| self.is_in(value)),
      Json::Object(fields) => fields
        .iter()
        .any(|(name, value)| self.has_key(name) || self.is_in(value)),
      Json::Number(number) => self.has_key(&number.to_string()),
      Json::Null | Json::Bool(_) => false,
    }
  }

  fn bytes(&self, bytes: &mut Vec<u8>) {
    for form in self.forms().iter().map(|form| form.text.as_bytes()) {
      let mut from = 0;
      while let Some(at) = bytes[from..].windows(form.len()).position(|piece| piece == form) {
        let at = from + at;
        bytes.splice(at..at + form.len(), MARK.bytes());
        from = at + MARK.len();
      }
    }
  }

  fn longest(&self) -> usize {
    self.forms().first().map_or(0, |form| form.text.len())
  }

  fn forms(&self) -> RwLockReadGuard<'_, Vec<Form>> {
    self.0.read().unwrap_or_else(PoisonError::into_inner)
  }
}

/// Tables, folders and tools are called `test` or `postgres`. To hide such a word would tear holes into every answer, and
/// anybody could guess it.
fn hides_something(value: &str) -> bool {
  let is_mixed =
    value.contains(char::is_alphabetic) && value.contains(|c: char| !c.is_alphabetic() && !c.is_whitespace());
  value.len() >= KEY || value.len() >= SHORTEST && is_mixed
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

/// The end of what a program writes, with nothing in it that is hidden. It comes through two pipes, and a line of one never
/// gets into the middle of a line of the other: a hidden value that is torn in two would not be known any more.
pub struct Tail {
  hidden: Hidden,
  /// Of stderr the line that has no end yet, and what is long enough to be the beginning of something hidden. The rest
  /// comes with the next piece.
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

  /// Of stderr, where a piece can end anywhere.
  pub fn add(&mut self, piece: &[u8]) {
    self.waiting.extend_from_slice(piece);
    self.hidden.bytes(&mut self.waiting);
    let safe = self.waiting.len().saturating_sub(self.hidden.longest());
    let ready = match self.waiting[..safe].iter().rposition(|byte| *byte == b'\n') {
      Some(end) => end + 1,
      // A line without an end does not fill the memory.
      None if self.waiting.len() > Self::KEPT => safe,
      None => 0,
    };
    self.kept.extend(self.waiting.drain(..ready));
    self.forget();
  }

  /// A whole line of stdout.
  pub fn add_line(&mut self, line: &[u8]) {
    let mut line = line.to_vec();
    self.hidden.bytes(&mut line);
    self.kept.extend(line);
    if !self.kept.ends_with(b"\n") {
      self.kept.push(b'\n');
    }
    self.forget();
  }

  fn forget(&mut self) {
    self.kept.drain(..self.kept.len().saturating_sub(Self::KEPT));
  }

  pub fn text(&self) -> String {
    let all = [self.kept.as_slice(), &self.waiting].concat();
    let text = String::from_utf8_lossy(&all[all.len().saturating_sub(Self::KEPT)..]);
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
    hidden.add(&Secret::new("123456789012"));
    let mut message =
      json!({"a key/of \"mine\"": ["Bearer key/of \"mine\"", {"n": 1, "abc": "abc"}, 123456789012_u64]});
    assert!(hidden.is_in(&message["a key/of \"mine\""]) && hidden.is_in(&json!({"Bearer key/of \"mine\"": 1})));
    hidden.json(&mut message);
    assert_eq!(
      message,
      json!({"a [hidden]": ["[hidden]", {"n": 1, "abc": "abc"}, "[hidden]"]})
    );
    assert!(!hidden.is_in(&message));

    let quoted = r#"{"key":"key\/of \"mine\""} key/of \"mine\" ?k=key%2Fof+%22mine%22"#;
    assert_eq!(hidden.text(quoted.into()), r#"{"key":"[hidden]"} [hidden] ?k=[hidden]"#);

    let lines = self::hidden("-----BEGIN KEY-----\nfirst-line-of-the-key\nshort\n-----END KEY-----");
    assert_eq!(lines.text("  first-line-of-the-key, short".into()), "  [hidden], short");
    for line in ["Begins with -----BEGIN KEY-----", "and ends with -----END KEY-----"] {
      assert_eq!((lines.text(line.into()), lines.has_key(line)), (line.into(), false));
    }
  }

  #[test]
  fn servers_hide_no_plain_words() {
    let shown = |value: &str| hidden(value).text(format!("<{value}>")) == format!("<{value}>");
    for word in [
      "test",
      "postgres",
      "a-b1",
      "123456",
      "2025-11-25",
      "Bearer test",
      "\u{fc}ber\u{fc}ber",
    ] {
      assert!(shown(word), "{word}");
    }
    for value in ["abc123", "db-one", "p\u{e4}ss-1", "123456789012", "administrator"] {
      assert!(!shown(value), "{value}");
    }
    // Only a long one keeps a name from being shown, and a short one does not get long by being written in another way.
    assert!(hidden("administrator").has_key("ask_administrator"));
    let short = hidden("a/b/c/d/1");
    assert_eq!(short.text("?k=a%2Fb%2Fc%2Fd%2F1".into()), "?k=[hidden]");
    assert!(!short.has_key("?k=a%2Fb%2Fc%2Fd%2F1"));
    short.add(&Secret::new("a%2Fb%2Fc%2Fd%2F1"));
    assert!(short.has_key("?k=a%2Fb%2Fc%2Fd%2F1"));
  }

  #[test]
  fn servers_hide_what_is_left_of_a_value_that_was_cut() {
    let hidden = hidden("a-key-of-some-length");
    assert_eq!(hidden.cut_text("a-key-of-some-length and a-key-of-so"), "[hidden] and ");
    assert_eq!(hidden.cut_text("nothing of a-ke"), "nothing of ");
    assert_eq!(hidden.cut_text("nothing of a-k"), "nothing of a-k");
  }

  #[test]
  fn servers_hide_a_value_when_the_other_pipe_speaks_in_the_middle_of_it() {
    let mut tail = Tail::new(hidden("a-secret-of-some-length"));
    tail.add(b"first\nthis program does not take the key a-secret-");
    tail.add_line(b"Hello, a-secret-of-some-length");
    tail.add(b"of-some-length, sorry\n");
    assert_eq!(
      tail.text(),
      "first\nHello, [hidden]\nthis program does not take the key [hidden], sorry"
    );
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
