//! The headers and variables a person has set for a server: filled in when they are needed, and hidden wherever the
//! server repeats them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};

use serde_json::Value as Json;

use crate::keys::Keys;
use crate::mcp::{Field, Value};
use crate::secret::Secret;

const MARK: &str = "[hidden]";
/// In bytes. To hide what is shorter would tear holes into every answer, and it could be guessed anyway.
const SHORTEST: usize = 4;
/// In bytes. What is so long is a key: no ordinary word, no part of the protocol, and nothing that stands in the base64 of a
/// picture by chance.
const KEY: usize = 12;

/// What nobody gets to see: the locked values of one server, and the tokens of its sign-in.
///
/// Only the server itself gets them back. A locked value may be an ordinary word, which the server also uses in the names
/// of its tools and in its addresses. Everybody else knows those with `[hidden]` in them, and here is what they were.
///
/// It has no `Debug`, so that it cannot show them itself.
#[derive(Clone, Default)]
pub struct Hidden(Arc<Kept>);

#[derive(Default)]
struct Kept {
  /// The longest first.
  forms: RwLock<Vec<String>>,
  /// Of tools and documents, and the marks of pages.
  names: Known,
  /// The beginnings of addresses that have to be filled in.
  starts: Known,
  /// The names of a tool's arguments, and the values to choose from.
  arguments: Known,
}

/// What the server has said, by what is shown of it.
type Known = Mutex<HashMap<String, String>>;

impl Hidden {
  pub fn add(&self, secret: &Secret) {
    let whole = secret.reveal().trim();
    // A server repeats the key and not the `Bearer` before it, and of a key file maybe one line.
    let after_scheme = whole.split_once(' ').map(|(_, key)| key.trim());
    let lines = whole.lines().map(str::trim).filter(|line| line.len() >= 16);
    let forms = [whole].into_iter().chain(after_scheme).chain(lines);

    let mut hidden = self.0.forms.write().unwrap_or_else(PoisonError::into_inner);
    for form in forms.filter(|form| form.len() >= SHORTEST).flat_map(written) {
      if !hidden.contains(&form) {
        hidden.push(form);
      }
    }
    // Where one is a part of another, the longer one goes first and leaves no rest.
    hidden.sort_by_key(|form| std::cmp::Reverse(form.len()));
  }

  pub fn text(&self, text: String) -> String {
    marked(text, &self.forms(), MARK)
  }

  /// In a text that somebody has cut, maybe in the middle of a value. What is there of that goes too.
  pub fn cut_text(&self, text: &str) -> String {
    let mut text = self.text(text.to_owned());
    let begun = |form: &String| {
      let mut ends = (SHORTEST..form.len()).rev().filter(|end| form.is_char_boundary(*end));
      ends.find(|end| text.ends_with(&form[..*end]))
    };
    let begun = self.forms().iter().filter_map(begun).max();
    text.truncate(text.len() - begun.unwrap_or_default());
    text
  }

  /// Only keys, and no words: for base64 and for the names of the protocol's fields, which would break without them.
  pub fn keys(&self, text: String) -> String {
    let forms = self.forms();
    let keys = forms.partition_point(|form| form.len() >= KEY);
    marked(text, &forms[..keys], MARK)
  }

  pub fn has_key(&self, text: &str) -> bool {
    let forms = self.forms();
    forms
      .iter()
      .take_while(|form| form.len() >= KEY)
      .any(|key| text.contains(key.as_str()))
  }

  /// In a name that the server gets back: [`Self::real_name`] knows it again.
  pub fn name(&self, name: &str) -> String {
    self.remember(name, &self.0.names)
  }

  /// In an address that somebody fills in at each `{`, before [`Self::real_address`] knows it again.
  pub fn template(&self, template: &str) -> String {
    let (start, rest) = template.split_at(template.find('{').unwrap_or(template.len()));
    self.remember(start, &self.0.starts) + &self.text(rest.to_owned())
  }

  pub fn real_name(&self, shown: &str) -> String {
    let known = known(&self.0.names);
    known.get(shown).map_or(shown, String::as_str).to_owned()
  }

  /// Only what the server has said itself is put back, and only where it stood. Otherwise a document could talk an agent
  /// into sending the value somewhere else.
  pub fn real_address(&self, shown: &str) -> String {
    let starts = known(&self.0.starts);
    let filled_in = || {
      let starts = starts.iter().filter(|(start, _)| shown.starts_with(start.as_str()));
      let (start, real) = starts.max_by_key(|(start, _)| start.len())?;
      Some(format!("{real}{}", &shown[start.len()..]))
    };
    match known(&self.0.names).get(shown) {
      Some(real) => real.clone(),
      None => filled_in().unwrap_or_else(|| shown.to_owned()),
    }
  }

  /// Puts back the names of arguments, and the values that the server has given to choose from.
  pub fn real_arguments(&self, arguments: &mut Json) {
    let known = known(&self.0.arguments);
    if !known.is_empty() {
      put_back(arguments, &known);
    }
  }

  /// Two names that differ only in what is hidden stay two.
  fn remember(&self, text: &str, all: &Known) -> String {
    let forms = self.forms();
    if !forms.iter().any(|form| text.contains(form.as_str())) {
      return text.to_owned();
    }
    let mut known = known(all);
    let mut mark = MARK.to_owned();
    let mut number = 1;
    loop {
      let shown = marked(text.to_owned(), &forms, &mark);
      if known.entry(shown.clone()).or_insert_with(|| text.to_owned()) == text {
        return shown;
      }
      number += 1;
      mark = format!("[hidden {number}]");
    }
  }

  /// A key is not put back: an agent that writes `[hidden]` into any other argument would send it to anybody.
  fn argument(&self, name: &str) -> String {
    match self.has_key(name) {
      true => self.text(name.to_owned()),
      false => self.remember(name, &self.0.arguments),
    }
  }

  /// In a JSON schema. What is a word of the schema itself stays, for no API takes one without them.
  pub fn schema(&self, schema: &mut Json) {
    let argument = |name: &mut Json| match name {
      Json::String(name) => *name = self.argument(name),
      other => self.json(other),
    };
    let fields = match schema {
      Json::Object(fields) => fields,
      Json::Array(schemas) => return schemas.iter_mut().for_each(|schema| self.schema(schema)),
      Json::String(text) => return *text = self.text(std::mem::take(text)),
      Json::Number(_) | Json::Bool(_) | Json::Null => return,
    };
    for (word, value) in fields {
      match (word.as_str(), value) {
        ("type" | "format" | "$schema", _) => {}
        (
          "properties" | "patternProperties" | "dependentRequired" | "dependentSchemas" | "$defs" | "definitions",
          Json::Object(named),
        ) => {
          let hide = |(name, mut value): (String, Json)| {
            self.schema(&mut value);
            (self.argument(&name), value)
          };
          *named = std::mem::take(named).into_iter().map(hide).collect();
        }
        ("required" | "enum", Json::Array(names)) => names.iter_mut().for_each(argument),
        ("const", value) => argument(value),
        // Nobody chooses these, so they are not put back.
        ("default" | "examples", value) => self.json(value),
        (_, value) => self.schema(value),
      }
    }
  }

  /// In every text of some data, also in the names of its fields. A key of digits only may come back as a number.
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

  fn forms(&self) -> RwLockReadGuard<'_, Vec<String>> {
    self.0.forms.read().unwrap_or_else(PoisonError::into_inner)
  }
}

fn known(known: &Known) -> MutexGuard<'_, HashMap<String, String>> {
  known.lock().unwrap_or_else(PoisonError::into_inner)
}

fn marked(mut text: String, forms: &[String], mark: &str) -> String {
  for form in forms {
    if text.contains(form.as_str()) {
      text = text.replace(form, mark);
    }
  }
  text
}

fn put_back(value: &mut Json, known: &HashMap<String, String>) {
  match value {
    Json::String(text) => {
      if let Some(real) = known.get(text) {
        text.clone_from(real);
      }
    }
    Json::Array(values) => values.iter_mut().for_each(|value| put_back(value, known)),
    Json::Object(fields) => {
      *fields = std::mem::take(fields)
        .into_iter()
        .map(|(name, mut value)| {
          put_back(&mut value, known);
          (known.get(&name).cloned().unwrap_or(name), value)
        })
        .collect();
    }
    Json::Number(_) | Json::Bool(_) | Json::Null => {}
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
  fn servers_get_back_what_they_have_said_and_nobody_else_sees_it() {
    let hidden = hidden("test");
    hidden.add(&Secret::new("prod"));
    hidden.add(&Secret::new("a-key-of-some-length"));
    // Two that would look the same.
    let shown = ["test_query", "prod_query", "test_query", "query"].map(|name| hidden.name(name));
    assert_eq!(shown, ["[hidden]_query", "[hidden 2]_query", "[hidden]_query", "query"]);
    assert_eq!(hidden.real_name("[hidden]_query"), "test_query");
    assert_eq!(hidden.real_name("[hidden 2]_query"), "prod_query");
    assert_eq!(hidden.real_name("query"), "query");

    assert_eq!(hidden.name("db://test/1"), "db://[hidden]/1");
    assert_eq!(
      hidden.template("db://test/{table}?in=prod"),
      "db://[hidden]/{table}?in=[hidden]"
    );
    for (shown, real) in [
      ("db://[hidden]/1", "db://test/1"),
      ("db://[hidden]/users", "db://test/users"),
      // The server has never said this.
      ("http://elsewhere/[hidden]", "http://elsewhere/[hidden]"),
      ("db://other/[hidden]", "db://other/[hidden]"),
    ] {
      assert_eq!(hidden.real_address(shown), real);
    }
  }

  #[test]
  fn servers_have_schemas_that_stay_schemas() {
    let hidden = hidden("test");
    for word in [
      "type",
      "string",
      "object",
      "properties",
      "required",
      "4000",
      "a-key-of-some-length",
    ] {
      hidden.add(&Secret::new(word));
    }
    let mut schema = json!({
      "$schema": "http://json-schema.org/draft-07/schema#",
      "type": "object",
      "properties": {
        "test": {"type": ["string", "null"], "maxLength": 4000, "description": "Not a string."},
        "place": {"enum": ["test", "live"], "default": "test"},
        "x-a-key-of-some-length": {"default": 4000},
      },
      "required": ["test"],
    });
    hidden.schema(&mut schema);
    assert_eq!(
      schema,
      json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "type": "object",
        "properties": {
          "[hidden]": {"type": ["string", "null"], "maxLength": 4000, "description": "Not a [hidden]."},
          "place": {"enum": ["[hidden]", "live"], "default": "[hidden]"},
          "x-[hidden]": {"default": "[hidden]"},
        },
        "required": ["[hidden]"],
      })
    );
    let mut arguments = json!({"[hidden]": "of [hidden]", "place": "[hidden]", "x-[hidden]": 1});
    hidden.real_arguments(&mut arguments);
    // A key is never put into an argument.
    assert_eq!(
      arguments,
      json!({"test": "of [hidden]", "place": "test", "x-[hidden]": 1})
    );
  }

  #[test]
  fn servers_hide_what_is_left_of_a_value_that_was_cut() {
    let hidden = hidden("a-key-of-some-length");
    assert_eq!(hidden.cut_text("a-key-of-some-length and a-key-of-so"), "[hidden] and ");
    assert_eq!(hidden.cut_text("nothing of a-ke"), "nothing of ");
    assert_eq!(hidden.cut_text("nothing of a-k"), "nothing of a-k");
    // In a picture stands only what is long.
    hidden.add(&Secret::new("iVBO"));
    assert_eq!(hidden.keys("iVBORw0KGgo=".into()), "iVBORw0KGgo=");
    assert_eq!(hidden.keys("iVBOa-key-of-some-length".into()), "iVBO[hidden]");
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
