use std::path::Path;

use simpleharness_link::server::names_a_secret;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use url::{ParseError, form_urlencoded};

use crate::hidden::Covered;
pub use crate::hidden::{Hidden, MARK};
use crate::keys::Keys;
use crate::mcp::{Field, ServerPlace, Value};
use crate::secret::Secret;

pub struct Tail {
  hidden: Hidden,
  errors: Covered,
  /// The last line of stderr, which one of the other pipe must not get into.
  waiting: Vec<u8>,
  kept: Vec<u8>,
}

impl Tail {
  const KEPT: usize = 8 * 1024;

  pub fn new(hidden: Hidden) -> Self {
    Self {
      errors: Covered::new(hidden.clone()),
      hidden,
      waiting: Vec::new(),
      kept: Vec::new(),
    }
  }

  pub fn add(&mut self, piece: &[u8]) {
    self.waiting.extend(self.errors.add(piece));
    let ready = match self.waiting.iter().rposition(|byte| *byte == b'\n') {
      Some(end) => end + 1,
      // A line without an end does not fill the memory.
      None if self.waiting.len() > Self::KEPT => self.waiting.len(),
      None => 0,
    };
    self.kept.extend(self.waiting.drain(..ready));
    self.forget();
  }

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

  /// Nothing is added after it.
  pub fn text(&mut self) -> String {
    self.waiting.extend(self.errors.end());
    let all = [self.kept.as_slice(), &self.waiting].concat();
    let text = String::from_utf8_lossy(&all[all.len().saturating_sub(Self::KEPT)..]);
    // The first character may have been cut in two.
    text.trim_start_matches(char::REPLACEMENT_CHARACTER).trim().to_owned()
  }
}

#[derive(Clone, Copy)]
pub enum Kind {
  Header,
  Variable,
}

/// It blocks for a moment. The error names the field, never its value.
pub fn fill(kind: Kind, fields: &[Field], keys: &dyn Keys, hidden: &Hidden) -> Result<Vec<(String, Secret)>, Told> {
  fill_from(kind, fields, keys, hidden, |name| std::env::var(name).ok())
}

fn fill_from(
  kind: Kind,
  fields: &[Field],
  keys: &dyn Keys,
  hidden: &Hidden,
  variable: impl Fn(&str) -> Option<String>,
) -> Result<Vec<(String, Secret)>, Told> {
  let needs = |field: &Field, needed: String| match kind {
    Kind::Header => told!("server.header_needs", name = &field.name, needed),
    Kind::Variable => told!("server.variable_needs", name = &field.name, needed),
  };
  let value = |field: &Field| match &field.value {
    Value::Open(text) => filled(text, |name| {
      variable(name).inspect(|value| {
        // It says where something lies, and most errors name a path.
        if !Path::new(value).is_absolute() {
          hide(
            hidden,
            &Secret::new(value),
            names_a_secret(name) || names_a_secret(&field.name),
          );
        }
      })
    })
    .map(Secret::new)
    .map_err(|needed| needs(field, needed)),
    Value::Locked(key) => match keys.read(key) {
      Ok(Some(secret)) => {
        locked(&secret, hidden, names_a_secret(&field.name), &variable).map_err(|needed| needs(field, needed))
      }
      Ok(None) => Err(match kind {
        Kind::Header => told!("server.header_gone", name = &field.name),
        Kind::Variable => told!("server.variable_gone", name = &field.name),
      }),
      Err(error) => Err(match kind {
        Kind::Header => told!("server.header_not_read", name = &field.name, why = &error),
        Kind::Variable => told!("server.variable_not_read", name = &field.name, why = &error),
      }),
    },
  };
  fields
    .iter()
    .map(|field| Ok((field.name.clone(), value(field)?)))
    .collect()
}

/// It blocks for a moment. What it returns holds the locked values, so it goes to nobody but the server.
pub fn opened(place: &ServerPlace, keys: &dyn Keys, hidden: &Hidden) -> Result<ServerPlace, Told> {
  let mut opened = place.clone();
  opened
    .exchange_marks(|name| match keys.read(name) {
      Ok(Some(value)) => {
        hidden.add_credential(&value);
        // In an address it is written with escapes, and a server may repeat it without them.
        hidden.add_credential(&Secret::new(percent_decoded(value.reveal())));
        // Of a line for a shell it may repeat one word.
        for word in value.reveal().split_whitespace().filter(|word| !word.starts_with('-')) {
          hidden.in_failures().add(&Secret::new(word.trim_matches(['"', '\''])));
        }
        Ok(value.reveal().to_owned())
      }
      Ok(None) => Err(NotOpened(told!("server.value_gone"))),
      Err(error) => Err(NotOpened(told!("server.value_not_read", why = &error))),
    })
    .map_err(|NotOpened(why)| why)?;
  for secret in opened.secrets() {
    hidden.add_credential(&Secret::new(secret));
  }
  Ok(opened)
}

struct NotOpened(Told);

impl From<ParseError> for NotOpened {
  fn from(_: ParseError) -> Self {
    Self(told!("server.value_gone"))
  }
}

pub(crate) fn percent_decoded(text: &str) -> String {
  let pair = format!("a={}", text.replace('+', "%2B").replace('&', "%26"));
  let decoded = form_urlencoded::parse(pair.as_bytes()).next();
  decoded.map(|(_, text)| text.into_owned()).unwrap_or_default()
}

/// A server may repeat what a variable holds without the rest of the value, so that is hidden by itself as well.
fn locked(
  secret: &Secret,
  hidden: &Hidden,
  is_credential: bool,
  variable: impl Fn(&str) -> Option<String>,
) -> Result<Secret, String> {
  let read = |name: &str| {
    variable(name).inspect(|value| hide(hidden, &Secret::new(value), is_credential || names_a_secret(name)))
  };
  let secret = Secret::new(filled(secret.reveal(), read)?);
  hide(hidden, &secret, is_credential);
  Ok(secret)
}

fn hide(hidden: &Hidden, value: &Secret, is_credential: bool) {
  match is_credential {
    true => hidden.add_credential(value),
    false => hidden.add(value),
  }
}

/// The error is only the name of a variable that is not there.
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

  use super::{Hidden, Kind, Tail, fill_from, filled, locked};
  use crate::mcp::{Field, Value};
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
    assert_eq!(filled("${A}", |_| Some("${KEY}".into())).as_deref(), Ok("${KEY}"));
  }

  #[test]
  fn servers_fill_in_variables_in_a_locked_value_and_hide_them() {
    let variable = |name: &str| match name {
      "TOKEN" => Some("token-of-the-user".into()),
      "WORD" => Some("main".into()),
      _ => None,
    };
    let hidden = Hidden::default();
    let filled = locked(&Secret::new("key ${TOKEN}@${WORD} for $5 ${"), &hidden, false, variable).unwrap();
    assert_eq!(filled.reveal(), "key token-of-the-user@main for $5 ${");
    for (said, expected) in [
      ("It was key token-of-the-user@main for $5 ${.", "It was [hidden]."),
      ("token-of-the-user is not known", "[hidden] is not known"),
      ("the branch main", "the branch main"),
    ] {
      assert_eq!(hidden.text(said.into()), expected);
    }
    let missing = locked(&Secret::new("a-secret ${OTHER}"), &hidden, false, variable);
    assert_eq!(missing.unwrap_err(), "OTHER");
  }

  #[test]
  fn servers_hide_what_an_open_value_gets_from_a_variable() {
    struct None;
    impl crate::keys::Keys for None {
      fn read(&self, _: &str) -> std::io::Result<Option<Secret>> {
        unreachable!()
      }
      fn write(&self, _: &str, _: &Secret) -> std::io::Result<()> {
        unreachable!()
      }
      fn remove(&self, _: &str) -> std::io::Result<()> {
        unreachable!()
      }
    }
    let folder = std::env::temp_dir().display().to_string();
    let variable = |name: &str| match name {
      "TOKEN" => Some("token-of-the-user".to_owned()),
      _ => Some(folder.clone()),
    };
    let fields = ["Bearer ${TOKEN}", "${FOLDER}"].map(|text| Field {
      name: "A".into(),
      value: Value::Open(text.into()),
    });
    let hidden = Hidden::default();
    let filled = fill_from(Kind::Variable, &fields, &None, &hidden, variable).unwrap();
    assert_eq!(filled[0].1.reveal(), "Bearer token-of-the-user");
    assert_eq!(hidden.text("token-of-the-user?".into()), "[hidden]?");
    assert_eq!(hidden.text(folder.clone()), folder);
  }

  #[test]
  fn servers_hide_a_credential_of_any_shape_where_they_fail() {
    for (name, value, is_hidden) in [
      ("TOKEN", "12345678", true),
      ("TOKEN", "1234", true),
      ("DB_PASSWORD", "postgres", true),
      ("DATABASE", "12345678", true),
      ("LEVEL", "debug", false),
      ("PORT", "3000", false),
    ] {
      let hidden = Hidden::default();
      let text = "a ${IT}";
      let variable = |_: &str| Some(value.to_owned());
      locked(&Secret::new(text), &hidden, super::names_a_secret(name), variable).unwrap();
      let mut tail = Tail::new(hidden.in_failures());
      tail.add(format!("bad: {value}\n").as_bytes());
      assert_eq!(tail.text() == "bad: [hidden]", is_hidden, "{name} {}", tail.text());
      assert_eq!(hidden.text(value.into()), value, "an answer has no holes");
    }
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

    let stopped = self::hidden("Bearer a-key-with-a-stop.");
    for said in ["Bearer a-key-with-a-stop.", "Bearer a-key-with-a-stop"] {
      assert_eq!(stopped.text(said.into()), "[hidden]");
    }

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

  fn assert_hidden_wherever_it_is_cut(secret: &str, written: &str) {
    for cut in 0..=written.len() {
      let mut tail = Tail::new(hidden(secret));
      tail.add(&[&[b'-'; Tail::KEPT + 1000], &written.as_bytes()[..cut]].concat());
      tail.add(&[&written.as_bytes()[cut..], b" is wrong"].concat());
      let text = tail.text();
      assert_eq!(text.trim_start_matches('-'), "[hidden] is wrong", "{cut}");
    }
  }

  #[test]
  fn servers_hide_escaped_bytes_that_are_cut_in_a_line_without_an_end() {
    assert_hidden_wherever_it_is_cut(&"\u{fc}".repeat(10), &r"\xc3\xbc".repeat(10));
  }

  #[test]
  fn servers_hide_a_value_with_colours_that_is_cut_in_a_line_without_an_end() {
    let secret = "a-secret-of-some-length";
    let coloured: String = secret.chars().map(|c| format!("{c}\x1b[38;5;196m\x1b[1m")).collect();
    assert_hidden_wherever_it_is_cut(secret, coloured.trim_end_matches("\x1b[38;5;196m\x1b[1m"));
  }

  #[test]
  fn servers_hide_a_value_with_line_breaks_that_is_cut() {
    let secret = "a-secret-of-some-length";
    let broken: Vec<_> = secret.split_inclusive('-').collect();
    for ends in ["\r\n", "\r\n                    "] {
      assert_hidden_wherever_it_is_cut(secret, &broken.join(ends));
    }
  }

  #[test]
  fn servers_hide_the_rest_of_an_abbreviated_value_that_they_end_with() {
    for written in ["abc-...1234567a\n", "abc-...1234\n567a\n", "abc-...1234567a"] {
      for cut in 0..=written.len() {
        let mut tail = Tail::new(hidden("abc-1234567a"));
        tail.add(&written.as_bytes()[..cut]);
        tail.add(&written.as_bytes()[cut..]);
        assert_eq!(tail.text(), "[hidden]...[hidden]", "{written:?} {cut}");
      }
    }
  }

  #[test]
  fn servers_that_never_end_a_line_do_not_fill_the_memory() {
    let mut tail = Tail::new(hidden("a-secret-of-some-length"));
    for _ in 0..200 {
      tail.add(&[b'-'; 1000]);
      assert!(tail.waiting.len() <= Tail::KEPT && tail.kept.len() <= Tail::KEPT);
    }
    assert_eq!(tail.text().len(), Tail::KEPT);
  }
}
