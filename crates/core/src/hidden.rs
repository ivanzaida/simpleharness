#[cfg_attr(windows, path = "hidden/windows.rs")]
#[cfg_attr(target_os = "macos", path = "hidden/mac.rs")]
mod system;

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::ops::Range;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use serde_json::Value as Json;

use crate::secret::Secret;

pub const MARK: &str = "[hidden]";
/// In bytes. What is so long counts as a key.
const KEY: usize = 12;
const SHORTEST: usize = 6;
const SHORTEST_PIECE: usize = 4;
const LONGEST_LINE_BEGIN: usize = 16;
/// In bytes, between two characters of a value.
const MOST_NOISE: usize = 256;
/// In bytes, of values that overlap one another without an end.
const LONGEST_CHAIN: usize = 8 * 1024;

type Forms = Arc<RwLock<Vec<Form>>>;

#[derive(Clone, Default)]
pub struct Hidden {
  forms: Forms,
  in_failures: Forms,
}

impl fmt::Debug for Hidden {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("Hidden")
  }
}

/// One that is not in ASCII, which not every program can write.
struct Letter {
  length: usize,
  /// Those by which it can be told from other letters.
  ways: Arc<[Vec<u8>]>,
}

impl Letter {
  fn new(letter: char) -> Self {
    let text = letter.to_string();
    let number = u32::from(letter);
    // As Python writes what its code page lacks.
    let escaped = match number {
      0..=0xff => format!("\\x{number:02x}"),
      0x100..=0xffff => format!("\\u{number:04x}"),
      _ => format!("\\U{number:08x}"),
    };
    let mut ways = system::in_code_pages(&text);
    ways.push(text.clone().into_bytes());
    let as_python_prints_bytes = |way: &Vec<u8>| way.escape_ascii().to_string().into_bytes();
    let mut escaped = vec![escaped.into_bytes()];
    escaped.extend(ways.iter().map(as_python_prints_bytes));
    escaped.extend(escaped.iter().map(as_python_prints_bytes).collect::<Vec<_>>());
    ways.extend(escaped);
    ways.extend(system::misread(&text).into_iter().map(String::into_bytes));
    ways.push(text.encode_utf16().flat_map(u16::to_le_bytes).collect());
    ways.retain(|way| !says_nothing(way));
    Self {
      length: letter.len_utf8(),
      ways: ways.into(),
    }
  }

  fn begins(&self, bytes: &[u8]) -> Begins {
    let mut begins = Begins::default();
    for way in self.ways.iter() {
      begins.goes_on |= way.len() > bytes.len() && way.starts_with(bytes);
      if bytes.starts_with(way) {
        begins.ends.push((way.len(), true));
      }
    }
    // Some programs put one mark for the whole letter, others one for each of its bytes.
    for mark in MISSING {
      let mut rest = bytes;
      for count in 1..=self.length {
        begins.goes_on |= rest.len() < mark.len() && mark.starts_with(rest);
        let Some(behind) = rest.strip_prefix(mark) else {
          break;
        };
        begins.ends.push((count * mark.len(), false));
        rest = behind;
      }
    }
    if let Err(error) = std::str::from_utf8(&bytes[..bytes.len().min(4)])
      && error.valid_up_to() == 0
    {
      match error.error_len() {
        // A code page that is not known here has some letter at this place.
        Some(_) => begins.ends.push((1, false)),
        None => begins.goes_on = true,
      }
    }
    begins
  }
}

#[derive(Default)]
struct Begins {
  /// How long it can be, and whether it can be told from other letters.
  ends: Vec<(usize, bool)>,
  /// It may go on behind the end.
  goes_on: bool,
}

const MISSING: [&[u8]; 2] = [b"?", "\u{fffd}".as_bytes()];

fn says_nothing(written: &[u8]) -> bool {
  written.iter().all(|byte| *byte == b'?') || written == MISSING[1]
}

struct Form {
  text: String,
  /// Without the ends of its lines, which may have become others.
  bare: Vec<u8>,
  /// By where they begin in `bare`.
  letters: HashMap<usize, Letter>,
  /// By the length of the value, however long this way of writing it is.
  is_key: bool,
  /// Whether it is looked for with the escapes of JSON and of an address as well.
  is_value: bool,
}

enum Escaped {
  Not,
  /// It goes on behind the end.
  Cut,
  /// So many bytes stand for it.
  Is(Vec<u8>, usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Writing {
  Plain,
  Json,
  /// As JSON, or as Python, writes a text in which it is escaped already.
  JsonTwice,
  Address,
}

/// A letter can be read in several ways, so a value can end here and also go on.
#[derive(Default)]
struct Fits {
  end: Option<usize>,
  /// As far as there is something to compare: so many bytes of the form.
  so_far: Option<usize>,
}

impl Fits {
  fn to(end: usize) -> Self {
    Self {
      end: Some(end),
      so_far: None,
    }
  }

  fn so_far(fitting: usize) -> Self {
    Self {
      end: None,
      so_far: Some(fitting),
    }
  }

  fn or(self, other: Self) -> Self {
    Self {
      end: self.end.max(other.end),
      so_far: self.so_far.max(other.so_far),
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Walk {
  at: usize,
  fitting: usize,
  /// With nothing but `?` for each letter, any text in another script would be a value.
  is_certain: bool,
  writing: Writing,
}

impl Form {
  fn new(text: String, is_key: bool, is_value: bool) -> Self {
    let bare: String = text.chars().filter(|letter| !matches!(letter, '\r' | '\n')).collect();
    let mut known: HashMap<char, Arc<[Vec<u8>]>> = HashMap::new();
    let letters = bare.char_indices().filter(|(_, letter)| !letter.is_ascii());
    let letters = letters.map(|(at, letter)| {
      let ways = known.entry(letter).or_insert_with(|| Letter::new(letter).ways).clone();
      let length = letter.len_utf8();
      (at, Letter { length, ways })
    });
    Self {
      letters: letters.collect(),
      text,
      bare: bare.into_bytes(),
      is_key,
      is_value,
    }
  }

  fn can_begin_with(&self) -> Vec<u8> {
    match self.letters.get(&0) {
      Some(letter) => {
        let ways = letter.ways.iter().map(|way| way[0]);
        ways.chain([b'?']).chain(0x80..=0xff).collect()
      }
      None => vec![self.bare[0]],
    }
  }

  /// What is left of a value that was cut is worth hiding from here on.
  fn is_much(&self, fits: usize) -> bool {
    fits >= (self.bare.len() / 2).clamp(SHORTEST_PIECE, 8)
  }

  fn fits(&self, bytes: &[u8], from: usize) -> Fits {
    let (rest, whole) = (&bytes[from..], self.text.as_bytes());
    let mut fits = if rest.starts_with(whole) {
      Fits::to(from + whole.len())
    } else if whole.starts_with(rest) {
      Fits::so_far(rest.len().min(self.bare.len() - 1))
    } else {
      Fits::default()
    };
    // A value that ends with `\` is over in one way of writing it and goes on in another.
    let writings = [Writing::Plain, Writing::Json, Writing::Address].into_iter();
    for writing in writings.filter(|writing| *writing == Writing::Plain || self.is_value) {
      fits = fits.or(self.fits_loosely(bytes, from, 0, writing));
    }
    fits
  }

  /// `start` is where in the value it begins.
  fn fits_loosely(&self, bytes: &[u8], from: usize, start: usize, writing: Writing) -> Fits {
    let first = Walk {
      at: from,
      fitting: start,
      is_certain: false,
      writing,
    };
    let (mut fits, mut next) = (Fits::default(), Some(first));
    // Without what was tried, a row of `?` would double the work with each letter.
    let (mut others, mut tried) = (Vec::new(), HashSet::new());
    while let Some(walk) = next {
      let others_from_here = |walk| {
        if tried.insert(walk) {
          others.push(walk);
        }
      };
      fits = fits.or(self.walk(bytes, walk, start, others_from_here));
      next = others.pop();
    }
    fits
  }

  /// A console breaks a long line in the middle of a value, colours can begin there, and UTF-16 has a zero behind each letter.
  fn walk(&self, bytes: &[u8], from: Walk, start: usize, mut branch: impl FnMut(Walk)) -> Fits {
    let Walk {
      mut at,
      mut fitting,
      mut is_certain,
      writing,
    } = from;
    let so_far = |fitting: usize, is_certain: bool| Fits::so_far(if is_certain { fitting - start } else { 0 });
    let (mut begun, mut is_behind_line) = (at, false);
    while let Some(wanted) = self.bare.get(fitting) {
      let Some(byte) = bytes.get(at) else {
        return so_far(fitting, is_certain);
      };
      if let Some(letter) = self.letters.get(&fitting) {
        let begins = letter.begins(&bytes[at..]);
        for (length, is_this_one) in &begins.ends {
          branch(Walk {
            at: at + length,
            fitting: fitting + letter.length,
            is_certain: is_certain || *is_this_one,
            writing,
          });
        }
        if begins.goes_on {
          return so_far(fitting, is_certain);
        }
        if !begins.ends.is_empty() {
          return Fits::default();
        }
      }
      let escaped = match writing {
        Writing::Plain => Escaped::Not,
        Writing::Json => escaped_in_json(&bytes[at..]),
        Writing::JsonTwice => escaped_twice(&bytes[at..]),
        // Nobody escapes these, and `50%` at the end of a piece is not held back for them.
        Writing::Address if fitting == start && wanted.is_ascii_alphanumeric() => Escaped::Not,
        Writing::Address => escaped_in_address(&bytes[at..], *wanted),
      };
      // Until here both ways are the same.
      if writing == Writing::Json && matches!(&escaped, Escaped::Is(letter, _) if letter[..] == [b'\\']) {
        branch(Walk {
          at,
          fitting,
          is_certain,
          writing: Writing::JsonTwice,
        });
      }
      match escaped {
        Escaped::Cut => return so_far(fitting, is_certain),
        Escaped::Is(letter, length)
          if matches!(letter[..], [b'\r' | b'\n']) && fitting > start && at - begun <= MOST_NOISE =>
        {
          (at, is_behind_line) = (at + length, true);
          continue;
        }
        Escaped::Is(letter, length) => {
          if self.bare[fitting..].starts_with(&letter) {
            (at, fitting) = (at + length, fitting + letter.len());
            (begun, is_behind_line) = (at, is_behind_line && is_blank(letter[0]));
            is_certain |= !is_blank(letter[0]);
            continue;
          }
        }
        Escaped::Not if byte == wanted => {
          (at, fitting) = (at + 1, fitting + 1);
          (begun, is_behind_line) = (at, is_behind_line && is_blank(*byte));
          is_certain |= !is_blank(*byte);
          continue;
        }
        Escaped::Not => {}
      }
      if fitting == start || at - begun > MOST_NOISE {
        return Fits::default();
      }
      // A list of PowerShell puts the rest of a long line below its beginning, and other blanks around the end of a line can be gone.
      if is_behind_line && is_blank(*byte) {
        at += 1;
        continue;
      }
      match noise(&bytes[at..]) {
        Some(0) if is_behind_line && is_blank(*wanted) => fitting += 1,
        Some(0) if is_certain && fitting - start >= SHORTEST_PIECE => return left_out(bytes, at, fitting - start),
        Some(0) => return Fits::default(),
        Some(noise) => {
          is_behind_line |= matches!(byte, b'\r' | b'\n');
          at += noise;
        }
        None => return so_far(fitting, is_certain),
      }
    }
    match is_certain {
      true => Fits::to(at),
      false => Fits::default(),
    }
  }

  fn ends(&self, bytes: &[u8], from: usize) -> Fits {
    let mut fits = Fits::default();
    let last = self.bare.len().saturating_sub(SHORTEST);
    let is_within_letter = |start: usize| self.bare[start] & 0b1100_0000 == 0b1000_0000;
    for start in (1..=last).filter(|start| !is_within_letter(*start)) {
      let end = self.fits_loosely(bytes, from, start, Writing::Plain);
      if end.end.is_some() {
        return end;
      }
      fits = fits.or(end);
    }
    fits
  }
}

/// Which letters are escaped, and whether a blank is `%20` or `+`, each program decides for itself.
fn escaped_in_address(bytes: &[u8], wanted: u8) -> Escaped {
  let number = match bytes {
    [b'+', ..] if wanted == b' ' => return Escaped::Is(vec![b' '], 1),
    [b'%', number @ ..] => number,
    _ => return Escaped::Not,
  };
  escaped_by_two_digits(number, 3)
}

fn escaped_by_two_digits(number: &[u8], whole_length: usize) -> Escaped {
  let number = &number[..number.len().min(2)];
  if !number.iter().all(u8::is_ascii_hexdigit) {
    return Escaped::Not;
  }
  let number = std::str::from_utf8(number).ok().filter(|number| number.len() == 2);
  match number.and_then(|number| u8::from_str_radix(number, 16).ok()) {
    Some(byte) => Escaped::Is(vec![byte], whole_length),
    None => Escaped::Cut,
  }
}

/// Python escapes in the same way, but for `\'` and `\x1b`.
fn escaped_in_json(bytes: &[u8]) -> Escaped {
  let [b'\\', rest @ ..] = bytes else {
    return Escaped::Not;
  };
  let letter = match rest.first() {
    None => return Escaped::Cut,
    Some(b'n') => '\n',
    Some(b'r') => '\r',
    Some(b't') => '\t',
    Some(b'b') => '\u{8}',
    Some(b'f') => '\u{c}',
    Some(letter @ (b'"' | b'\'' | b'\\' | b'/')) => char::from(*letter),
    Some(b'u') => return escaped_by_number(bytes),
    Some(b'x') => return escaped_by_two_digits(&rest[1..], 4),
    Some(_) => return Escaped::Not,
  };
  Escaped::Is(letter.to_string().into_bytes(), 2)
}

fn escaped_twice(bytes: &[u8]) -> Escaped {
  let once = escaped_in_json(bytes);
  let mut at = match &once {
    Escaped::Is(letter, length) if letter[..] == [b'\\'] => *length,
    _ => return once,
  };
  // `ends` has for each byte of `within` where what stands for it is over.
  let (mut within, mut ends) = (vec![b'\\'], vec![at]);
  loop {
    match escaped_in_json(&within) {
      Escaped::Is(letter, length) => return Escaped::Is(letter, ends[length - 1]),
      Escaped::Not => return once,
      Escaped::Cut => {}
    }
    match (escaped_in_json(&bytes[at..]), bytes.get(at)) {
      (Escaped::Is(letter, length), _) => {
        at += length;
        within.extend(letter);
      }
      (Escaped::Not, Some(byte)) => {
        at += 1;
        within.push(*byte);
      }
      (Escaped::Cut, _) | (_, None) => return Escaped::Cut,
    }
    ends.resize(within.len(), at);
  }
}

fn escaped_by_number(bytes: &[u8]) -> Escaped {
  let mut units = Vec::new();
  for unit in bytes.chunks(6).take(2) {
    let is_begun = unit.iter().zip(0..).all(|(byte, place)| match place {
      0 => *byte == b'\\',
      1 => *byte == b'u',
      _ => byte.is_ascii_hexdigit(),
    });
    let digits = unit.get(2..6).and_then(|digits| std::str::from_utf8(digits).ok());
    match digits.and_then(|digits| u16::from_str_radix(digits, 16).ok()) {
      _ if !is_begun => return Escaped::Not,
      None => return Escaped::Cut,
      Some(number) => units.push(number),
    }
    if let Some(Ok(letter)) = char::decode_utf16(units.iter().copied()).next() {
      return Escaped::Is(letter.to_string().into_bytes(), 6 * units.len());
    }
  }
  match units.len() {
    1 => Escaped::Cut,
    _ => Escaped::Not,
  }
}

const DOTS: [&[u8]; 2] = [b"...", "\u{2026}".as_bytes()];

/// A table of PowerShell ends a long value with three dots, and an error of it has them in the middle.
fn left_out(bytes: &[u8], at: usize, fitting: usize) -> Fits {
  let rest = &bytes[at..];
  if DOTS.iter().any(|dots| rest.starts_with(dots)) {
    return Fits::to(at);
  }
  match DOTS.iter().any(|dots| dots.starts_with(rest)) {
    true => Fits::so_far(fitting),
    false => Fits::default(),
  }
}

fn is_blank(byte: u8) -> bool {
  matches!(byte, b' ' | b'\t')
}

/// `None` if it goes on behind the end.
fn noise(bytes: &[u8]) -> Option<usize> {
  match bytes {
    [b'\r' | b'\n' | 0, ..] => Some(1),
    [b' ' | b'\t', ..] => {
      let blanks = bytes.iter().take_while(|byte| is_blank(**byte)).count();
      match bytes.get(blanks) {
        Some(b'\r' | b'\n') => Some(blanks),
        None if blanks < MOST_NOISE => None,
        _ => Some(0),
      }
    }
    [0x1b] => None,
    [0x1b, b'[', rest @ ..] => {
      let end = rest
        .iter()
        .take(MOST_NOISE)
        .position(|byte| (0x40..=0x7e).contains(byte));
      match end {
        Some(end) => Some(end + 3),
        None if rest.len() < MOST_NOISE => None,
        None => Some(0),
      }
    }
    _ => Some(0),
  }
}

impl Hidden {
  pub fn add(&self, secret: &Secret) {
    let parts = parts(secret.reveal(), LONGEST_LINE_BEGIN);
    self.add_all(parts.into_iter().filter(|value| hides_something(value)));
    let is_no_word = |value: &&str| value.len() >= SHORTEST && !value.chars().all(char::is_alphabetic);
    let parts = self::parts(secret.reveal(), SHORTEST);
    add_to(&self.in_failures, parts.into_iter().filter(is_no_word));
  }

  /// One that is known to be a key or a password. If it is a plain word, or short, it is hidden [`Self::in_failures`] alone.
  pub fn add_credential(&self, secret: &Secret) {
    self.add(secret);
    let parts = parts(secret.reveal(), SHORTEST_PIECE);
    let is_enough = |value: &&str| value.len() >= SHORTEST_PIECE;
    add_to(&self.in_failures, parts.into_iter().filter(is_enough));
  }

  /// For why a server has failed: a hole more in it does no harm, other than in an answer.
  pub fn in_failures(&self) -> Self {
    Self {
      forms: self.in_failures.clone(),
      in_failures: self.in_failures.clone(),
    }
  }

  /// Whatever the value is, a plain word as well.
  pub fn add_any(&self, secret: &Secret) {
    let parts = parts(secret.reveal(), SHORTEST);
    self.add_all(parts.into_iter().filter(|value| value.chars().count() >= SHORTEST));
  }

  fn add_all<'a>(&self, values: impl Iterator<Item = &'a str>) {
    let values: Vec<_> = values.collect();
    add_to(&self.forms, values.iter().copied());
    add_to(&self.in_failures, values.into_iter());
  }

  pub fn text(&self, text: String) -> String {
    let (covered, _) = self.cover(b"", text.as_bytes(), true);
    covered.map_or(text, |bytes| String::from_utf8_lossy(&bytes).into_owned())
  }

  /// `None` if there is nothing to cover. Unlike [`Self::text`] it finds a value also where both `/` and `\\` stand in it.
  pub fn path(&self, path: &str) -> Option<String> {
    if cfg!(not(windows)) {
      let covered = self.text(path.to_owned());
      return (covered != path).then_some(covered);
    }
    let slashed = path.replace('\\', "/");
    let covered = self
      .text(self.text(slashed.clone()).replace('/', "\\"))
      .replace('\\', "/");
    (covered != slashed).then(|| match path.contains('\\') {
      true => covered.replace('/', "\\"),
      false => covered,
    })
  }

  /// As [`Covered`] gives it: the half of a value with which it ends goes too.
  pub fn text_to_its_end(&self, text: &str) -> String {
    let mut covered = Covered::new(self.clone());
    let mut bytes = covered.add(text.as_bytes());
    bytes.extend(covered.end());
    String::from_utf8_lossy(&bytes).into_owned()
  }

  pub fn finds_something(&self, text: &str) -> bool {
    self.cover(b"", text.as_bytes(), true).0.is_some()
  }

  /// For a text that somebody has cut, maybe in the middle of a value: what is there of that goes too.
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

  /// A key of digits only may come back as a number.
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
        if self.has_key(&number.to_string()) || self.is_a_value(number) {
          *value = MARK.into();
        }
      }
      Json::Null | Json::Bool(_) => {}
    }
  }

  /// By what it counts, for a number has no zeros in front and only some 17 digits.
  fn is_a_value(&self, number: &serde_json::Number) -> bool {
    let number = number.as_f64();
    let forms = self.forms();
    number.is_some() && forms.iter().any(|form| form.text.parse().ok() == number)
  }

  /// A shorter value does not count: it could be there by chance, and be guessed.
  pub fn has_key(&self, text: &str) -> bool {
    self.forms().iter().any(|form| form.is_key && text.contains(&form.text))
  }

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

  pub fn bytes(&self, bytes: &mut Vec<u8>) {
    if let (Some(covered), _) = self.cover(b"", bytes, true) {
      *bytes = covered;
    }
  }

  /// In bytes, and in their order.
  pub fn places_in(&self, text: &str) -> Vec<Range<usize>> {
    self.places(b"", text.as_bytes(), true).0
  }

  /// `None` if nothing is hidden in it. It stops where [`Self::places`] does.
  fn cover(&self, before: &[u8], bytes: &[u8], is_all: bool) -> (Option<Vec<u8>>, usize) {
    let (places, at) = self.places(before, bytes, is_all);
    if places.is_empty() {
      return (None, at);
    }
    let (mut covered, mut copied) = (Vec::new(), 0);
    for place in places {
      covered.extend_from_slice(&bytes[copied..place.start]);
      covered.extend_from_slice(MARK.as_bytes());
      copied = place.end;
    }
    covered.extend_from_slice(&bytes[copied..at]);
    (Some(covered), at)
  }

  /// Unless this is all, it stops before what could be the beginning of a value, and says where. `before` is what came last until
  /// now.
  fn places(&self, before: &[u8], bytes: &[u8], is_all: bool) -> (Vec<Range<usize>>, usize) {
    let forms = self.forms();
    let mut begins = [false; 256];
    for byte in forms.iter().flat_map(Form::can_begin_with) {
      begins[usize::from(byte)] = true;
    }
    for escape in [b'\\', b'%'] {
      begins[usize::from(escape)] = !forms.is_empty();
    }
    let (mut places, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
      let is_behind_dots = !forms.is_empty() && is_behind_dots(before, &bytes[..at]);
      if !begins[usize::from(bytes[at])] && !is_behind_dots {
        at += 1;
        continue;
      }
      match reaches(&forms, bytes, at, is_behind_dots, is_all) {
        Reach::GoesOnFrom(from) if from - at <= LONGEST_CHAIN => break,
        Reach::To(end) | Reach::GoesOnFrom(end) => {
          places.push(at..end);
          at = end;
        }
        Reach::Nowhere => at += 1,
      }
    }
    (places, at)
  }

  fn is_much_of_one(&self, before: &[u8], bytes: &[u8], from: usize) -> bool {
    let is_behind_dots = is_behind_dots(before, &bytes[..from]);
    let is_much = |form: &Form| {
      let fits = match is_behind_dots {
        true => form.fits(bytes, from).or(form.ends(bytes, from)),
        false => form.fits(bytes, from),
      };
      fits.so_far.is_some_and(|fits| form.is_much(fits))
    };
    self.forms().iter().any(is_much)
  }

  fn forms(&self) -> RwLockReadGuard<'_, Vec<Form>> {
    self.forms.read().unwrap_or_else(PoisonError::into_inner)
  }
}

fn add_to<'a>(forms: &Forms, values: impl Iterator<Item = &'a str>) {
  let mut forms = forms.write().unwrap_or_else(PoisonError::into_inner);
  for value in values {
    let is_key = value.len() >= KEY;
    for (text, is_value) in spellings(value).iter().flat_map(|value| written(value)) {
      match forms.iter_mut().find(|form| form.text == text) {
        Some(known) => {
          known.is_key |= is_key;
          known.is_value |= is_value;
        }
        None => forms.push(Form::new(text, is_key, is_value)),
      }
    }
  }
  // Where one is a part of another, the longer one goes first and leaves no rest.
  forms.sort_by_key(|form| std::cmp::Reverse(form.text.len()));
}

enum Reach {
  Nowhere,
  To(usize),
  /// Here begins the first value that could go on behind the end of the bytes, or one that reaches into it.
  GoesOnFrom(usize),
}

/// Two values can overlap, and then nothing is left of either. If the bytes are all there is, none goes on.
fn reaches(forms: &[Form], bytes: &[u8], from: usize, is_behind_dots: bool, is_all: bool) -> Reach {
  // Only those that reach further than all before them, and not those that are over: a long line can be full of them.
  let mut found = VecDeque::new();
  let (mut end, mut at) = (None, from);
  loop {
    let whole = forms.iter().map(|form| form.fits(bytes, at));
    let ends = forms.iter().filter(|_| is_behind_dots && at == from);
    let fits = whole
      .chain(ends.map(|form| form.ends(bytes, at)))
      .fold(Fits::default(), Fits::or);
    if let Some(further) = fits.end.filter(|_| fits.end > end) {
      found.push_back((at, further));
      end = fits.end;
    }
    while found.pop_front_if(|(_, end)| *end <= at).is_some() {}
    if fits.so_far.is_some() && !is_all {
      return Reach::GoesOnFrom(found.front().map_or(at, |(begin, _)| *begin));
    }
    at += 1;
    match end {
      None => return Reach::Nowhere,
      Some(end) if at >= end => return Reach::To(end),
      Some(_) => {}
    }
  }
}

fn is_behind_dots(before: &[u8], bytes: &[u8]) -> bool {
  DOTS.iter().any(|dots| match dots.len().checked_sub(bytes.len()) {
    None | Some(0) => bytes.ends_with(dots),
    Some(missing) => before.ends_with(&dots[..missing]) && *bytes == dots[missing..],
  })
}

fn parts(whole: &str, shortest_line: usize) -> Vec<&str> {
  let whole = whole.trim();
  // A server repeats the key and not the `Bearer` before it, and of a key file maybe one line. Its first line,
  // `-----BEGIN PRIVATE KEY-----`, is no secret, and tools are described with it.
  let after_scheme = whole.split_once(' ').map(|(_, key)| key.trim());
  let lines = whole.lines().map(str::trim);
  let lines = lines.filter(|line| line.len() >= shortest_line && !line.starts_with("-----"));
  let values = [whole].into_iter().chain(after_scheme).chain(lines);
  // What a server says loses its full stop within a sentence of ours, and so does a value that it ends with.
  values.flat_map(|value| [value, value.trim_end_matches('.')]).collect()
}

/// A value can be a plain word like `test` or `postgres`. To hide it would tear holes into every answer.
fn hides_something(value: &str) -> bool {
  let is_mixed =
    value.contains(char::is_alphabetic) && value.contains(|c: char| !c.is_alphabetic() && !c.is_whitespace());
  value.len() >= KEY || value.len() >= SHORTEST && is_mixed
}

/// Windows takes `/` and `\\` for the same, so a value with one of them can be in a path with the other.
fn spellings(value: &str) -> Vec<String> {
  let mut all = vec![value.to_owned()];
  if cfg!(windows) && value.contains(['/', '\\']) {
    all.extend([value.replace('\\', "/"), value.replace('/', "\\")]);
    all.dedup();
  }
  all
}

/// `true` for what a program may escape in its own way.
fn written(form: &str) -> Vec<(String, bool)> {
  let json = Json::from(form).to_string();
  let json = json[1..json.len() - 1].to_owned();
  let slashed = json.replace('/', "\\/");
  let address = url::form_urlencoded::byte_serialize(form.as_bytes()).collect();
  let mut written = vec![
    (form.to_owned(), true),
    (json, false),
    (slashed, false),
    (address, false),
  ];
  if !form.is_ascii() {
    // Two letters of a code page can look like one of UTF-8, so the whole of it is read as well.
    let pages = system::in_code_pages(form).into_iter();
    let read = pages.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let read = read.chain(system::misread(form));
    let is_left = |text: &String| {
      text
        .chars()
        .any(|letter| !matches!(letter, '?' | char::REPLACEMENT_CHARACTER | ' '))
    };
    written.extend(read.filter(is_left).map(|text| (text, true)));
  }
  written
}

pub struct Covered {
  hidden: Hidden,
  waiting: Vec<u8>,
  last: Vec<u8>,
}

impl Covered {
  pub fn new(hidden: Hidden) -> Self {
    Self::behind(hidden, Vec::new())
  }

  /// `last` is what came right before, and is not given back.
  pub fn behind(hidden: Hidden, last: Vec<u8>) -> Self {
    Self {
      hidden,
      waiting: Vec::new(),
      last,
    }
  }

  pub fn add(&mut self, piece: &[u8]) -> Vec<u8> {
    self.waiting.extend_from_slice(piece);
    let (covered, done) = self.hidden.cover(&self.last, &self.waiting, false);
    let rest = self.waiting.split_off(done);
    self.last.extend_from_slice(&self.waiting[done.saturating_sub(3)..]);
    self.last.drain(..self.last.len().saturating_sub(3));
    let shown = std::mem::replace(&mut self.waiting, rest);
    covered.unwrap_or(shown)
  }

  pub fn waiting(&self) -> &[u8] {
    &self.waiting
  }

  /// The program can have been ended in the middle of a value.
  pub fn end(&mut self) -> Vec<u8> {
    let mut rest = std::mem::take(&mut self.waiting);
    let cut = (0..rest.len()).find(|from| self.hidden.is_much_of_one(&self.last, &rest, *from));
    // The one that was cut can begin within another.
    let cut = cut.map(|cut| {
      let forms = self.hidden.forms();
      let reaches_into_it = |from: &usize| {
        let is_behind_dots = is_behind_dots(&self.last, &rest[..*from]);
        matches!(reaches(&forms, &rest, *from, is_behind_dots, true), Reach::To(end) if end > cut)
      };
      (0..cut).find(reaches_into_it).unwrap_or(cut)
    });
    rest.truncate(cut.unwrap_or(rest.len()));
    if let (Some(covered), _) = self.hidden.cover(&self.last, &rest, true) {
      rest = covered;
    }
    rest.extend(cut.iter().flat_map(|_| MARK.bytes()));
    rest
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const TOKEN: &str = "made-up/Token.4711";

  fn hidden(secrets: &[&str]) -> Hidden {
    let hidden = Hidden::default();
    secrets.iter().for_each(|secret| hidden.add_any(&Secret::new(*secret)));
    hidden
  }

  fn in_pieces(hidden: &Hidden, said: &[u8], size: usize) -> String {
    let mut covered = Covered::new(hidden.clone());
    let mut shown: Vec<_> = said.chunks(size).flat_map(|piece| covered.add(piece)).collect();
    shown.extend(covered.end());
    String::from_utf8(shown).unwrap()
  }

  #[test]
  fn secrets_are_blacked_out_wherever_a_stream_cuts_them() {
    let hidden = hidden(&[TOKEN]);
    let said = format!("made-up \u{fc} {TOKEN}{TOKEN}, made-up/{TOKEN}\nmade-up/Tok\n");
    for size in 1..=said.len() {
      let shown = in_pieces(&hidden, said.as_bytes(), size);
      assert_eq!(
        shown,
        "made-up \u{fc} [hidden][hidden], made-up/[hidden]\nmade-up/Tok\n".replace("made-up/Tok\n", "[hidden]"),
        "{size}"
      );
    }
    let mut covered = Covered::new(hidden);
    assert_eq!(covered.add(b"go on? ma"), b"go on? ");
    assert_eq!(covered.add(b"ybe\n"), b"maybe\n");
    assert_eq!((covered.add(b"made-up/Tok"), covered.end()), (Vec::new(), MARK.into()));
    assert_eq!((covered.add(b"mad"), covered.end()), (Vec::new(), b"mad".to_vec()));
  }

  #[test]
  fn secrets_are_found_in_a_path_with_either_sign_between_its_folders() {
    let hidden = hidden(&["alpha\\beta99", "gamma/delta99"]);
    assert_eq!(hidden.path("src/alpha.txt"), None);
    assert_eq!(
      hidden.path("src/gamma/delta99.txt").as_deref(),
      Some("src/[hidden].txt")
    );
    if cfg!(windows) {
      assert_eq!(hidden.path("src/alpha/beta99.txt").as_deref(), Some("src/[hidden].txt"));
      assert_eq!(
        hidden.path("C:\\a\\gamma\\delta99.txt").as_deref(),
        Some("C:\\a\\[hidden].txt")
      );
      assert_eq!(
        hidden.path("C:\\a\\alpha\\beta99.txt").as_deref(),
        Some("C:\\a\\[hidden].txt")
      );
      let call = serde_json::json!({"path": "src/alpha/beta99.txt"}).to_string();
      assert_eq!(hidden.text(call), r#"{"path":"src/[hidden].txt"}"#);
      assert_eq!(hidden.text("in src\\gamma\\delta99.txt".into()), "in src\\[hidden].txt");
    }
  }

  #[test]
  fn secrets_are_blacked_out_however_they_are_printed() {
    let hidden = hidden(&[TOKEN]);
    let (one, other) = TOKEN.split_at(9);
    let in_utf_16: Vec<u8> = TOKEN.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for said in [
      TOKEN.to_owned(),
      TOKEN.replace('/', "\\/"),
      TOKEN.replace('/', "%2F"),
      format!("{one}\r\n{other}"),
      format!("{one}  \r\n          {other}"),
      format!("{one}\x1b[31;1m{other}"),
    ] {
      assert_eq!(hidden.text(format!("<{said}>")), "<[hidden]>", "{said:?}");
      for size in [1, 3, 7] {
        assert_eq!(in_pieces(&hidden, format!("<{said}>").as_bytes(), size), "<[hidden]>");
      }
    }
    assert_eq!(in_pieces(&hidden, &in_utf_16, 5), "[hidden]\0");
    // As a table of PowerShell cuts it.
    assert_eq!(
      hidden.text(format!("TOKEN {one}Tok... x")),
      format!("TOKEN {one}Tok... x")
    );
    assert_eq!(hidden.text("TOKEN made-up/To... x".into()), "TOKEN [hidden]... x");
    assert_eq!(in_pieces(&hidden, b"TOKEN made-up/To... x", 1), "TOKEN [hidden]... x");
    assert_eq!(hidden.text("made-up/Today, mad...".into()), "made-up/Today, mad...");
    for size in 1..40 {
      let said = b"(refused: made-u...n.4711:String) Loading... n.4711 ...4711 ...en.4711";
      let shown = "(refused: [hidden]...[hidden]:String) Loading... n.4711 ...4711 ...[hidden]";
      assert_eq!(in_pieces(&hidden, said, size), shown, "{size}");
    }
    let mut covered = Covered::new(hidden.clone());
    assert_eq!(covered.add(b"Loading..."), b"Loading...");
  }

  #[test]
  fn secrets_of_several_lines_are_blacked_out_line_by_line_with_any_ends() {
    let key = "-----BEGIN KEY-----\nfirst-line\nsecond\nab==\n-----END KEY-----";
    let hidden = hidden(&[key]);
    for ends in ["\n", "\r\n", "\r"] {
      let said = format!("a\n{}\nb", key.replace('\n', ends));
      for size in [1, 2, 5, 100] {
        assert_eq!(
          in_pieces(&hidden, said.as_bytes(), size),
          "a\n[hidden]\nb",
          "{ends:?} {size}"
        );
      }
    }
    assert_eq!(
      hidden.text("it has first-line, second.".into()),
      "it has [hidden], [hidden]."
    );
    assert_eq!(hidden.text(Json::from(key).to_string()), "\"[hidden]\"");
  }

  #[test]
  fn secrets_with_lines_that_are_indented_are_blacked_out_as_a_whole() {
    let far = format!("pin:\n{}4711", " ".repeat(1000));
    for value in [
      "pin:\n  4711",
      "pin:  \n\t4711",
      "pin:\n\n  \n  4711",
      "a b\n c d\n e",
      &far,
    ] {
      let hidden = hidden(&[value]);
      let in_json = Json::from(value).to_string();
      for said in [
        value.to_owned(),
        value.replace('\n', "\r\n"),
        in_json[1..in_json.len() - 1].to_owned(),
      ] {
        for size in [1, 2, 5, 2000] {
          let shown = in_pieces(&hidden, format!("<{said}>").as_bytes(), size);
          assert_eq!(shown, "<[hidden]>", "{said:?} {size}");
        }
      }
    }
    let hidden = hidden(&["pin:  \n    4711"]);
    for said in ["pin:\n4711", "pin:\r\n  4711", "pin:\n        4711"] {
      assert_eq!(hidden.text(format!("<{said}>")), "<[hidden]>", "{said:?}");
    }
    let in_utf_16: Vec<u8> = "pin:  \r\n    4711".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(in_pieces(&hidden, &in_utf_16, 5), "[hidden]\0");
    assert_eq!(hidden.text("pin: 4711".into()), "pin: 4711");
  }

  #[test]
  fn secrets_are_blacked_out_with_whatever_a_writer_of_json_escapes() {
    let hidden = hidden(&["Tom&Jerry'99", "<a \"b\" \\ \u{fc}/\u{1f511}>", "one&\n  two"]);
    for said in [
      r"Tom\u0026Jerry\u002799",
      r"Tom&Jerry\u002799",
      r"\u0054om\u0026Jerry'99",
      r#"\u003ca \"b\" \\ \u00fc/\ud83d\udd11\u003e"#,
      r"\u003Ca \u0022b\u0022 \\ \u00FC\/\uD83D\uDD11\u003E",
      r"one\u0026\r\n  two",
    ] {
      for size in 1..said.len() + 3 {
        let shown = in_pieces(&hidden, format!("\"{said}\"").as_bytes(), size);
        assert_eq!(shown, "\"[hidden]\"", "{said} {size}");
      }
    }
    for said in [r"Tom\u0027Jerry", r"C:\users\u00", r"\ud83d\ud83d", "\\"] {
      for size in 1..said.len() + 1 {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), said, "{size}");
      }
    }
  }

  #[test]
  fn secrets_are_blacked_out_however_an_address_escapes_them() {
    let hidden = hidden(&["Qx8~made up/4711", "probe-Value&'<31337>", "\u{fc}+ber%\n  4711"]);
    for said in [
      "Qx8~made%20up%2F4711",
      "Qx8~made%20up%2f4711",
      "Qx8%7Emade+up%2F4711",
      "Qx8~made%20up/4711",
      "Qx8~made+up/4711",
      "probe-Value%26'%3C31337%3E",
      "probe-Value%26%27%3C31337%3E",
      "probe%2DValue&'%3c31337%3e",
      "%C3%BC%2Bber%25%0A%20%204711",
      "%c3%bc+ber%25%0D%0A++4711",
    ] {
      for size in 1..said.len() + 5 {
        let shown = in_pieces(&hidden, format!("?k={said}&b").as_bytes(), size);
        assert_eq!(shown, "?k=[hidden]&b", "{said} {size}");
      }
    }
    for said in ["Qx8%2Fmade", "100% of %20 and %C3%A4", "50%"] {
      for size in 1..said.len() + 1 {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), said, "{size}");
      }
    }
    let mut covered = Covered::new(self::hidden(&[TOKEN]));
    assert_eq!(covered.add(b"50%"), b"50%");
  }

  #[test]
  fn secrets_are_blacked_out_in_a_code_page_that_lacks_some_of_their_letters() {
    let hidden = hidden(&["Z\u{fc} \u{20ac}rich+100%/key=="]);
    for said in [
      b"Z\x81 ?rich+100%/key==".as_slice(),
      b"Z\xfc \x80rich+100%/key==",
      b"Z? ?rich+100%/key==",
      b"Z\xef\xbf\xbd ?rich+100%/key==",
      b"Z\xef\xbf\xbd \xef\xbf\xbdrich+100%/key==",
      b"Z\xc3\xbc \xe2\x82\xacrich+100%/key==",
      b"Z\x81 \r\n   ?rich+100%/key==",
      b"Z\x81 ?ri\x1b[31mch+100%\\/key==",
    ] {
      let said = [b"<", said, b">"].concat();
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, &said, size), "<[hidden]>", "{said:?} {size}");
      }
    }
    let in_utf_16: Vec<u8> = "Z\u{fc} \u{20ac}rich+100%/key=="
      .encode_utf16()
      .flat_map(u16::to_le_bytes)
      .collect();
    for size in 1..=in_utf_16.len() {
      assert_eq!(in_pieces(&hidden, &in_utf_16, size), "[hidden]\0", "{size}");
    }
    assert_eq!(
      in_pieces(&hidden, b"(Z\x81 ?r...0%/key==:String)", 3),
      "([hidden]...[hidden]:String)"
    );
    for said in ["Zoo ?rich", "Z? really?", "why?"] {
      assert_eq!(hidden.text(said.into()), said);
    }
  }

  #[test]
  fn secrets_are_blacked_out_however_many_marks_stand_for_a_letter() {
    let mark = "\u{fffd}";
    let cases = [
      (
        "Z\u{fc}rich+100%/key==",
        vec!["Z??rich+100%/key==".into(), format!("Z{mark}{mark}rich+100%/key==")],
      ),
      (
        "Z\u{fc}?rich+100%/key==",
        vec!["Z??rich+100%/key==".into(), "Z???rich+100%/key==".into()],
      ),
      (
        "key-\u{1f511}-rich+100",
        vec![
          "key-?-rich+100".into(),
          "key-??-rich+100".into(),
          "key-????-rich+100".into(),
          format!("key-{mark}-rich+100"),
          format!("key-{}-rich+100", mark.repeat(4)),
          "key-\\U0001f511-rich+100".into(),
        ],
      ),
      (
        "key-\u{fc}\u{20ac}-rich+100",
        vec![
          "key-??-rich+100".into(),
          "key-???-rich+100".into(),
          "key-?????-rich+100".into(),
          format!("key-{}-rich+100", mark.repeat(5)),
          "key-\\xfc\\u20ac-rich+100".into(),
        ],
      ),
      (
        "rich+100-\u{fc}\u{20ac}",
        vec!["rich+100-??".into(), "rich+100-?????".into()],
      ),
    ];
    for (value, written) in cases {
      let hidden = hidden(&[value]);
      for said in written {
        let said = format!("<{said}>");
        for size in 1..=said.len() {
          assert_eq!(in_pieces(&hidden, said.as_bytes(), size), "<[hidden]>", "{said} {size}");
        }
      }
    }
  }

  #[test]
  fn secrets_are_blacked_out_as_python_prints_bytes() {
    let cases = [
      (
        "Z\u{fc} \u{20ac}rich+100%/key==",
        r"b'Z\xc3\xbc \xe2\x82\xacrich+100%/key=='",
        "b'[hidden]'",
      ),
      (
        "\u{c3}\u{fc}-\u{1f511}\\rich",
        r"b'\xc3\x83\xc3\xbc-\xf0\x9f\x94\x91\\rich'",
        "b'[hidden]'",
      ),
      ("\u{c3}\u{fc}-rich+100", r"'\xc3\xfc-rich+100'", "'[hidden]'"),
      (
        "it's \"\u{fc}\"\t\u{1b}\u{7f}\n rich",
        r#"b'it\'s "\xc3\xbc"\t\x1b\x7f\n rich'"#,
        "b'[hidden]'",
      ),
      ("it's-\"made-up\"", r#"b'it\'s-"made-up"'"#, "b'[hidden]'"),
      (
        "Z\u{fc} \u{20ac}rich+100%/key==",
        r#""b'Z\\xc3\\xbc \\xe2\\x82\\xacrich+100%/key=='""#,
        "\"b'[hidden]'\"",
      ),
      (
        "Z\u{fc} \u{20ac}rich+100%/key==",
        r"b'Z\\xfc \\u20acrich+100%/key=='",
        "b'[hidden]'",
      ),
      ("\u{fc}\\\u{1f511}-rich", r"b'\\xfc\\\\\\U0001f511-rich'", "b'[hidden]'"),
      (
        "it's \"\u{fc}\"\t\u{1b}\u{7f}\n rich",
        r#""b'it\\'s \"\\xc3\\xbc\"\\t\\x1b\\x7f\\n rich'""#,
        "\"b'[hidden]'\"",
      ),
      (
        "it's \"\u{fc}\"\t\u{1b}\u{7f}\n rich",
        r#"['b\'it\\\'s "\\xc3\\xbc"\\t\\x1b\\x7f\\n rich\'']"#,
        r"['b\'[hidden]\'']",
      ),
      (
        "<\u{1f511}>&rich",
        r#""\"\\u003c\\ud83d\\udd11\\u003e\\u0026rich\"""#,
        r#""\"[hidden]\"""#,
      ),
      ("Z\u{fc}rich9\\", r"b'Z\\xfcrich9\\\\'", "b'[hidden]'"),
      ("Z\u{fc}rich9\\", r#""b'Z\\xc3\\xbcrich9\\\\'""#, "\"b'[hidden]'\""),
      ("Z\u{fc}rich9\\", r"Z\\xfcrich9\\\\", "[hidden]"),
      ("made-up9\\", r"b'made-up9\\\\'", "b'[hidden]'"),
      ("made-up9\\", r"'made-up9\' made-up9\ 1", "'[hidden]' [hidden] 1"),
    ];
    for (value, said, shown) in cases {
      let hidden = hidden(&[value]);
      assert_eq!(hidden.text(said.into()), shown);
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), shown, "{said} {size}");
      }
    }
    let hidden = hidden(&["Z\u{fc} \u{20ac}rich+100%/key=="]);
    for said in [
      r"b'Z\xc3\xa4 \xe2\x82\xacrich'",
      r"C:\xampp\x",
      r"Z\xc3",
      r#""b'Z\\xc3\\xa4 \\xe2\\x82\\xacrich'""#,
      r"b'Z\\xe4 \\u20acrich'",
      r"C:\\xampp\\x",
      r"Z\\xc3",
    ] {
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), said, "{size}");
      }
    }
  }

  #[test]
  fn secrets_of_many_letters_do_not_double_the_work_with_each_mark() {
    let hidden = hidden(&[&format!("{}key", "\u{43f}".repeat(60))]);
    let said = "?".repeat(300);
    assert_eq!(hidden.text(said.clone()), said);
    assert_eq!(hidden.text("?".repeat(90) + "key"), MARK);
  }

  #[test]
  fn secrets_in_another_script_do_not_take_every_word_of_it() {
    let hidden = hidden(&["\u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}"]);
    for said in [
      "??????",
      "\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}",
      "\u{441}\u{43b}\u{43e}\u{432}\u{430}\u{440}\u{44c}",
    ] {
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), said, "{size}");
      }
    }
  }

  #[cfg(windows)]
  #[test]
  fn secrets_are_blacked_out_as_a_program_shows_them_that_has_misread_them() {
    let value = "Z\u{fc} \u{20ac}rich+100%/key==";
    let hidden = hidden(&[value]);
    let shown = system::misread(value).into_iter().map(String::into_bytes);
    let in_pages = system::in_code_pages(value);
    let as_python_prints_them = in_pages.iter().map(|said| said.escape_ascii().to_string().into_bytes());
    for said in shown.chain(as_python_prints_them).chain(in_pages.clone()) {
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, &said, size), MARK, "{said:?} {size}");
      }
    }
  }

  #[test]
  fn secrets_that_overlap_leave_nothing_of_each_other() {
    let hidden = hidden(&["foobar", "barbaz", "foobarbaz-and-more", "hunter"]);
    for size in 1..30 {
      let said = b"foobarbaz foobarbaz-and-more foobarbar hunters 12";
      let shown = "[hidden] [hidden] [hidden]bar [hidden]s 12";
      assert_eq!(in_pieces(&hidden, said, size), shown, "{size}");
    }
  }

  #[test]
  fn secrets_do_not_keep_a_stream_for_ever() {
    let mut covered = Covered::new(hidden(&[TOKEN]));
    covered.add(b"m");
    let lines = covered.add(&b"\n".repeat(1000));
    assert_eq!(lines.len(), 1001);
    let mut covered = Covered::new(Hidden::default());
    assert_eq!(covered.add(b"made-up"), b"made-up");
  }

  #[test]
  fn secrets_that_overlap_for_ever_are_not_held_back_for_ever() {
    let written = "abab12".repeat(10_000);
    for before in ["", "..."] {
      let mut covered = Covered::new(hidden(&["abab12abab"]));
      let mut shown = covered.add(before.as_bytes());
      for piece in written.as_bytes().chunks(1000) {
        shown.extend(covered.add(piece));
        assert!(covered.waiting.len() < 2 * LONGEST_CHAIN, "{}", covered.waiting.len());
      }
      shown.extend(covered.add(b"abab, and more"));
      shown.extend(covered.end());
      let shown = String::from_utf8(shown).unwrap();
      assert_eq!(shown.replace(MARK, ""), format!("{before}, and more"));
    }
  }

  #[test]
  fn secrets_leave_nothing_where_another_begins_in_them_and_is_cut() {
    let mut covered = Covered::new(hidden(&["first-12345678", "12345678-second"]));
    let mut shown = covered.add(b"It is first-12345678");
    shown.extend(covered.end());
    assert_eq!(String::from_utf8(shown).unwrap(), "It is [hidden]");
  }

  #[test]
  fn secrets_that_are_abbreviated_leave_nothing_at_the_end_of_a_stream() {
    for (secrets, said, shown) in [
      (vec!["abc-1234567a"], "abc-...1234567a", "[hidden]...[hidden]"),
      (
        vec!["abc-1234567a"],
        "abc-\u{2026}1234567a\n",
        "[hidden]\u{2026}[hidden]\n",
      ),
      (vec!["abc-1234567890"], "abc-...12345678", "[hidden]...[hidden]"),
      (vec!["abc-1234567890"], "abc-...123", "[hidden]...123"),
      (
        vec!["first-12345678", "12345678-second"],
        "...t-12345678",
        "...[hidden]",
      ),
    ] {
      let hidden = hidden(&secrets);
      for size in 1..=said.len() {
        assert_eq!(in_pieces(&hidden, said.as_bytes(), size), shown, "{said:?} {size}");
      }
    }
  }
}
