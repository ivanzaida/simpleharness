use std::collections::BTreeSet;

const FOR_NOBODY: [&str; 24] = [
  "assert!",
  "assert_eq!",
  "assert_ne!",
  "contains",
  "debug!",
  "debug_assert!",
  "ends_with",
  "error!",
  "expect",
  "id",
  "info!",
  "key",
  "matches!",
  "panic!",
  "part",
  "rsplit_once",
  "split_once",
  "starts_with",
  "strip_prefix",
  "strip_suffix",
  "trace!",
  "unreachable!",
  "var_os",
  "warn!",
];

/// One word in small letters is most often a name in the code. Here it is a text.
const SHOWN_BY: [&str; 8] = [
  "count",
  "format!",
  "item",
  "main",
  "plain",
  "tip",
  "Text::new",
  "words::count",
];
const SHOWN_ONCE_IT_IS: [&str; 3] = ["into", "to_owned", "to_string"];

const READ_ALOUD: [&str; 5] = [
  "a11y_description",
  "a11y_disabled_reason",
  "a11y_name",
  "a11y_roledescription",
  "a11y_valuetext",
];

const TAKES_A_KEY: [&str; 5] = ["t", "t_args", "t_count", "t_count_args", "t_parts"];
const WAITS_FOR_EVER: [&str; 5] = ["Effect::new", "Memo::new", "memo", "on_effect", "watch"];

#[derive(Default)]
pub(super) struct Found<'s> {
  pub texts: Vec<(usize, &'s str)>,
  pub keys: Vec<Key<'s>>,
}

pub(super) struct Key<'s> {
  pub line: usize,
  pub key: &'s str,
  pub taken_by: Option<String>,
  pub is_in_a_memo: bool,
}

impl<'s> Found<'s> {
  pub fn in_source(source: &'s str, files: &BTreeSet<&str>) -> Self {
    let tokens = without_attributes_and_tests(&tokens(source));
    let mut found = Self::default();
    let mut around: Vec<Call> = Vec::new();
    for (at, &(line, token)) in tokens.iter().enumerate() {
      match token {
        Token::Sign(opens @ ('(' | '[' | '{')) => around.push(Call {
          name: called(opens, &tokens[..at]),
          argument: 0,
          first: None,
        }),
        Token::Sign(')' | ']' | '}') => drop(around.pop()),
        Token::Sign(',') => {
          if let Some(call) = around.last_mut() {
            call.argument += 1;
          }
        }
        Token::Text(text) => {
          if let Some(call) = around.last_mut().filter(|call| call.argument == 0) {
            call.first.get_or_insert(text);
          }
          let taken_by = around
            .last()
            .filter(|call| call.argument == 0 && TAKES_A_KEY.contains(&&*call.name));
          if taken_by.is_some() || is_key(text, files) {
            found.keys.push(Key {
              line,
              key: text,
              taken_by: taken_by.map(|call| call.name.clone()),
              is_in_a_memo: around.iter().any(|call| WAITS_FOR_EVER.contains(&&*call.name)),
            });
          } else if is_for_a_person(text, &around, &tokens, at) {
            found.texts.push((line, text));
          }
        }
        Token::Name(_) | Token::Sign(_) => {}
      }
    }
    found
  }
}

struct Call<'s> {
  name: String,
  argument: usize,
  first: Option<&'s str>,
}

impl Call<'_> {
  fn last_name(&self) -> &str {
    self.name.rsplit("::").next().unwrap_or_default()
  }
}

fn called(opens: char, before: &[(usize, Token)]) -> String {
  let mut before = before.iter().rev().map(|(_, token)| *token);
  match (before.next(), before.next(), before.next(), before.next()) {
    (Some(Token::Sign('!')), Some(Token::Name(name)), ..) => format!("{name}!"),
    _ if opens != '(' => String::new(),
    (Some(Token::Name(name)), Some(Token::Sign(':')), Some(Token::Sign(':')), Some(Token::Name(of))) => {
      format!("{of}::{name}")
    }
    (Some(Token::Name(name)), ..) => name.to_owned(),
    _ => String::new(),
  }
}

fn is_key(text: &str, files: &BTreeSet<&str>) -> bool {
  let is_of_a_key = |char: char| char.is_ascii_lowercase() || char.is_ascii_digit() || "._{}".contains(char);
  let is_of_a_file = |(file, rest): (&str, &str)| files.contains(file) && rest.starts_with(|char| char != '.');
  text.chars().all(is_of_a_key) && text.split_once('.').is_some_and(is_of_a_file)
}

fn is_for_a_person(text: &str, around: &[Call], tokens: &[(usize, Token)], at: usize) -> bool {
  let says_nothing = |call: &Call| {
    let describes = call.name == "describe";
    let says = call.argument == 1 && call.first.is_some_and(|name| READ_ALOUD.contains(&name));
    describes && !says || FOR_NOBODY.contains(&call.last_name())
  };
  // Its other argument is a closure, and what is said in there is said to a person.
  let is_name_of_a_key = around.last().is_some_and(|call| call.last_name() == "on_page");
  if around.iter().any(says_nothing) || is_name_of_a_key || is_compared_or_matched(tokens, at) {
    return false;
  }
  match look(text) {
    Look::Text => true,
    Look::Word => {
      let next = match tokens[at + 1..] {
        [(_, Token::Sign('.')), (_, Token::Name(name)), ..] => Some(name),
        _ => None,
      };
      let is_shown = |call: &Call| call.name == "describe" || SHOWN_BY.contains(&&*call.name);
      next.is_some_and(|next| SHOWN_ONCE_IT_IS.contains(&next)) || around.last().is_some_and(is_shown)
    }
    Look::Name => false,
  }
}

enum Look {
  Text,
  Word,
  Name,
}

fn look(text: &str) -> Look {
  let text = without_places_and_escapes(text);
  let is_letter = |char: char| char.is_alphabetic();
  let Some(first) = text.chars().find(|char| is_letter(*char)) else {
    return Look::Name;
  };
  if text.contains(char::is_whitespace) {
    return Look::Text;
  }
  // "Address:" is what stands before a field, "address:" a sign in the code.
  let text = match first.is_uppercase() {
    true => text.trim_end_matches(':'),
    false => text.as_str(),
  };
  let is_of_a_name = |char: char| "/\\_:=<>#@".contains(char);
  let has_a_point_inside = text.rsplit_once('.').is_some_and(|(_, end)| end.starts_with(is_letter));
  if text.contains(is_of_a_name) || has_a_point_inside {
    return Look::Name;
  }
  if !first.is_ascii_lowercase() || !text.is_ascii() {
    return Look::Text;
  }
  if text.contains('-') { Look::Name } else { Look::Word }
}

fn without_places_and_escapes(text: &str) -> String {
  let mut kept = String::new();
  let mut rest = text;
  while let Some(char) = rest.chars().next() {
    rest = &rest[char.len_utf8()..];
    match char {
      '{' => rest = after(rest, '}'),
      '\\' if rest.starts_with("u{") => rest = after(rest, '}'),
      '\\' if rest.starts_with(['\r', '\n']) => rest = rest.trim_start(),
      '\\' => {
        let sign = rest.chars().next().unwrap_or_default();
        kept.push(if sign.is_ascii_alphanumeric() { ' ' } else { sign });
        rest = &rest[sign.len_utf8().min(rest.len())..];
      }
      char => kept.push(char),
    }
  }
  kept
}

fn after(text: &str, end: char) -> &str {
  text.split_once(end).map_or("", |(_, after)| after)
}

fn is_compared_or_matched(tokens: &[(usize, Token)], at: usize) -> bool {
  let sign = |at: usize| match tokens.get(at) {
    Some((_, Token::Sign(sign))) => *sign,
    _ => ' ',
  };
  let is_equal = |first, second| matches!((first, second), ('=' | '!', '='));
  if at > 1 && is_equal(sign(at - 2), sign(at - 1)) || is_equal(sign(at + 1), sign(at + 2)) {
    return true;
  }
  let mut at = at + 1;
  // Before the comma of an arm its value has ended, so the `=>` behind it is that of the next one.
  let mut has_comma = false;
  while let Some((_, token)) = tokens.get(at) {
    match token {
      Token::Sign('=') => return sign(at + 1) == '>' && !has_comma,
      Token::Name("if") => return !has_comma,
      Token::Sign(',') => has_comma = true,
      Token::Sign(')' | ']') => has_comma = false,
      Token::Sign('(' | '[') => at = end_of(tokens, at),
      Token::Sign('|' | ':') | Token::Name(_) | Token::Text(_) => {}
      Token::Sign(_) => return false,
    }
    at += 1;
  }
  false
}

#[derive(Clone, Copy)]
enum Token<'s> {
  Name(&'s str),
  Text(&'s str),
  Sign(char),
}

struct Reader<'s> {
  rest: &'s str,
  line: usize,
}

impl<'s> Reader<'s> {
  fn take(&mut self, bytes: usize) -> &'s str {
    let (taken, rest) = self.rest.split_at(bytes.min(self.rest.len()));
    self.line += taken.matches('\n').count();
    self.rest = rest;
    taken
  }

  fn take_until(&mut self, end: &str) -> &'s str {
    let before = self.take(self.rest.find(end).unwrap_or(self.rest.len()));
    self.take(end.len());
    before
  }

  fn take_text(&mut self) -> &'s str {
    let mut is_escaped = false;
    let end = self.rest.find(|char| {
      let ends = char == '"' && !is_escaped;
      is_escaped = char == '\\' && !is_escaped;
      ends
    });
    let text = self.take(end.unwrap_or(self.rest.len()));
    self.take(1);
    text
  }
}

fn tokens(source: &str) -> Vec<(usize, Token<'_>)> {
  let mut reader = Reader { rest: source, line: 1 };
  let mut tokens = Vec::new();
  while let Some(first) = reader.rest.chars().next() {
    let (line, rest) = (reader.line, reader.rest);
    if first.is_whitespace() {
      reader.take(first.len_utf8());
    } else if rest.starts_with("//") {
      reader.take_until("\n");
    } else if rest.starts_with("/*") {
      reader.take_until("*/");
    } else if let Some(opens) = Opens::at(rest) {
      reader.take(opens.length);
      let text = match &opens.raw_end {
        Some(end) => reader.take_until(end),
        None => reader.take_text(),
      };
      tokens.push((line, Token::Text(text)));
    } else if first == '\'' {
      // Else it is the name of a lifetime.
      let letter = rest[1..].chars().next().unwrap_or_default();
      let is_escaped = letter == '\\';
      reader.take(1);
      let is_whole = |letter: char| rest[1..].trim_start_matches(letter).starts_with('\'');
      if is_escaped || is_whole(letter) {
        reader.take(if is_escaped { 2 } else { letter.len_utf8() });
        reader.take_until("'");
      }
    } else if first.is_alphanumeric() || first == '_' {
      let end = rest.find(|char: char| !char.is_alphanumeric() && char != '_');
      tokens.push((line, Token::Name(reader.take(end.unwrap_or(rest.len())))));
    } else {
      reader.take(first.len_utf8());
      tokens.push((line, Token::Sign(first)));
    }
  }
  tokens
}

struct Opens {
  length: usize,
  raw_end: Option<String>,
}

impl Opens {
  fn at(rest: &str) -> Option<Self> {
    let after = rest.trim_start_matches(['b', 'c', 'r']);
    let letters = rest.len() - after.len();
    let is_raw = rest[..letters].ends_with('r');
    let hashes = after.len() - after.trim_start_matches('#').len();
    let opens = letters <= 2 && after[hashes..].starts_with('"') && (is_raw || hashes == 0);
    opens.then(|| Self {
      length: letters + hashes + 1,
      raw_end: is_raw.then(|| format!("\"{}", "#".repeat(hashes))),
    })
  }
}

fn end_of(tokens: &[(usize, Token)], begin: usize) -> usize {
  let mut deep = 0;
  for (at, (_, token)) in tokens.iter().enumerate().skip(begin) {
    match token {
      Token::Sign('(' | '[' | '{') => deep += 1,
      Token::Sign(')' | ']' | '}') => deep -= 1,
      _ => {}
    }
    if deep == 0 {
      return at;
    }
  }
  tokens.len()
}

fn without_attributes_and_tests<'s>(tokens: &[(usize, Token<'s>)]) -> Vec<(usize, Token<'s>)> {
  let mut kept = Vec::with_capacity(tokens.len());
  let mut at = 0;
  while at < tokens.len() {
    let begin = match &tokens[at..] {
      [(_, Token::Sign('#')), (_, Token::Sign('[')), ..] => at + 1,
      [(_, Token::Sign('#')), (_, Token::Sign('!')), (_, Token::Sign('[')), ..] => at + 2,
      _ => {
        kept.push(tokens[at]);
        at += 1;
        continue;
      }
    };
    let end = end_of(tokens, begin);
    let has = |name: &str| {
      let mut names = tokens[begin..end].iter();
      names.any(|(_, token)| matches!(token, Token::Name(other) if *other == name))
    };
    at = end + 1;
    if has("cfg") && has("test") {
      at = end_of_item(tokens, at) + 1;
    }
  }
  kept
}

fn end_of_item(tokens: &[(usize, Token)], begin: usize) -> usize {
  let mut at = begin;
  while let Some((_, token)) = tokens.get(at) {
    match token {
      Token::Sign(';') => return at,
      Token::Sign('{') => return end_of(tokens, at),
      Token::Sign('(' | '[') => at = end_of(tokens, at),
      _ => {}
    }
    at += 1;
  }
  at
}
