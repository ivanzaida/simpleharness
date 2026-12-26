//! The plain values of a manifest, read without the engine: nothing of the file runs, whatever stands in it.

use simpleharness_link::told;
use simpleharness_link::told::Told;

const DEEPEST: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
  pub line: u32,
  pub why: Told,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
  pub line: u32,
  pub value: Literal,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
  Text(String),
  Number(f64),
  Bool(bool),
  Null,
  List(Vec<Placed>),
  Object(Vec<(String, Placed)>),
}

#[derive(Clone)]
pub struct Reader<'a> {
  rest: &'a str,
  line: u32,
}

/// What ends a line for JavaScript, and with it a comment. An editor can show the last two as nothing.
pub fn ends_a_line(letter: char) -> bool {
  matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

impl<'a> Reader<'a> {
  pub fn new(text: &'a str) -> Self {
    Self { rest: text, line: 1 }
  }

  pub fn line(&self) -> u32 {
    self.line
  }

  pub fn wrong(&self, why: Told) -> Wrong {
    Wrong { line: self.line, why }
  }

  fn no_plain_value(&self) -> Wrong {
    self.wrong(told!("script.no_plain_value"))
  }

  fn next(&self) -> Option<char> {
    self.rest.chars().next()
  }

  fn take(&mut self) -> Option<char> {
    let letter = self.next()?;
    let is_pair = letter == '\r' && self.rest.starts_with("\r\n");
    self.rest = &self.rest[letter.len_utf8()..];
    if ends_a_line(letter) && !is_pair {
      self.line += 1;
    }
    Some(letter)
  }

  /// `true` if a line ended on the way.
  pub fn skip(&mut self) -> bool {
    let begun = self.line;
    loop {
      if self.rest.starts_with("//") {
        while self.next().is_some_and(|letter| !ends_a_line(letter)) {
          self.take();
        }
      } else if self.rest.starts_with("/*") {
        self.takes("/*");
        while !self.rest.is_empty() && !self.takes("*/") {
          self.take();
        }
      } else if self
        .next()
        .is_some_and(|letter| letter.is_whitespace() || letter == '\u{feff}')
      {
        self.take();
      } else {
        return self.line != begun;
      }
    }
  }

  /// Only signs of one line.
  pub fn takes(&mut self, signs: &str) -> bool {
    match self.rest.strip_prefix(signs) {
      Some(rest) => {
        self.rest = rest;
        true
      }
      None => false,
    }
  }

  /// Not one with an escape or a letter that only looks like another, for nobody writes a manifest so.
  pub fn word(&mut self) -> Option<&'a str> {
    let is_in = |letter: char| letter.is_ascii_alphanumeric() || letter == '_' || letter == '$';
    let end = self.rest.find(|letter| !is_in(letter)).unwrap_or(self.rest.len());
    let (word, rest) = self.rest.split_at(end);
    let is_one = !word.is_empty() && !word.starts_with(|first: char| first.is_ascii_digit());
    if !is_one || rest.starts_with(|next: char| next == '\\' || !next.is_ascii()) {
      return None;
    }
    self.rest = rest;
    Some(word)
  }

  /// Whether an expression that stands before this goes on here, after the end of a line or without one.
  pub fn goes_on(&mut self) -> bool {
    let has_line_end = self.skip();
    let mut ahead = self.clone();
    match self.next() {
      None | Some(';') => false,
      Some(next) if has_line_end && ahead.word().is_none() => !matches!(next, '}' | '@' | '#' | '"' | '\'' | '{'),
      Some(_) if has_line_end => {
        let is = |word| self.clone().word() == Some(word);
        is("in") || is("instanceof")
      }
      Some(_) => true,
    }
  }

  pub fn value(&mut self) -> Result<Placed, Wrong> {
    self.value_within(0)
  }

  fn value_within(&mut self, depth: usize) -> Result<Placed, Wrong> {
    self.skip();
    let line = self.line;
    let value = match self.next() {
      Some('{') if depth < DEEPEST => self.object(depth)?,
      Some('[') if depth < DEEPEST => self.list(depth)?,
      Some('"' | '\'') => Literal::Text(self.text()?),
      Some('0'..='9') => self.number()?,
      _ => match self.clone().word() {
        Some("true") => Literal::Bool(true),
        Some("false") => Literal::Bool(false),
        Some("null") => Literal::Null,
        _ => return Err(self.no_plain_value()),
      },
    };
    if let Literal::Bool(_) | Literal::Null = value {
      self.word();
    }
    Ok(Placed { line, value })
  }

  fn list(&mut self, depth: usize) -> Result<Literal, Wrong> {
    self.takes("[");
    let mut items = Vec::new();
    loop {
      self.skip();
      if self.takes("]") {
        return Ok(Literal::List(items));
      }
      items.push(self.value_within(depth + 1)?);
      self.skip();
      if !self.takes(",") && self.next() != Some(']') {
        return Err(self.no_plain_value());
      }
    }
  }

  fn object(&mut self, depth: usize) -> Result<Literal, Wrong> {
    self.takes("{");
    let mut fields: Vec<(String, Placed)> = Vec::new();
    loop {
      self.skip();
      if self.takes("}") {
        return Ok(Literal::Object(fields));
      }
      let begun = self.clone();
      let name = match self.next() {
        Some('"' | '\'') => self.text()?,
        _ => self.word().ok_or_else(|| begun.no_plain_value())?.to_owned(),
      };
      self.skip();
      if !self.takes(":") {
        return Err(begun.no_plain_value());
      }
      if fields.iter().any(|(other, _)| *other == name) {
        return Err(begun.wrong(told!("script.named_twice", name)));
      }
      let value = self.value_within(depth + 1)?;
      fields.push((name, value));
      self.skip();
      if !self.takes(",") && self.next() != Some('}') {
        return Err(self.no_plain_value());
      }
    }
  }

  fn number(&mut self) -> Result<Literal, Wrong> {
    let end = self
      .rest
      .find(|letter: char| !letter.is_ascii_digit() && letter != '.')
      .unwrap_or(self.rest.len());
    let (number, rest) = self.rest.split_at(end);
    let goes_on = rest.starts_with(|next: char| next.is_alphanumeric() || next == '_');
    let number = number.parse().ok().filter(|_| !goes_on);
    let number = number.ok_or_else(|| self.no_plain_value())?;
    self.rest = rest;
    Ok(Literal::Number(number))
  }

  pub fn text(&mut self) -> Result<String, Wrong> {
    let begun = self.clone();
    let quote = self.take().filter(|quote| matches!(quote, '"' | '\''));
    let quote = quote.ok_or_else(|| begun.no_plain_value())?;
    let mut units = Vec::new();
    loop {
      let letter = self.next().filter(|letter| !matches!(letter, '\n' | '\r'));
      let letter = letter.ok_or_else(|| begun.wrong(told!("script.open_quotes")))?;
      self.take();
      match letter {
        '\\' => units.extend(self.escaped().ok_or_else(|| begun.no_plain_value())?),
        _ if letter == quote => break,
        _ => units.extend(letter.encode_utf16(&mut [0; 2]).iter()),
      }
    }
    String::from_utf16(&units).map_err(|_| begun.no_plain_value())
  }

  fn escaped(&mut self) -> Option<Vec<u16>> {
    let letter = self.take()?;
    let code = match letter {
      'n' => 0xa,
      't' => 0x9,
      'r' => 0xd,
      'b' => 0x8,
      'f' => 0xc,
      'v' => 0xb,
      'x' => self.hexadecimal(2)?,
      'u' if self.takes("{") => {
        let end = self.rest.find('}').filter(|end| (1..=6).contains(end))?;
        let code = self.hexadecimal(end)?;
        self.takes("}");
        code
      }
      // It can be the half of a letter, and then the other one comes behind it.
      'u' => return Some(vec![self.hexadecimal(4)? as u16]),
      '0'..='9' => return None,
      other if ends_a_line(other) => return None,
      other => u32::from(other),
    };
    let letter = char::from_u32(code)?;
    Some(letter.encode_utf16(&mut [0; 2]).to_vec())
  }

  fn hexadecimal(&mut self, digits: usize) -> Option<u32> {
    let (number, rest) = self.rest.split_at_checked(digits)?;
    if !number.bytes().all(|digit| digit.is_ascii_hexdigit()) {
      return None;
    }
    self.rest = rest;
    u32::from_str_radix(number, 16).ok()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn read(text: &str) -> Result<Literal, (u32, String)> {
    let read = Reader::new(text).value();
    read
      .map(|placed| placed.value)
      .map_err(|wrong| (wrong.line, wrong.why.sentence))
  }

  #[test]
  fn script_plain_values_are_read_as_javascript_reads_them() {
    for (written, meant) in [
      (r#""a\n\"b\"""#, "a\n\"b\""),
      (r"'it\'s'", "it's"),
      (r"'\x41\u0042\u{43}\u{1f6a2}'", "ABC🚢"),
      (r"'\ud83d\udea2'", "🚢"),
      (r"'\d\/'", "d/"),
      ("'\u{2028}'", "\u{2028}"),
    ] {
      assert_eq!(read(written), Ok(Literal::Text(meant.into())), "{written}");
    }
    let all = "{ // one\n  a: 1, 'b c': [true, null, /* two */ 1.5,], \"d\": {},\n}";
    let Ok(Literal::Object(fields)) = read(all) else {
      panic!("{:?}", read(all))
    };
    let names: Vec<_> = fields.iter().map(|(name, value)| (&**name, value.line)).collect();
    assert_eq!(names, [("a", 2), ("b c", 2), ("d", 2)]);
    assert!(matches!(&fields[1].1.value, Literal::List(items) if items.len() == 3));
  }

  #[test]
  fn script_values_that_have_to_be_worked_out_are_no_plain_ones() {
    let no_plain_value = "only plain values can stand in it, and no code";
    for (written, line) in [
      ("name", 1),
      ("`a`", 1),
      ("`${a}`", 1),
      ("{ a: `a` }", 1),
      ("{\n  get a() { return 1; } }", 2),
      ("{\n  a() {} }", 2),
      ("{ a }", 1),
      ("{ ...b }", 1),
      ("{ [a]: 1 }", 1),
      ("{ a: 1 + 1 }", 1),
      ("{ a: b }", 1),
      ("{ a: 'x' + b }", 1),
      ("{ a: -1 }", 1),
      ("{ a: 0x10 }", 1),
      ("{ a: 1n }", 1),
      ("{ a: /x/ }", 1),
      ("{ a: function () {} }", 1),
      ("{ a: (1) }", 1),
      ("{ a: undefined }", 1),
      ("{ \\u0061: 1 }", 1),
      ("{ а: 1 }", 1),
      ("[1 2]", 1),
      ("[,1]", 1),
      ("{ a: 1; }", 1),
      ("'\\1'", 1),
      ("'\\ud83d'", 1),
      ("'\\\n'", 1),
      ("[[[[[[[[[]]]]]]]]]", 1),
      ("{ a: 1", 1),
      ("", 1),
    ] {
      assert_eq!(read(written), Err((line, no_plain_value.into())), "{written}");
    }
    let (open, twice) = ("a text in it does not end on its line", "`a` stands in it twice");
    assert_eq!(read("{ a: 'x\n' }"), Err((1, open.into())));
    assert_eq!(read("{ a: 1,\n 'a': 2 }"), Err((2, twice.into())));
  }

  #[test]
  fn script_comment_ends_where_it_ends_for_the_engine() {
    for (text, line) in [
      ("// a\n1", 2),
      ("// a\r\n1", 2),
      ("// a\r1", 2),
      ("// a\u{2028}1", 2),
      ("/* a\n\n */1", 3),
      ("/* // */ 1", 1),
      ("\u{feff}\u{a0}1", 1),
    ] {
      let mut reader = Reader::new(text);
      reader.skip();
      assert_eq!((reader.rest, reader.line()), ("1", line), "{text:?}");
    }
  }

  #[test]
  fn script_expression_goes_on_where_javascript_goes_on_with_it() {
    for rest in [
      ".a",
      "\n.a",
      "\n(1)",
      "\n[0]",
      "\n`a`",
      "\n+ 1",
      ", b = 2",
      "\n, b = 2",
      "\nin a",
      " as any",
      "\n/ 2",
    ] {
      assert!(Reader::new(rest).goes_on(), "{rest:?}");
    }
    for rest in [
      "",
      ";",
      "\n",
      " // a",
      "\nexport default 1",
      "\n/* a */ ;",
      "\ninside()",
      "\n\"use strict\"",
    ] {
      assert!(!Reader::new(rest).goes_on(), "{rest:?}");
    }
  }
}
