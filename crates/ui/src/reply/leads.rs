use std::borrow::Cow;
use std::ops::Range;

use lurq::app::App;
use lurq::layout::text_style::TextStyle;
use simpleharness_link::visible::written_out;
use url::Url;

use crate::approval::runs_to_the_left;
use crate::theme::{Space, Type, letter};
use crate::words::is_on_this_pc;
use crate::words::named::names_in;

const WIDEST: f32 = 480.0;
const ROOM: f32 = WIDEST - 2.0 * Space::Sm.px();
const MOST_LINES: usize = 8;
const ENDS_A_LINE: [char; 12] = ['/', '\\', '?', '&', '=', '#', ';', ',', ':', '+', '-', '_'];
const CUT: &str = "…";
const BESIDE: &str = "beside:";
/// No server that can be asked for has a longer name.
const LONGEST_SERVER: usize = "@".len() + 253 + ":65535".len();

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
  Page(Url),
  PageBeside(Url),
  /// Nobody has looked yet whether the runner's computer has it, or where it lies.
  File(String),
}

pub(crate) fn leads_to(address: &str) -> Option<Pressed> {
  if let Some(address) = address.strip_prefix(BESIDE) {
    return web_page(address).map(Pressed::PageBeside);
  }
  match Url::parse(address) {
    Ok(page) if matches!(page.scheme(), "http" | "https") => web_page(address).map(Pressed::Page),
    _ => path(address).map(Pressed::File),
  }
}

fn web_page(address: &str) -> Option<Url> {
  let page = Url::parse(address).ok()?;
  (matches!(page.scheme(), "http" | "https") && page.has_host()).then_some(page)
}

/// lurq has no control within a text but a link.
pub(crate) fn sign_behind(address: &str) -> Option<String> {
  let page = web_page(address).filter(|page| !is_on_this_pc(page))?;
  let mut written = String::new();
  for char in page.as_str().chars() {
    match char {
      '&' => written.push_str("&amp;"),
      _ => {
        if matches!(char, '\\' | '<' | '>' | '$') {
          written.push('\\');
        }
        written.push(char);
      }
    }
  }
  Some(format!("\u{a0}[{}](<{BESIDE}{written}>)", letter("panel-right")))
}

/// In lines of ours: lurq would break an address anywhere, and one of a thousand letters would hide its server.
pub(crate) fn shown(address: &str, app: &App) -> String {
  let leads = match leads_to(address) {
    // What is opened can be another one than the text seems to say, such as `xn--e1afmkfd.example`.
    Some(Pressed::Page(page) | Pressed::PageBeside(page)) => page.to_string(),
    // `&#10;` in an address would be a line of its own.
    _ => address.replace('\n', "\\u{A}").replace('\t', "\\u{9}"),
  };
  let leads = written_out(&leads);
  let ruler = Ruler {
    app,
    style: Type::Caption.style(),
    room: ROOM,
  };
  let (lines, bytes_seen) = ruler.lines(&leads);
  match with_server_in_sight(&leads, bytes_seen) {
    Some(leads) => ruler.lines(&leads).0,
    None => lines,
  }
}

/// `https://bank.example:and-so-on@evil.example`: what stands before the server can be long enough to hide it.
fn with_server_in_sight(address: &str, bytes_seen: usize) -> Option<String> {
  let scheme = address.find("://")?;
  if address[..scheme].contains(['/', '\\', '?', '#']) {
    return None;
  }
  let begin = scheme + "://".len();
  let end = address[begin..]
    .find(['/', '?', '#'])
    .map_or(address.len(), |at| begin + at);
  if end <= bytes_seen {
    return None;
  }
  let user = address[begin..end].rfind('@').map_or(begin, |at| begin + at);
  let from = user.max(address.ceil_char_boundary(end.saturating_sub(LONGEST_SERVER)));
  Some(format!("{}{CUT}{}", &address[..begin], &address[from..]))
}

/// Makes one emoji of those on both sides of it.
const JOINER: char = '\u{200d}';

struct Ruler<'a> {
  app: &'a App,
  style: TextStyle,
  room: f32,
}

pub(crate) fn parts<'a>(app: &App, mut address: &'a str, room: f32) -> Vec<&'a str> {
  let ruler = Ruler {
    app,
    style: Type::Body.style(),
    room,
  };
  if ruler.width(address) <= room {
    return vec![address];
  }
  let mut parts = Vec::new();
  while !address.is_empty() {
    let end = ruler.end_of_line(address, "").max(address.ceil_char_boundary(1));
    let (part, rest) = address.split_at(end);
    parts.push(part);
    address = rest;
  }
  parts
}

impl Ruler<'_> {
  fn width(&self, text: &str) -> f32 {
    self.app.measure_text(text, &self.style).width
  }

  fn lines(&self, text: &str) -> (String, usize) {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() && lines.len() < MOST_LINES {
      let mut end = self.end_of_line(rest, "");
      if end < rest.len() && lines.len() + 1 == MOST_LINES {
        end = self.end_of_line(rest, CUT);
      }
      let (line, after) = rest.split_at(end);
      lines.push(line);
      rest = after;
    }
    let bytes_seen = text.len() - rest.len();
    let cut = if rest.is_empty() { "" } else { CUT };
    (in_one_direction(text, &lines) + cut, bytes_seen)
  }

  fn end_of_line(&self, text: &str, behind: &str) -> usize {
    let mut width = self.width(behind);
    let too_far = text.char_indices().find(|(_, char)| {
      // Of accents, which have no width of their own, there would be no end.
      width += self.width(char.encode_utf8(&mut [0; 4])).max(1.0);
      width > self.room
    });
    let mut end = too_far.map_or(text.len(), |(at, _)| at);
    // Beside each other two letters can take more room than each alone.
    while end > 0 && self.width(&format!("{}{behind}", &text[..end])) > self.room {
      end = text.floor_char_boundary(end - 1);
    }
    if end == text.len() {
      return end;
    }
    match text[..end].rfind(ENDS_A_LINE) {
      Some(at) if at + 1 >= end - end / 5 => at + 1,
      _ => self.end_between_two(text, end),
    }
  }

  /// Not between a letter and its accent, nor within an emoji of several: there the next one makes nothing wider, or it is
  /// joined to the one before. A part of such an emoji can be wider than the whole.
  fn end_between_two(&self, text: &str, end: usize) -> usize {
    let mut at = end;
    while let Some(next) = text[at..].chars().next()
      && !next.is_ascii()
      && (next == JOINER
        || text[..at].ends_with(JOINER)
        || self.width(&text[..at + next.len_utf8()]) <= self.width(&text[..at]))
    {
      at = text.floor_char_boundary(at.saturating_sub(1));
      if at == 0 {
        return end;
      }
    }
    at
  }
}

/// Behind a line end the first letter gives the direction anew, and the parts of a path would change places.
fn in_one_direction(text: &str, lines: &[&str]) -> String {
  let begins_at_the_right = |text: &str| {
    text
      .chars()
      .find(|char| char.is_alphabetic())
      .is_some_and(runs_to_the_left)
  };
  let at_the_right = begins_at_the_right(text);
  let mark = if at_the_right { "\u{200f}" } else { "\u{200e}" };
  let lines = lines
    .iter()
    .map(|line| match begins_at_the_right(line) == at_the_right {
      true => (*line).to_owned(),
      false => format!("{mark}{line}"),
    });
  lines.collect::<Vec<_>>().join("\n")
}

fn path(address: &str) -> Option<String> {
  let path = decoded(without_place_in_file(address))?;
  let first = path.split(['/', '\\']).next().unwrap_or_default();
  let is_drive = first.len() == 2 && first.starts_with(|char: char| char.is_ascii_alphabetic()) && path.len() > 2;
  let has_scheme = first.contains(':') && !is_drive;
  // Two slashes begin the name of another computer, and Windows signs in there when somebody asks for the file.
  let is_elsewhere = path.starts_with(['/', '\\']) && path[1..].starts_with(['/', '\\']);
  let climbs = path.split(['/', '\\']).any(|part| part == "..");
  let is_path = !path.is_empty() && !has_scheme && !is_elsewhere && !climbs && !path.contains(char::is_control);
  is_path.then_some(path)
}

/// `src/csv.rs:12:5`, `src/csv.rs#L12`, `README.md#install`.
fn without_place_in_file(address: &str) -> &str {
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

pub(crate) struct Address {
  pub plain: String,
  pub bytes_written: usize,
}

fn candidates(source: &str, text: Range<usize>, from: &mut usize, most: usize) -> impl Iterator<Item = Range<usize>> {
  *from = (*from).max(text.start);
  std::iter::from_fn(move || {
    loop {
      let at = *from + source.get(*from..text.end)?.find("://")?;
      *from = at + 3;
      let scheme = source[..at].bytes().rev().take_while(u8::is_ascii_alphabetic).count();
      let begin = at - scheme;
      // Chinese and Japanese put no space before an address.
      if begin < text.start || source[..begin].ends_with(|char: char| char.is_ascii_alphanumeric()) {
        continue;
      }
      // Even an invalid host can have thousands of further schemes in its path.
      if let Some(written) = candidate(&source[begin..most]) {
        *from = begin + written.len();
        return Some(begin..*from);
      }
    }
  })
}

fn candidate(source: &str) -> Option<&str> {
  let begins = |scheme: &str| {
    source
      .get(..scheme.len())
      .is_some_and(|begin| begin.eq_ignore_ascii_case(scheme))
  };
  if !begins("http://") && !begins("https://") {
    return None;
  }
  let end = source.find(ends_address).unwrap_or(source.len());
  Some(&source[..end])
}

pub(super) fn addresses<'a>(
  source: &'a str,
  text: Range<usize>,
  from: &mut usize,
  most: usize,
  markdown: bool,
) -> impl Iterator<Item = (Range<usize>, Cow<'a, str>, Url)> {
  candidates(source, text, from, most).filter_map(move |at| {
    let (len, plain, page) = parse(&source[at.clone()], markdown)?;
    Some((at.start..at.start + len, plain, page))
  })
}

pub(crate) enum Mention {
  File(String),
  Page(Url),
}

pub(crate) fn mentions(source: &str, behind: usize) -> Vec<(Range<usize>, Mention)> {
  let mut from = behind;
  let mut pages = addresses(source, behind..source.len(), &mut from, source.len(), false)
    .map(|(at, _, page)| (at, Mention::Page(page)))
    .peekable();
  let mut files = names_in(source)
    .into_iter()
    .map(|name| (name.with_sign, Mention::File(name.path)))
    .peekable();
  let ordered = std::iter::from_fn(|| {
    let next = pages.peek().map_or(source.len(), |(at, _)| at.start);
    files.next_if(|(at, _)| at.start < next).or_else(|| pages.next())
  });
  // A page can contain (@src/a.rs), and a quoted file name can contain a page.
  let mut end = behind;
  ordered
    .filter(|(at, _)| {
      if at.start < end {
        return false;
      }
      end = at.end;
      true
    })
    .collect()
}

impl Address {
  pub fn at_start(markdown: &str) -> Option<Self> {
    let (bytes_written, plain, _) = parse(candidate(markdown)?, true)?;
    Some(Self {
      plain: plain.into_owned(),
      bytes_written,
    })
  }
}

fn parse(candidate: &str, markdown: bool) -> Option<(usize, Cow<'_, str>, Url)> {
  let written = &candidate[..end_in_sentence(candidate)];
  let plain = if markdown {
    unescaped(written)
  } else {
    Cow::Borrowed(written)
  };
  let page = web_page(&plain)?;
  Some((written.len(), plain, page))
}

fn ends_address(char: char) -> bool {
  // Chinese and Japanese put their own marks after an address, without a space.
  let is_mark = matches!(char, '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{ff00}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff1f}');
  is_mark || char.is_whitespace() || char.is_control() || matches!(char, '<' | '>' | '`' | '"' | '“' | '”' | '…')
}

/// A bracket behind an address belongs to it only if it was opened in it.
fn end_in_sentence(address: &str) -> usize {
  let mut end = address.len();
  let excess = |close, open| {
    address
      .matches(close)
      .count()
      .saturating_sub(address.matches(open).count())
  };
  let mut round = excess(')', '(');
  let mut square = excess(']', '[');
  while let Some(last) = address[..end].chars().next_back() {
    let belongs = match last {
      ')' if round > 0 => {
        round -= 1;
        false
      }
      ']' if square > 0 => {
        square -= 1;
        false
      }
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn message_box_scans_each_malformed_address_only_once() {
    let mut text = "http://[".repeat(2500);
    for (suffix, valid) in [("", 0), ("a", 0), (" https://example.org/", 1)] {
      text.push_str(suffix);
      let mut from = 0;
      let bytes: usize = candidates(&text, 0..text.len(), &mut from, text.len())
        .map(|at| at.len())
        .sum();
      assert_eq!(bytes, text.len() - valid);
      assert_eq!(mentions(&text, 0).len(), valid);
    }
  }
}
