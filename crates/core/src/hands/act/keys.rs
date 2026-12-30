use crate::hands::{SYSTEM, Trouble};

#[cfg_attr(windows, path = "keys/windows.rs")]
#[cfg_attr(target_os = "macos", path = "keys/mac.rs")]
mod system;

pub use system::*;
use system::{CAN_BE_HELD, HELD, KNOWN, NAMED, OF_THE_SYSTEM};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
  pub held: Vec<Key>,
  pub key: Key,
}

impl From<Key> for Stroke {
  fn from(key: Key) -> Self {
    Self { held: Vec::new(), key }
  }
}

/// What has to be held with a key, as Windows counts it.
pub const SHIFT: u8 = 1;
/// The same as Ctrl and Alt.
pub const ALT_GR: u8 = 6;

pub trait Layout {
  /// The key and what has to be held with it, while Caps Lock is off.
  fn key_of(&self, sign: char) -> Option<(Key, u8)>;

  /// `None` as well for a key that waits for the next one, to put an accent on it.
  fn typed_by(&self, key: Key, held: u8) -> Option<char>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
  Of(char),
  Enter,
  Tab,
}

/// A field for text takes other signs that cannot be seen for commands: the third of them copies.
pub fn signs(text: &str) -> Result<Vec<Sign>, Trouble> {
  let text = text.replace("\r\n", "\n");
  let signs = text.chars().map(|sign| match sign {
    '\n' | '\r' => Ok(Sign::Enter),
    '\t' => Ok(Sign::Tab),
    sign if sign.is_control() => Err(Trouble::Refused(
      "The text has a sign in it that cannot be seen. Use `key` for keys, and `type` for text.".into(),
    )),
    sign => Ok(Sign::Of(sign)),
  });
  signs.collect()
}

pub fn stroke(said: &str, board: &Board) -> Result<Stroke, Trouble> {
  let mut names = names(said);
  let last = names.pop().unwrap_or_default();
  let mut held = held(&names, said)?;
  let key = match held_key(&last) {
    Some(key) if Some(key) == OPENS_THE_MENU && held.is_empty() => key,
    Some(_) => {
      return Err(Trouble::Refused(format!(
        "`{said}` only holds keys. Name the one to press as well."
      )));
    }
    None => key(&last, &mut held, board).ok_or_else(|| unknown(&last))?,
  };
  match leads_out(&held, key) {
    true => Err(of_the_system(said)),
    false => Ok(Stroke { held, key }),
  }
}

pub fn only_held(said: &str) -> Result<Vec<Key>, Trouble> {
  held(&names(said), said)
}

/// `ctrl++` is ctrl and plus.
fn names(said: &str) -> Vec<String> {
  let said = said.trim().to_lowercase();
  let said = match said.strip_suffix('+') {
    Some(before) if before.is_empty() || before.ends_with('+') => format!("{before}plus"),
    _ => said,
  };
  if said.is_empty() {
    return Vec::new();
  }
  said.split('+').map(|name| name.trim().to_owned()).collect()
}

fn held(names: &[String], said: &str) -> Result<Vec<Key>, Trouble> {
  let mut held = Vec::new();
  for name in names {
    if OF_THE_SYSTEM.contains(&&**name) {
      return Err(of_the_system(said));
    }
    let key = held_key(name).ok_or_else(|| {
      Trouble::Refused(format!(
        "`{name}` cannot be held. The keys that can be are {CAN_BE_HELD}."
      ))
    })?;
    if !held.contains(&key) {
      held.push(key);
    }
  }
  Ok(held)
}

fn held_key(name: &str) -> Option<Key> {
  HELD.iter().find(|(known, _)| *known == name).map(|(_, key)| *key)
}

fn key(name: &str, held: &mut Vec<Key>, board: &Board) -> Option<Key> {
  if let Some((_, key)) = NAMED.iter().find(|(known, _)| *known == name) {
    return Some(*key);
  }
  if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<u16>().ok()) {
    return function_key(number);
  }
  let mut signs = name.chars();
  let (Some(only), None) = (signs.next(), signs.next()) else {
    return None;
  };
  match only {
    'a'..='z' | '0'..='9' => letter_or_digit(only, board),
    _ => sign(only, held, board),
  }
}

fn of_the_system(said: &str) -> Trouble {
  Trouble::Refused(format!(
    "`{said}` belongs to {SYSTEM} and leads out of the app, so it is not pressed."
  ))
}

fn unknown(name: &str) -> Trouble {
  if OF_THE_SYSTEM.contains(&name) {
    return of_the_system(name);
  }
  Trouble::Refused(format!("There is no key `{name}`. Known are {KNOWN}."))
}
