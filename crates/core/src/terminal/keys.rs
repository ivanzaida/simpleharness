use std::ops::Range;

use simpleharness_link::approval::Typed;

use crate::hidden::MARK;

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
    if !ctrl.eq_ignore_ascii_case("ctrl") || !letter.is_ascii_alphabetic() {
      return None;
    }
    // Some of these are another key to every program, and a person has to see that one.
    Some(match Self::Ctrl(letter.to_ascii_uppercase()) {
      Self::Ctrl('M') => Self::Enter,
      Self::Ctrl('I') => Self::Tab,
      key => key,
    })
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

  fn of(control: char) -> Option<Self> {
    Some(match control {
      '\n' | '\r' => Self::Enter,
      '\t' => Self::Tab,
      '\u{1b}' => Self::Esc,
      '\u{7f}' => Self::Backspace,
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

/// A line end in the text is an Enter.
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

  /// `hidden` has the places of the secrets in the text, in their order. A key in the middle of one is shown all the same.
  pub fn shown(&self, hidden: &[Range<usize>]) -> Vec<Typed> {
    let mut shown = Vec::new();
    let mut plain = String::new();
    let mut hidden = hidden.iter().peekable();
    let mut marked = None;
    for (at, letter) in self.text.char_indices() {
      while hidden.next_if(|place| place.end <= at).is_some() {}
      let place = hidden.peek().filter(|place| place.start < at + letter.len_utf8());
      match Key::of(letter) {
        Some(key) => {
          if !plain.is_empty() {
            shown.push(Typed::Text(std::mem::take(&mut plain)));
          }
          shown.push(Typed::Key(key.name()));
          marked = None;
        }
        None => match place {
          Some(place) if marked == Some(place.start) => {}
          Some(place) => {
            plain.push_str(MARK);
            marked = Some(place.start);
          }
          None => plain.push(letter),
        },
      }
    }
    if !plain.is_empty() {
      shown.push(Typed::Text(plain));
    }
    shown.extend(self.keys.iter().map(|key| Typed::Key(key.name())));
    shown
  }

  /// One for each letter and each key.
  pub(super) fn codes(&self, arrows_of_program: bool) -> Vec<String> {
    let code = |key: Key| key.code(arrows_of_program);
    let text = self.text.chars();
    let text = text.map(|letter| Key::of(letter).map_or_else(|| letter.into(), code));
    text.chain(self.keys.iter().copied().map(code)).collect()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::hidden::Hidden;
  use crate::secret::Secret;

  #[test]
  fn terminal_keys_are_known_by_their_names() {
    for (name, key) in [
      ("Enter", Key::Enter),
      ("esc", Key::Esc),
      ("shift+tab", Key::ShiftTab),
      ("Ctrl+C", Key::Ctrl('C')),
      ("ctrl+c", Key::Ctrl('C')),
      ("Ctrl+M", Key::Enter),
      ("Ctrl+I", Key::Tab),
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
    assert_eq!(strokes.codes(false).concat(), "dir\rvim\r\x1b[A\x1b\x03\x1a");
    assert_eq!(strokes.codes(true).concat(), "dir\rvim\r\x1bOA\x1b\x03\x1a");

    for control in ('\u{0}'..='\u{9f}').filter(|letter| letter.is_control()) {
      let Ok(strokes) = Strokes::new(&control.to_string(), Vec::new()) else {
        continue;
      };
      let [Typed::Key(name)] = &strokes.shown(&[])[..] else {
        panic!("{control:?}")
      };
      let named = Strokes::new("", vec![Key::called(name).unwrap()]).unwrap();
      assert_eq!(strokes.codes(false), named.codes(false), "{name}");
      let enter = ['\n', '\r'].contains(&control);
      assert_eq!(
        strokes.codes(false).concat(),
        if enter { '\r' } else { control }.to_string(),
        "{name}"
      );
    }
  }

  #[test]
  fn terminal_shows_each_key_that_nobody_sees() {
    let text = |text: &str| Typed::Text(text.into());
    let key = |name: &str| Typed::Key(name.into());
    let shown = |typed: &str, keys: &[Key]| Strokes::new(typed, keys.to_vec()).unwrap().shown(&[]);
    assert_eq!(shown("dir\r\n", &[]), [text("dir"), key("Enter")]);
    assert_eq!(
      shown("a\rb\tc", &[Key::Esc]),
      [text("a"), key("Enter"), text("b"), key("Tab"), text("c"), key("Esc")]
    );
    assert_eq!(
      shown("\u{3}\u{1b}[A\u{7f}\u{8}", &[]),
      [key("Ctrl+C"), key("Esc"), text("[A"), key("Backspace"), key("Ctrl+H")]
    );
    assert_eq!(shown("Ctrl+C", &[]), [text("Ctrl+C")]);
    for unknown in ['\u{0}', '\u{1c}', '\u{9b}'] {
      assert_eq!(Strokes::new(&format!("a{unknown}"), Vec::new()), Err(unknown));
    }

    let hidden = Hidden::default();
    hidden.add_any(&Secret::new("made-up\nvalue-4711"));
    let typed = "echo made-up\nvalue-4711 x\nдa made-up\n";
    let strokes = Strokes::new(typed, Vec::new()).unwrap();
    let (mark, enter) = (text("[hidden]"), key("Enter"));
    assert_eq!(
      strokes.shown(&hidden.places_in(typed)),
      [
        text("echo [hidden]"),
        enter.clone(),
        text("[hidden] x"),
        enter.clone(),
        text("дa [hidden]"),
        enter.clone(),
      ]
    );
    let typed = "made-up\nvalue-4711";
    let strokes = Strokes::new(typed, Vec::new()).unwrap();
    assert_eq!(strokes.shown(&hidden.places_in(typed)), [mark.clone(), enter, mark]);
  }
}
