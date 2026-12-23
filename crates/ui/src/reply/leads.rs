use std::borrow::Cow;

use simpleharness_link::visible::written_out;
use url::Url;

/// A longer address would lie over the whole window.
const LONGEST_SHOWN: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
  Page(Url),
  /// As the agent wrote it, without the line: a path of the runner's computer, which nobody has looked at yet.
  File(String),
}

pub(crate) fn leads_to(address: &str) -> Option<Pressed> {
  match Url::parse(address) {
    Ok(page) if matches!(page.scheme(), "http" | "https") => page.has_host().then_some(Pressed::Page(page)),
    _ => path(address).map(Pressed::File),
  }
}

/// Of a page the address that is opened, which can be another one than the text seems to say.
pub(crate) fn shown(address: &str) -> String {
  let shown = match leads_to(address) {
    Some(Pressed::Page(page)) => page.to_string(),
    _ => address.to_owned(),
  };
  let mut letters = shown.char_indices();
  match letters.nth(LONGEST_SHOWN) {
    Some((end, _)) => written_out(&shown[..end]).into_owned() + "…",
    None => written_out(&shown).into_owned(),
  }
}

fn path(address: &str) -> Option<String> {
  let path = decoded(without_line(address))?;
  let first = path.split(['/', '\\']).next().unwrap_or_default();
  let is_drive = first.len() == 2 && first.starts_with(|char: char| char.is_ascii_alphabetic()) && path.len() > 2;
  let has_scheme = first.contains(':') && !is_drive;
  // Two slashes begin the name of another computer, and Windows signs in there when somebody asks for the file.
  let is_elsewhere = path.starts_with(['/', '\\']) && path[1..].starts_with(['/', '\\']);
  let climbs = path.split(['/', '\\']).any(|part| part == "..");
  let is_path = !path.is_empty() && !has_scheme && !is_elsewhere && !climbs && !path.contains(char::is_control);
  is_path.then_some(path)
}

/// `src/csv.rs:12:5`, `src/csv.rs#L12` and `README.md#install` name a file and a place in it.
fn without_line(address: &str) -> &str {
  let mut path = match address.rsplit_once('#') {
    Some((path, place)) if !place.contains(['/', '\\', '.']) => path,
    _ => address,
  };
  while let Some((before, line)) = path.rsplit_once(':')
    && !line.is_empty()
    && line.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
  {
    path = before;
  }
  path
}

fn decoded(path: &str) -> Option<String> {
  if !path.contains('%') {
    return Some(path.to_owned());
  }
  let bytes = path.as_bytes();
  let mut decoded = Vec::with_capacity(bytes.len());
  let mut at = 0;
  while at < bytes.len() {
    let byte = path
      .get(at + 1..at + 3)
      .filter(|digits| bytes[at] == b'%' && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
      .and_then(|digits| u8::from_str_radix(digits, 16).ok());
    decoded.push(byte.unwrap_or(bytes[at]));
    at += if byte.is_some() { 3 } else { 1 };
  }
  String::from_utf8(decoded).ok()
}

/// The address at the beginning of a text of Markdown, and how many bytes of the text it is.
pub(crate) fn begins_with(text: &str) -> Option<(String, usize)> {
  let begins = |scheme: &str| {
    text
      .get(..scheme.len())
      .is_some_and(|text| text.eq_ignore_ascii_case(scheme))
  };
  if !begins("http://") && !begins("https://") {
    return None;
  }
  let end = text.find(ends).unwrap_or(text.len());
  let address = &text[..without_end(&text[..end])];
  let page = Url::parse(&unescaped(address)).ok()?;
  page
    .has_host()
    .then(|| (unescaped(address).into_owned(), address.len()))
}

fn ends(char: char) -> bool {
  // Chinese and Japanese put their own marks after an address, without a space.
  let is_mark = matches!(char, '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{ff00}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff1f}');
  is_mark || char.is_whitespace() || char.is_control() || matches!(char, '<' | '>' | '`' | '"' | '“' | '”' | '…')
}

/// What stands behind an address belongs to the sentence, a bracket only if it was not opened in the address.
fn without_end(address: &str) -> usize {
  let mut end = address.len();
  while let Some(last) = address[..end].chars().next_back() {
    let many = |char: char| address[..end].matches(char).count();
    let belongs = match last {
      ')' => many(')') <= many('('),
      ']' => many(']') <= many('['),
      _ => !matches!(
        last,
        '?' | '!' | '.' | ',' | ':' | ';' | '*' | '_' | '~' | '\'' | '’' | '\\' | '|'
      ),
    };
    if belongs {
      break;
    }
    end -= last.len_utf8();
  }
  end
}

fn unescaped(address: &str) -> Cow<'_, str> {
  if !address.contains(['\\', '&']) {
    return Cow::Borrowed(address);
  }
  let mut plain = String::with_capacity(address.len());
  let mut chars = address.chars().peekable();
  while let Some(char) = chars.next() {
    let escapes = char == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation);
    plain.push(chars.next_if(|_| escapes).unwrap_or(char));
  }
  Cow::Owned(plain.replace("&amp;", "&"))
}
