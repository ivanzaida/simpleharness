use std::cmp::Reverse;
use std::collections::VecDeque;
use std::fmt;
use std::sync::Mutex;

use serde::Serialize;
use serde_json::Value;
use url::{Url, form_urlencoded};

use crate::known::lock;

/// In running text a shorter one would take pieces out of the words of the page.
const SHORTEST_IN_A_TEXT: usize = 4;
/// Behind so many letters a longer one counts as found, for texts are cut.
const TELLING: usize = 24;
const MOST: usize = 200;
/// The first eight digits of a card only name who has issued it, and fewer stand in many a date or price.
const SHORTEST_NUMBER: usize = 9;
const END_OF_A_NUMBER: usize = 4;
const INSTEAD: &str = "***";

/// It is kept for as long as the page is open, for the next page can have it in its address.
#[derive(Default)]
pub struct Secrets(Mutex<VecDeque<Secret>>);

struct Secret {
  field: String,
  value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sought {
  /// Only its digits, for a page groups them in its own way.
  Number(String),
  /// With its telling beginning before it.
  Text(String, String),
}

impl fmt::Debug for Secrets {
  fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
    out.write_str("Secrets")
  }
}

impl Secrets {
  /// A field that is emptied, or in which letters are taken away, has still held what it held.
  pub fn holds(&self, field: &str, value: &str) {
    if value.is_empty() {
      return;
    }
    let mut all = lock(&self.0);
    // A page that shows only the last digits in the field tells them to everybody.
    let is_end_of = |secret: &Secret| {
      secret.field == field && number_of(&secret.value).is_some_and(|number| number.ends_with(value))
    };
    if value.chars().count() <= END_OF_A_NUMBER && all.iter().any(is_end_of) {
      return;
    }
    let goes_on = |secret: &&mut Secret| secret.field == field && value.starts_with(&secret.value);
    if let Some(same) = all.iter_mut().find(goes_on) {
      value.clone_into(&mut same.value);
      return;
    }
    if all.len() == MOST {
      all.pop_front();
    }
    all.push_back(Secret {
      field: field.to_owned(),
      value: value.to_owned(),
    });
  }

  pub fn in_texts(&self) -> Vec<String> {
    let all = lock(&self.0);
    let values = all.iter().map(|secret| secret.value.clone());
    values
      .filter(|value| value.chars().count() >= SHORTEST_IN_A_TEXT)
      .collect()
  }

  pub fn sought(&self) -> Vec<Sought> {
    let values = self.in_texts().into_iter();
    let mut values: Vec<_> = values.map(|value| (number_of(&value), value)).collect();
    // One can be a part of another.
    values.sort_by_key(|(number, value)| Reverse(number.as_ref().unwrap_or(value).len()));
    let sought = values.into_iter().flat_map(|(number, value)| match number {
      Some(number) => vec![Sought::Number(number)],
      None => {
        let written = ways_to_write(&value).into_iter();
        written
          .map(|written| Sought::Text(beginning(&written).to_owned(), written))
          .collect()
      }
    });
    sought.collect()
  }

  pub fn hide(&self, text: &str) -> String {
    let sought = self.sought();
    sought.iter().fold(text.to_owned(), |text, sought| match sought {
      Sought::Number(number) => without_number(&text, number),
      Sought::Text(_, written) => without(&text, written),
    })
  }

  /// For what a page says at every letter: a short beginning is hidden as well, where it stands alone.
  pub fn hide_while_it_is_typed(&self, text: &str) -> String {
    let all = lock(&self.0);
    let short = all.iter().map(|secret| secret.value.clone());
    let short: Vec<String> = short
      .filter(|value| value.chars().count() < SHORTEST_IN_A_TEXT)
      .collect();
    drop(all);
    short
      .iter()
      .fold(self.hide(text), |text, value| without_what_stands_alone(&text, value))
  }

  /// An address is taken apart first: there a value stands alone, so also a short one is found.
  pub fn hide_in_address(&self, address: &str) -> String {
    let values: Vec<String> = lock(&self.0).iter().map(|secret| secret.value.clone()).collect();
    if values.is_empty() {
      return address.to_owned();
    }
    let Ok(mut url) = Url::parse(address) else {
      return self.hide(address);
    };
    let in_pairs = |text: &str| {
      let is_secret = |said: &str| values.iter().any(|value| value == said);
      let pairs = form_urlencoded::parse(text.as_bytes());
      let mut names_and_values = pairs.flat_map(|(name, value)| [name, value]);
      names_and_values.any(|said| is_secret(&said)).then(|| {
        let mut written = form_urlencoded::Serializer::new(String::new());
        for (name, value) in pairs {
          let shown = |said: &str| {
            if is_secret(said) {
              INSTEAD.to_owned()
            } else {
              said.to_owned()
            }
          };
          written.append_pair(&shown(&name), &shown(&value));
        }
        written.finish()
      })
    };
    if let Some(query) = url.query().and_then(in_pairs) {
      url.set_query(Some(&query));
    }
    if let Some(fragment) = url.fragment().and_then(in_pairs) {
      url.set_fragment(Some(&fragment));
    }
    let site = url[..url::Position::BeforePath].to_owned();
    let behind = self.hide(&url[url::Position::BeforePath..]);
    format!("{site}{behind}")
  }
}

/// As `numberIn` of `beside.js`.
fn behind_what_groups(text: &str) -> &str {
  let is_between = |letter: char| letter.is_whitespace() || matches!(letter, '-' | '.' | '+' | '\u{2010}'..='\u{2015}');
  let mut left = text;
  loop {
    let written = ["%20", "%C2%A0", "%c2%a0"];
    let behind = written.iter().find_map(|space| left.strip_prefix(space));
    match behind.or_else(|| left.strip_prefix(is_between)) {
      Some(behind) => left = behind,
      None => return left,
    }
  }
}

fn number_of(value: &str) -> Option<String> {
  let mut digits = String::new();
  let mut left = behind_what_groups(value);
  while let Some(digit) = left.chars().next() {
    if !digit.is_ascii_digit() {
      return None;
    }
    digits.push(digit);
    left = behind_what_groups(&left[1..]);
  }
  (digits.len() >= SHORTEST_NUMBER).then_some(digits)
}

fn without_number(text: &str, number: &str) -> String {
  let behind = |from: usize| {
    let mut left = &text[from..];
    for (at, digit) in number.chars().enumerate() {
      let next = if at == 0 { left } else { behind_what_groups(left) };
      left = next.strip_prefix(digit)?;
    }
    Some(text.len() - left.len())
  };
  let mut shown = String::with_capacity(text.len());
  let mut done = 0;
  for (at, _) in text.match_indices(&number[..1]) {
    if at < done {
      continue;
    }
    if let Some(end) = behind(at) {
      shown.push_str(&text[done..at]);
      shown.push_str(INSTEAD);
      done = end;
    }
  }
  shown.push_str(&text[done..]);
  shown
}

fn ways_to_write(value: &str) -> Vec<String> {
  let flat = value.split_whitespace().collect::<Vec<_>>().join(" ");
  let quoted = |text: &str| {
    let quoted = Value::from(text).to_string();
    quoted[1..quoted.len() - 1].to_owned()
  };
  let of_a_form: String = form_urlencoded::byte_serialize(value.as_bytes()).collect();
  let of_a_script = value.bytes().map(|byte| match byte {
    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => char::from(byte).to_string(),
    b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => char::from(byte).to_string(),
    byte => format!("%{byte:02X}"),
  });
  let mut of_an_address = Url::parse("http://localhost/").expect("it is one");
  of_an_address.set_query(Some(value));
  let of_an_address = of_an_address.query().unwrap_or_default().to_owned();
  let mut ways = vec![
    value.to_owned(),
    flat.clone(),
    quoted(&flat),
    quoted(value),
    of_a_form,
    of_a_script.collect(),
    of_an_address,
  ];
  ways.sort_unstable();
  ways.dedup();
  ways.retain(|way| way.chars().count() >= SHORTEST_IN_A_TEXT);
  ways
}

fn beginning(value: &str) -> &str {
  let end = value.char_indices().nth(TELLING);
  end.map_or(value, |(end, _)| &value[..end])
}

fn without(text: &str, value: &str) -> String {
  let telling = beginning(value);
  let mut left = text;
  let mut shown = String::with_capacity(text.len());
  while let Some(at) = left.find(telling) {
    shown.push_str(&left[..at]);
    shown.push_str(INSTEAD);
    let found = left[at..].char_indices().zip(value.chars());
    let same = found.take_while(|((_, one), other)| one == other).last();
    let end = same.map_or(telling.len(), |((begin, letter), _)| begin + letter.len_utf8());
    left = &left[at + end..];
  }
  shown.push_str(left);
  shown
}

fn without_what_stands_alone(text: &str, value: &str) -> String {
  let mut shown = String::with_capacity(text.len());
  let mut done = 0;
  for (at, found) in text.match_indices(value) {
    let (before, behind) = (&text[..at], &text[at + found.len()..]);
    let is_alone = !before.ends_with(char::is_alphanumeric) && !behind.starts_with(char::is_alphanumeric);
    if is_alone {
      shown.push_str(&text[done..at]);
      shown.push_str(INSTEAD);
      done = at + found.len();
    }
  }
  shown.push_str(&text[done..]);
  shown
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn browser_secrets_are_in_no_text_however_they_are_written() {
    let secrets = Secrets::default();
    for typed in ["F", "Fä", "Fähre \"77\" & 31!"] {
      secrets.holds("1", typed);
    }
    secrets.holds("1", "");
    assert_eq!(secrets.in_texts(), ["Fähre \"77\" & 31!"]);
    for (text, shown) in [
      ("You typed Fähre \"77\" & 31!.", "You typed ***."),
      (
        r#"[3 text field "Twin" = "Fähre \"77\" & 31!"]"#,
        r#"[3 text field "Twin" = "***"]"#,
      ),
      ("F%C3%A4hre+%2277%22+%26+31%21", "***"),
      ("F%C3%A4hre%20%2277%22%20%26%2031!", "***"),
      ("A ferry, Fähre in German", "A ferry, Fähre in German"),
    ] {
      assert_eq!(secrets.hide(text), shown);
    }
    let address = "http://localhost:8080/enter?who=kim&word=F%C3%A4hre+%2277%22+%26+31%21#in";
    assert_eq!(
      secrets.hide_in_address(address),
      "http://localhost:8080/enter?who=kim&word=***#in"
    );
    assert!(!format!("{secrets:?}").contains("77"));
  }

  #[test]
  fn browser_secrets_that_are_numbers_are_hidden_however_their_digits_are_grouped() {
    let secrets = Secrets::default();
    // As they come from a page that groups them while they are typed.
    for typed in ["4929", "49291", "4929 12", "4929 1234 56787", "4929 1234 5678 7301"] {
      secrets.holds("1", typed);
    }
    for left in ["4929 1234 5678 730", "**** 7301", "7301"] {
      secrets.holds("1", left);
    }
    secrets.holds("2", "378282246310005");
    secrets.holds("3", "737");
    for (text, shown) in [
      ("Pays 4929123456787301.", "Pays ***."),
      ("4929 1234 5678 7301, 4929-1234-5678-7301", "***, ***"),
      ("4929\u{a0}1234\u{a0}5678\u{a0}7301", "***"),
      ("492912 3456787301", "***"),
      ("3782 822463 10005 or 3782-822463-10005", "*** or ***"),
      ("card=4929+1234+5678+7301&b=4929%201234%205678%207301", "card=***&b=***"),
      ("ending in 7301, 737 berths", "ending in 7301, 737 berths"),
      ("4929 1234 5678 7302", "4929 1234 5678 7302"),
    ] {
      assert_eq!(secrets.hide(text), shown);
    }
    assert_eq!(
      secrets.hide_in_address("http://localhost/a?card=4929-1234-5678-7301&cvc=737"),
      "http://localhost/a?card=***&cvc=***"
    );
  }

  #[test]
  fn browser_secrets_that_are_short_or_long_are_hidden_where_it_can_be_told() {
    let secrets = Secrets::default();
    secrets.holds("1", "a");
    secrets.holds("2", "1234");
    assert_eq!(secrets.hide("a day at 1234"), "a day at ***");
    assert_eq!(
      secrets.hide_in_address("http://localhost/a?a=b&pin=a&code=1234#code=1234"),
      "http://localhost/a?***=b&pin=***&code=***#code=***"
    );
    assert_eq!(secrets.hide_in_address("no address 1234"), "no address ***");

    let long = "0123456789abcdefghijklmnopqrstuvwxyz".repeat(5);
    secrets.holds("3", &long);
    let cut = format!("[4 text field = \"{}...\"]", &long[..100]);
    assert_eq!(secrets.hide(&cut), "[4 text field = \"***...\"]");
    secrets.holds("3", "another one");
    assert_eq!(secrets.hide(&format!("{long} or another one")), "*** or ***");
  }

  #[test]
  fn browser_secrets_are_hidden_at_every_letter() {
    let secrets = Secrets::default();
    let mut said = Vec::new();
    for typed in ["S", "Sk", "Sker", "Skerry", "Skerr", "Sker", "Skerl"] {
      secrets.holds("1", typed);
      said.push(secrets.hide_while_it_is_typed(&format!("Seen: typed {typed}")));
    }
    assert_eq!(said, ["Seen: typed ***"; 7]);
    assert_eq!(secrets.hide("Skerry and Skerl"), "*** and ***");
  }

  #[test]
  fn browser_secrets_change_no_address_that_has_none() {
    let secrets = Secrets::default();
    let address = "https://harbour-office.example/berths?a=1&b=%20x&c#d=e";
    assert_eq!(secrets.hide_in_address(address), address);
    secrets.holds("1", "Skerry-7731");
    assert_eq!(secrets.hide_in_address(address), address);
  }
}
