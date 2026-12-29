use simpleharness_core::hands::act::{ALT_GR, Layout, SHIFT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_0, VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9, VK_A, VK_E, VK_OEM_1, VK_OEM_2, VK_OEM_3,
  VK_OEM_4, VK_OEM_5, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_Q, VK_SPACE,
};

/// Alone, with Shift and with AltGr.
const GERMAN: [(VIRTUAL_KEY, &str); 24] = [
  (VK_1, "1!"),
  (VK_2, "2\""),
  (VK_3, "3§"),
  (VK_4, "4$"),
  (VK_5, "5%"),
  (VK_6, "6&"),
  (VK_7, "7/{"),
  (VK_8, "8(["),
  (VK_9, "9)]"),
  (VK_0, "0=}"),
  (VK_Q, "qQ@"),
  (VK_E, "eE€"),
  (VK_OEM_1, "üÜ"),
  (VK_OEM_3, "öÖ"),
  (VK_OEM_7, "äÄ"),
  (VK_OEM_4, "ß?\\"),
  (VK_OEM_5, "^°"),
  (VK_OEM_2, "#'"),
  (VK_OEM_COMMA, ",;"),
  (VK_OEM_PERIOD, ".:"),
  (VK_OEM_MINUS, "-_"),
  (VK_OEM_PLUS, "+*~"),
  (VK_SPACE, "  "),
  (VK_A, "aA"),
];
const WAITS_FOR_THE_NEXT: char = '^';

/// Nothing is installed for it, for the languages on this computer are the person's.
#[derive(Clone, Copy, Debug)]
pub struct MadeUpLayout {
  /// Without them it has only the plain letters.
  pub has_german_signs: bool,
  pub is_caps_lock_on: bool,
}

pub const GERMAN_LAYOUT: MadeUpLayout = MadeUpLayout {
  has_german_signs: true,
  is_caps_lock_on: false,
};

impl MadeUpLayout {
  fn signs(self, key: VIRTUAL_KEY) -> Vec<char> {
    let known = GERMAN.iter().find(|(known, _)| *known == key);
    let signs = match known.filter(|_| self.has_german_signs) {
      Some((_, signs)) => signs.chars().collect(),
      None => Vec::new(),
    };
    match char::from_u32(key.0.into()) {
      Some(letter @ 'A'..='Z') if signs.is_empty() => vec![letter.to_ascii_lowercase(), letter],
      _ => signs,
    }
  }
}

impl Layout for MadeUpLayout {
  fn key_of(&self, sign: char) -> Option<(VIRTUAL_KEY, u8)> {
    let mut keys = GERMAN
      .iter()
      .map(|(key, _)| *key)
      .chain((VK_A.0..VK_A.0 + 26).map(VIRTUAL_KEY));
    keys.find_map(|key| {
      let at = self.signs(key).iter().position(|own| *own == sign)?;
      Some((key, [0, SHIFT, ALT_GR][at]))
    })
  }

  fn typed_by(&self, key: VIRTUAL_KEY, held: u8) -> Option<char> {
    let signs = self.signs(key);
    let is_letter = signs.first()?.is_alphabetic() && *signs.first()? != 'ß';
    let at = match held {
      ALT_GR => 2,
      0 | SHIFT => usize::from((held == SHIFT) != (is_letter && self.is_caps_lock_on)),
      _ => return None,
    };
    signs.get(at).copied().filter(|sign| *sign != WAITS_FOR_THE_NEXT)
  }
}
