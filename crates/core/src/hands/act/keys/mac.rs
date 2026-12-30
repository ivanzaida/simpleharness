use std::ffi::c_void;
use std::sync::{LazyLock, OnceLock};

use super::{Layout, SHIFT, Stroke};
use crate::hands::Handle;

/// By its place on the keyboard, whatever is written on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(pub u16);

const fn key(code: u16) -> Key {
  Key(code)
}

pub const CMD: Key = key(55);
pub const SHIFT_KEY: Key = key(56);
pub const ALT: Key = key(58);
pub const CTRL: Key = key(59);
pub const SPACE: Key = key(49);
const ESCAPE: Key = key(53);
const Q: Key = key(12);
const PICTURES_OF_THE_SCREEN: [Key; 4] = [key(20), key(21), key(23), key(22)];
const ARROWS: [Key; 4] = [key(123), key(124), key(125), key(126)];
pub const ENTER: Key = key(36);
pub const TAB: Key = key(48);

pub const NAMED: [(&str, Key); 28] = [
  ("enter", ENTER),
  ("return", ENTER),
  ("tab", TAB),
  ("escape", ESCAPE),
  ("esc", ESCAPE),
  ("space", SPACE),
  ("backspace", key(51)),
  ("delete", key(117)),
  ("del", key(117)),
  ("insert", key(114)),
  ("ins", key(114)),
  ("home", key(115)),
  ("end", key(119)),
  ("pageup", key(116)),
  ("page_up", key(116)),
  ("pgup", key(116)),
  ("pagedown", key(121)),
  ("page_down", key(121)),
  ("pgdn", key(121)),
  ("up", ARROWS[3]),
  ("arrowup", ARROWS[3]),
  ("down", ARROWS[2]),
  ("arrowdown", ARROWS[2]),
  ("left", ARROWS[0]),
  ("arrowleft", ARROWS[0]),
  ("right", ARROWS[1]),
  ("arrowright", ARROWS[1]),
  ("plus", key(69)),
];

const FUNCTIONS: [u16; 20] = [
  122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
];

pub const CAN_BE_HELD: &str = "cmd, ctrl, shift and alt";
pub const OPENS_THE_MENU: Option<Key> = None;
pub const HELD: [(&str, Key); 9] = [
  ("cmd", CMD),
  ("command", CMD),
  ("meta", CMD),
  ("super", CMD),
  ("ctrl", CTRL),
  ("control", CTRL),
  ("shift", SHIFT_KEY),
  ("alt", ALT),
  ("option", ALT),
];
pub const OF_THE_SYSTEM: [&str; 4] = ["fn", "globe", "win", "windows"];
pub const KNOWN: &str = "enter, tab, escape, space, backspace, delete, insert, home, end, pageup, pagedown, up, down, left, right, \
                     f1 to f20, a letter, a digit or a sign, with cmd, ctrl, shift or alt before it, such as `cmd+shift+s`";

/// Where each sign is, and whether shift has to be held for it.
#[derive(Clone, Copy)]
pub struct Board(&'static [(char, Key, bool)]);

static BOARD: OnceLock<Vec<(char, Key, bool)>> = OnceLock::new();

/// On an American keyboard, for when macOS does not say.
const LETTERS_AND_SIGNS: &str = "a0 s1 d2 f3 h4 g5 z6 x7 c8 v9 b11 q12 w13 e14 r15 y16 t17 118 219 320 421 622 523 =24 925 726 \
                                 -27 828 029 ]30 o31 u32 [33 i34 p35 l37 j38 '39 k40 ;41 \\42 ,43 /44 n45 m46 .47 `50";

static AMERICAN: LazyLock<Vec<(char, Key, bool)>> = LazyLock::new(|| {
  let keys = LETTERS_AND_SIGNS.split(' ').filter_map(|key| {
    let sign = key.chars().next()?;
    Some((sign, Key(key[sign.len_utf8()..].parse().ok()?), false))
  });
  keys.collect()
});

fn american() -> Board {
  Board(&AMERICAN)
}

pub fn board_of(_: Handle) -> Board {
  BOARD.get().map_or_else(american, |known| Board(known))
}

type Ref = *const c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
  static kTISPropertyUnicodeKeyLayoutData: Ref;
  fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Ref;
  fn TISGetInputSourceProperty(source: Ref, property: Ref) -> Ref;
  fn LMGetKbdType() -> u8;
  fn UCKeyTranslate(
    layout: *const c_void,
    key: u16,
    action: u16,
    held: u32,
    keyboard: u32,
    options: u32,
    dead: *mut u32,
    room: usize,
    length: *mut usize,
    text: *mut u16,
  ) -> i32;
  fn CFDataGetBytePtr(data: Ref) -> *const u8;
  fn CFRelease(what: Ref);
}

/// Shortcuts go by the layout with Latin letters, also while the person writes in another alphabet. Only for the first thread.
pub fn learn_the_keys() {
  const KEYS: std::ops::Range<u16> = 0..51;
  const NO_DEAD_KEYS: u32 = 1;
  const SHIFT_IS_HELD: u32 = 2;
  let mut found: Vec<(char, Key, bool)> = Vec::new();
  // SAFETY: the layout lives as long as its source, which is given back after the last use, and the buffer is as long as is
  // said.
  unsafe {
    let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
    if source.is_null() {
      return;
    }
    let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
    if !data.is_null() {
      let (layout, keyboard) = (CFDataGetBytePtr(data).cast(), LMGetKbdType().into());
      for (held, is_shifted) in [(0, false), (SHIFT_IS_HELD, true)] {
        for code in KEYS {
          let (mut dead, mut length, mut text) = (0, 0, [0u16; 4]);
          let asked = UCKeyTranslate(
            layout,
            code,
            0,
            held,
            keyboard,
            NO_DEAD_KEYS,
            &mut dead,
            text.len(),
            &mut length,
            text.as_mut_ptr(),
          );
          let sign = char::from_u32(text[0].into()).filter(|sign| !sign.is_control() && *sign != ' ');
          if let Some(sign) =
            sign.filter(|sign| asked == 0 && length == 1 && !found.iter().any(|(known, ..)| known == sign))
          {
            found.push((sign, Key(code), is_shifted));
          }
        }
      }
    }
    CFRelease(source);
  }
  if found.iter().any(|(sign, ..)| *sign == 'a') {
    let _ = BOARD.set(found);
  }
}

/// `None` if no key types just this sign.
pub fn to_type(sign: char, layout: &dyn Layout) -> Option<Stroke> {
  let (key, held) = layout.key_of(sign)?;
  let is_shift_alone = held & !SHIFT == 0;
  (is_shift_alone && layout.typed_by(key, held) == Some(sign)).then(|| Stroke {
    held: if held == SHIFT { vec![SHIFT_KEY] } else { Vec::new() },
    key,
  })
}

/// Into another app, to the search, or out of the whole session.
pub fn leads_out(held: &[Key], key: Key) -> bool {
  let has = |key| held.contains(&key);
  match key {
    TAB => has(CMD),
    SPACE => has(CMD) || has(CTRL),
    ESCAPE => has(CMD) && has(ALT),
    Q => has(CMD) && (has(CTRL) || has(SHIFT_KEY)),
    _ if ARROWS.contains(&key) => has(CTRL) && !has(CMD) && !has(ALT),
    _ => has(CMD) && has(SHIFT_KEY) && PICTURES_OF_THE_SCREEN.contains(&key),
  }
}

pub fn function_key(number: u16) -> Option<Key> {
  let at = usize::from(number.checked_sub(1)?);
  FUNCTIONS.get(at).map(|code| Key(*code))
}

pub fn letter_or_digit(sign: char, board: &Board) -> Option<Key> {
  let plain = board
    .0
    .iter()
    .find(|(known, _, is_shifted)| *known == sign && !is_shifted);
  let any = || board.0.iter().find(|(known, ..)| *known == sign);
  plain.or_else(any).map(|(_, key, _)| *key)
}

/// It may need shift, which then is held too.
pub fn sign(sign: char, held: &mut Vec<Key>, board: &Board) -> Option<Key> {
  let known = board.0.iter().find(|(known, ..)| *known == sign);
  let (key, is_shifted) = match known {
    Some((_, key, is_shifted)) => (*key, *is_shifted),
    None => {
      let plain = american();
      let (_, key, is_shifted) = *plain.0.iter().find(|(known, ..)| *known == sign)?;
      (key, is_shifted)
    }
  };
  if is_shifted && !held.contains(&SHIFT_KEY) {
    held.push(SHIFT_KEY);
  }
  Some(key)
}

#[cfg(test)]
mod tests {
  use super::super::{only_held, stroke};
  use super::*;

  fn held_and_key(said: &str) -> (Vec<Key>, Key) {
    let stroke = stroke(said, &american()).unwrap();
    (stroke.held, stroke.key)
  }

  #[test]
  fn hands_read_the_names_of_keys() {
    assert_eq!(held_and_key("cmd+shift+s"), (vec![CMD, SHIFT_KEY], Key(1)));
    assert_eq!(held_and_key("Option + Left"), (vec![ALT], ARROWS[0]));
    assert_eq!(held_and_key("cmd++"), (vec![CMD], Key(69)));
    assert_eq!(held_and_key("cmd+,"), (vec![CMD], Key(43)));
    assert_eq!(held_and_key("f12"), (vec![], Key(111)));
    assert_eq!(held_and_key("4"), (vec![], Key(21)));
    assert_eq!(only_held("cmd+alt").unwrap(), [CMD, ALT]);
    for unknown in ["", "cmd", "hyper+a", "f21", "ab"] {
      assert!(stroke(unknown, &american()).is_err(), "{unknown}");
    }
  }

  #[test]
  fn hands_press_nothing_that_leads_out_of_the_app() {
    for out in [
      "cmd+tab",
      "cmd+shift+tab",
      "cmd+space",
      "ctrl+space",
      "cmd+alt+esc",
      "ctrl+cmd+q",
      "cmd+shift+q",
      "cmd+shift+4",
      "ctrl+up",
      "fn+a",
    ] {
      let refused = stroke(out, &american()).unwrap_err().to_string();
      assert!(refused.contains("belongs to macOS"), "{out}: {refused}");
    }
    for stays in ["cmd+q", "cmd+w", "cmd+left", "ctrl+tab", "esc", "cmd+alt+left"] {
      assert!(stroke(stays, &american()).is_ok(), "{stays}");
    }
  }

  #[test]
  fn hands_hold_shift_for_a_sign_that_needs_it() {
    let board = Board(&[('/', Key(26), true), ('a', Key(0), false)]);
    let slash = stroke("cmd+/", &board).unwrap();
    assert_eq!((slash.held, slash.key), (vec![CMD, SHIFT_KEY], Key(26)));
    let semicolon = stroke("cmd+;", &board).unwrap();
    assert_eq!((semicolon.held, semicolon.key), (vec![CMD], Key(41)));
  }
}
