use simpleharness_link::approval::Typed;

/// A key that types no letter, by the name that a person and a model know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
  Enter,
  Tab,
  ShiftTab,
  Esc,
  Backspace,
  Delete,
  Up,
  Down,
  Left,
  Right,
  Home,
  End,
  PageUp,
  PageDown,
  /// With its letter in capitals.
  Ctrl(char),
}

const NAMED: [(Key, &str); 14] = [
  (Key::Enter, "Enter"),
  (Key::Tab, "Tab"),
  (Key::ShiftTab, "Shift+Tab"),
  (Key::Esc, "Esc"),
  (Key::Backspace, "Backspace"),
  (Key::Delete, "Delete"),
  (Key::Up, "Up"),
  (Key::Down, "Down"),
  (Key::Left, "Left"),
  (Key::Right, "Right"),
  (Key::Home, "Home"),
  (Key::End, "End"),
  (Key::PageUp, "PageUp"),
  (Key::PageDown, "PageDown"),
];

impl Key {
  pub fn called(name: &str) -> Option<Self> {
    let named = NAMED.iter().find(|(_, known)| known.eq_ignore_ascii_case(name));
    if let Some((key, _)) = named {
      return Some(*key);
    }
    let (ctrl, letter) = name.split_once('+')?;
    let mut letters = letter.chars();
    let (letter, None) = (letters.next()?, letters.next()) else {
      return None;
    };
    (ctrl.eq_ignore_ascii_case("ctrl") && letter.is_ascii_alphabetic()).then(|| Self::Ctrl(letter.to_ascii_uppercase()))
  }

  pub fn name(self) -> String {
    if let Self::Ctrl(letter) = self {
      return format!("Ctrl+{letter}");
    }
    let named = NAMED.iter().find(|(key, _)| *key == self);
    named.map(|(_, name)| (*name).to_owned()).unwrap_or_default()
  }

  pub fn names() -> String {
    NAMED.map(|(_, name)| format!("`{name}`")).join(", ")
  }

  /// The one that gives this character.
  fn of(control: char) -> Option<Self> {
    Some(match control {
      '\n' | '\r' => Self::Enter,
      '\t' => Self::Tab,
      '\u{1b}' => Self::Esc,
      '\u{8}' | '\u{7f}' => Self::Backspace,
      '\u{1}'..='\u{1a}' => Self::Ctrl(char::from(control as u8 + b'@')),
      _ => return None,
    })
  }

  fn code(self, arrows_of_program: bool) -> String {
    let moves = |letter: char| match arrows_of_program {
      true => format!("\x1bO{letter}"),
      false => format!("\x1b[{letter}"),
    };
    match self {
      Self::Enter => "\r".into(),
      Self::Tab => "\t".into(),
      Self::ShiftTab => "\x1b[Z".into(),
      Self::Esc => "\x1b".into(),
      Self::Backspace => "\x7f".into(),
      Self::Delete => "\x1b[3~".into(),
      Self::Up => moves('A'),
      Self::Down => moves('B'),
      Self::Right => moves('C'),
      Self::Left => moves('D'),
      Self::Home => moves('H'),
      Self::End => moves('F'),
      Self::PageUp => "\x1b[5~".into(),
      Self::PageDown => "\x1b[6~".into(),
      Self::Ctrl(letter) => char::from(letter as u8 - b'@').into(),
    }
  }
}

/// A text, and the keys that are pressed after it. A line end in the text is an Enter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strokes {
  pub text: String,
  pub keys: Vec<Key>,
}

impl Strokes {
  pub fn new(text: &str, keys: Vec<Key>) -> Result<Self, char> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let unknown = |letter: &char| letter.is_control() && Key::of(*letter).is_none();
    match text.chars().find(unknown) {
      Some(unknown) => Err(unknown),
      None => Ok(Self { text, keys }),
    }
  }

  pub fn is_empty(&self) -> bool {
    self.text.is_empty() && self.keys.is_empty()
  }

  /// `hides` takes the secrets out of the whole text, for one can go over several lines.
  pub fn shown(&self, hides: impl FnOnce(String) -> String) -> Vec<Typed> {
    let mut shown = Vec::new();
    let mut plain = String::new();
    for letter in hides(self.text.clone()).chars() {
      match Key::of(letter) {
        Some(key) => {
          if !plain.is_empty() {
            shown.push(Typed::Text(std::mem::take(&mut plain)));
          }
          shown.push(Typed::Key(key.name()));
        }
        None => plain.push(letter),
      }
    }
    if !plain.is_empty() {
      shown.push(Typed::Text(plain));
    }
    shown.extend(self.keys.iter().map(|key| Typed::Key(key.name())));
    shown
  }

  pub(super) fn codes(&self, arrows_of_program: bool) -> String {
    let mut codes = self.text.replace('\n', "\r");
    codes.extend(self.keys.iter().map(|key| key.code(arrows_of_program)));
    codes
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn terminal_keys_are_known_by_their_names() {
    for (name, key) in [
      ("Enter", Key::Enter),
      ("esc", Key::Esc),
      ("shift+tab", Key::ShiftTab),
      ("Ctrl+C", Key::Ctrl('C')),
      ("ctrl+c", Key::Ctrl('C')),
    ] {
      assert_eq!(Key::called(name), Some(key), "{name}");
    }
    for (key, name) in NAMED {
      assert_eq!((Key::called(name), key.name().as_str()), (Some(key), name));
    }
    for name in ["", "C", "Ctrl+", "Ctrl+1", "Ctrl+CC", "Alt+C", "Ctrl+\u{441}"] {
      assert_eq!(Key::called(name), None, "{name}");
    }
  }

  #[test]
  fn terminal_keys_are_typed_as_the_program_expects() {
    let strokes = Strokes::new("dir\r\nvim\n", vec![Key::Up, Key::Esc, Key::Ctrl('C'), Key::Ctrl('Z')]).unwrap();
    assert_eq!(strokes.codes(false), "dir\rvim\r\x1b[A\x1b\x03\x1a");
    assert_eq!(strokes.codes(true), "dir\rvim\r\x1bOA\x1b\x03\x1a");
  }

  #[test]
  fn terminal_shows_each_key_that_nobody_sees() {
    let text = |text: &str| Typed::Text(text.into());
    let key = |name: &str| Typed::Key(name.into());
    let shown = |typed: &str, keys: &[Key]| Strokes::new(typed, keys.to_vec()).unwrap().shown(|text| text);
    assert_eq!(shown("dir\r\n", &[]), [text("dir"), key("Enter")]);
    assert_eq!(
      shown("a\rb\tc", &[Key::Esc]),
      [text("a"), key("Enter"), text("b"), key("Tab"), text("c"), key("Esc")]
    );
    assert_eq!(
      shown("\u{3}\u{1b}[A\u{7f}", &[]),
      [key("Ctrl+C"), key("Esc"), text("[A"), key("Backspace")]
    );
    assert_eq!(shown("Ctrl+C", &[]), [text("Ctrl+C")]);
    for unknown in ['\u{0}', '\u{1c}', '\u{9b}'] {
      assert_eq!(Strokes::new(&format!("a{unknown}"), Vec::new()), Err(unknown));
    }

    let strokes = Strokes::new("made\nup\n", Vec::new()).unwrap();
    let hidden = strokes.shown(|text| text.replace("made\nup", "[hidden]"));
    assert_eq!(hidden, [text("[hidden]"), key("Enter")]);
  }
}
