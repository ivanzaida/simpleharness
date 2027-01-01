use serde_json::{Value, json};

/// Its numbers are those of Windows, and its places those on an American keyboard.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
  name: String,
  place: String,
  number: u32,
  text: String,
  shifted: bool,
}

#[derive(Debug, PartialEq)]
pub struct Pressed {
  held: Held,
  key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfTheBrowser {
  Back,
  Forward,
  LoadAgain,
  Address,
  NewPage,
  OtherPage,
  Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held(Vec<Key>);

struct Modifier {
  name: &'static str,
  number: u32,
  bit: u32,
}

struct Sign {
  plain: char,
  shifted: char,
  place: &'static str,
  number: u32,
}

const NAMED: [(&str, u32); 15] = [
  ("Enter", 13),
  ("Tab", 9),
  ("Backspace", 8),
  ("Delete", 46),
  ("Escape", 27),
  ("ArrowUp", 38),
  ("ArrowDown", 40),
  ("ArrowLeft", 37),
  ("ArrowRight", 39),
  ("Home", 36),
  ("End", 35),
  ("PageUp", 33),
  ("PageDown", 34),
  ("Insert", 45),
  ("ContextMenu", 93),
];
const MODIFIERS: [Modifier; 4] = [
  modifier("Alt", 18, 1),
  modifier("Control", 17, 2),
  modifier("Meta", 91, 4),
  modifier("Shift", 16, 8),
];
const SIGNS: [Sign; 11] = [
  sign('-', '_', "Minus", 189),
  sign('=', '+', "Equal", 187),
  sign('[', '{', "BracketLeft", 219),
  sign(']', '}', "BracketRight", 221),
  sign('\\', '|', "Backslash", 220),
  sign(';', ':', "Semicolon", 186),
  sign('\'', '"', "Quote", 222),
  sign('`', '~', "Backquote", 192),
  sign(',', '<', "Comma", 188),
  sign('.', '>', "Period", 190),
  sign('/', '?', "Slash", 191),
];
const ABOVE_DIGITS: &str = ")!@#$%^&*(";

const fn modifier(name: &'static str, number: u32, bit: u32) -> Modifier {
  Modifier { name, number, bit }
}

const fn sign(plain: char, shifted: char, place: &'static str, number: u32) -> Sign {
  Sign {
    plain,
    shifted,
    place,
    number,
  }
}

impl Key {
  /// `None` if no key of the keyboard writes it.
  pub fn of(letter: char) -> Option<Self> {
    let key = |place: String, number: u32, shifted: bool| {
      Some(Self {
        name: letter.into(),
        place,
        number,
        text: letter.into(),
        shifted,
      })
    };
    match letter {
      'a'..='z' | 'A'..='Z' => {
        let capital = letter.to_ascii_uppercase();
        key(format!("Key{capital}"), capital.into(), letter == capital)
      }
      '0'..='9' => key(format!("Digit{letter}"), letter.into(), false),
      ' ' => key("Space".into(), 32, false),
      '\n' => Self::named("Enter"),
      _ => {
        if let Some(digit) = ABOVE_DIGITS.chars().position(|sign| sign == letter) {
          return key(format!("Digit{digit}"), 48 + digit as u32, true);
        }
        let sign = SIGNS.iter().find(|sign| [sign.plain, sign.shifted].contains(&letter))?;
        key(sign.place.into(), sign.number, letter == sign.shifted)
      }
    }
  }

  fn named(name: &str) -> Option<Self> {
    let functions = || {
      let number: u32 = name.strip_prefix('F')?.parse().ok()?;
      (1..=12).contains(&number).then_some(111 + number)
    };
    let known = NAMED
      .iter()
      .find(|(known, _)| *known == name)
      .map(|(_, number)| *number);
    Some(Self {
      name: name.into(),
      place: name.into(),
      number: known.or_else(functions)?,
      text: if name == "Enter" { "\r".into() } else { String::new() },
      shifted: false,
    })
  }

  fn held(name: &str) -> Option<Self> {
    let held = MODIFIERS.iter().find(|known| known.name == name)?;
    Some(Self {
      name: name.into(),
      place: format!("{name}Left"),
      number: held.number,
      text: String::new(),
      shifted: false,
    })
  }

  fn bit(&self) -> u32 {
    let held = MODIFIERS.iter().find(|held| held.name == self.name);
    held.map_or(0, |held| held.bit)
  }

  fn down(&self, modifiers: u32) -> Value {
    // With one of these held a key writes nothing.
    let text = if modifiers & 0b111 == 0 { self.text.as_str() } else { "" };
    let mut event = json!({
      "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" },
      "modifiers": modifiers,
      "key": self.name,
      "code": self.place,
      "windowsVirtualKeyCode": self.number,
      "location": u32::from(self.bit() > 0),
    });
    if !text.is_empty() {
      event["text"] = text.into();
      event["unmodifiedText"] = text.into();
    }
    event
  }

  fn up(&self, modifiers: u32) -> Value {
    let mut event = self.down(modifiers | 0b111);
    event["type"] = "keyUp".into();
    event["modifiers"] = modifiers.into();
    event
  }
}

impl Held {
  pub fn read(names: &[&str]) -> Result<Self, String> {
    let keys = names.iter().map(|name| {
      let name = if *name == "ControlOrMeta" { "Control" } else { name };
      Key::held(name).ok_or_else(|| format!("`{name}` cannot be held. `Control`, `Shift`, `Alt` and `Meta` can."))
    });
    keys.collect::<Result<_, _>>().map(Self)
  }

  pub fn bits(&self) -> u32 {
    self.0.iter().fold(0, |bits, key| bits | key.bit())
  }

  pub fn down(&self) -> Vec<Value> {
    let held = self.0.iter().scan(0, |bits, key| {
      *bits |= key.bit();
      Some(key.down(*bits))
    });
    held.collect()
  }

  pub fn up(&self) -> Vec<Value> {
    let held = self.0.iter().rev().scan(self.bits(), |bits, key| {
      *bits &= !key.bit();
      Some(key.up(*bits))
    });
    held.collect()
  }

  fn holds(&self, name: &str) -> bool {
    self.0.iter().any(|key| key.name == name)
  }
}

impl Pressed {
  /// As Playwright writes it: `Enter`, `a`, `Control+Shift+K`.
  pub fn read(keys: &str) -> Result<Self, String> {
    let unknown = |key: &str| {
      let named: Vec<_> = NAMED.iter().map(|(name, _)| format!("`{name}`")).collect();
      format!(
        "`{key}` is no key. There are {}, `F1` to `F12`, `Space` and every letter and sign, and before them `Control+`, \
         `Shift+`, `Alt+` and `Meta+`.",
        named.join(", ")
      )
    };
    let (held, key) = match keys.rsplit_once('+') {
      // The plus itself.
      Some((held, "")) => (held.strip_suffix('+').unwrap_or(held), "+"),
      Some((held, key)) => (held, key),
      None => ("", keys),
    };
    let held: Vec<_> = held.split('+').filter(|name| !name.is_empty()).collect();
    let held = Held::read(&held).map_err(|_| unknown(keys))?;
    let mut letters = key.chars();
    let key = match (letters.next(), letters.next()) {
      (Some(letter), None) => Key::of(letter),
      _ if key == "Space" => Key::of(' '),
      _ => Key::named(key).or_else(|| Key::held(key)),
    };
    let key = key.ok_or_else(|| unknown(keys))?;
    let pastes = (held.holds("Control") && key.place == "KeyV") || (held.holds("Shift") && key.name == "Insert");
    if pastes {
      return Err("There is nothing to paste here. Write the text with `page.fill`.".into());
    }
    Ok(Self { held, key })
  }

  pub fn of_the_browser(&self) -> Option<OfTheBrowser> {
    const ALT: u32 = 1;
    const CONTROL: u32 = 2;
    const META: u32 = 4;
    const SHIFT: u32 = 8;
    let held = self.held.bits() & !SHIFT;
    let has_shift = self.held.bits() & SHIFT > 0 || self.key.shifted;
    Some(match (held, self.key.place.as_str()) {
      (ALT, "ArrowLeft") | (META, "BracketLeft") if !has_shift => OfTheBrowser::Back,
      (ALT, "ArrowRight") | (META, "BracketRight") if !has_shift => OfTheBrowser::Forward,
      (0 | CONTROL, "F5") | (CONTROL | META, "KeyR") => OfTheBrowser::LoadAgain,
      (CONTROL | META, "KeyL") | (ALT, "KeyD" | "Home") if !has_shift => OfTheBrowser::Address,
      (CONTROL | META, "KeyT" | "KeyN") => OfTheBrowser::NewPage,
      (CONTROL, "Tab" | "PageUp" | "PageDown") => OfTheBrowser::OtherPage,
      (CONTROL | META, place) if !has_shift && place.starts_with("Digit") && place != "Digit0" => {
        OfTheBrowser::OtherPage
      }
      (CONTROL | META, "KeyW") | (CONTROL | ALT, "F4") => OfTheBrowser::Close,
      _ => return None,
    })
  }

  pub fn events(&self) -> Vec<Value> {
    let mut held = self.held.clone();
    if self.key.shifted && !held.holds("Shift") {
      held.0.extend(Key::held("Shift"));
    }
    let bits = held.bits();
    let key = [self.key.down(bits | self.key.bit()), self.key.up(bits)];
    held.down().into_iter().chain(key).chain(held.up()).collect()
  }
}

impl From<Key> for Pressed {
  fn from(key: Key) -> Self {
    Self {
      held: Held::default(),
      key,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn events(keys: &str) -> Vec<String> {
    let events = Pressed::read(keys).unwrap().events();
    let written = events.iter().map(|event| {
      let text = event["text"]
        .as_str()
        .map_or(String::new(), |text| format!(" {text:?}"));
      let field = |name: &str| event[name].as_str().unwrap().to_owned();
      format!(
        "{} {} {} {} {}{text}",
        field("type"),
        field("key"),
        field("code"),
        event["windowsVirtualKeyCode"],
        event["modifiers"]
      )
    });
    written.collect()
  }

  #[test]
  fn web_keys_are_pressed_as_a_hand_does_it() {
    assert_eq!(events("a"), ["keyDown a KeyA 65 0 \"a\"", "keyUp a KeyA 65 0"]);
    assert_eq!(
      events("Enter"),
      ["keyDown Enter Enter 13 0 \"\\r\"", "keyUp Enter Enter 13 0"]
    );
    assert_eq!(
      events("ArrowDown"),
      ["rawKeyDown ArrowDown ArrowDown 40 0", "keyUp ArrowDown ArrowDown 40 0"]
    );
    assert_eq!(
      events("?"),
      [
        "rawKeyDown Shift ShiftLeft 16 8",
        "keyDown ? Slash 191 8 \"?\"",
        "keyUp ? Slash 191 8",
        "keyUp Shift ShiftLeft 16 0"
      ]
    );
    assert_eq!(
      events("Control+Shift+k"),
      [
        "rawKeyDown Control ControlLeft 17 2",
        "rawKeyDown Shift ShiftLeft 16 10",
        "rawKeyDown k KeyK 75 10",
        "keyUp k KeyK 75 10",
        "keyUp Shift ShiftLeft 16 2",
        "keyUp Control ControlLeft 17 0"
      ]
    );
    assert_eq!(events("Control++")[1], "rawKeyDown Shift ShiftLeft 16 10");
    assert_eq!(events("F12")[0], "rawKeyDown F12 F12 123 0");
    assert_eq!(
      events("Shift"),
      ["rawKeyDown Shift ShiftLeft 16 8", "keyUp Shift ShiftLeft 16 0"]
    );
  }

  #[test]
  fn web_keys_of_the_browser_are_told_from_those_of_a_page() {
    let of = |keys: &str| Pressed::read(keys).unwrap().of_the_browser();
    for (keys, does) in [
      ("Alt+ArrowLeft", OfTheBrowser::Back),
      ("Meta+[", OfTheBrowser::Back),
      ("Alt+ArrowRight", OfTheBrowser::Forward),
      ("F5", OfTheBrowser::LoadAgain),
      ("Control+Shift+R", OfTheBrowser::LoadAgain),
      ("ControlOrMeta+r", OfTheBrowser::LoadAgain),
      ("Control+l", OfTheBrowser::Address),
      ("Alt+d", OfTheBrowser::Address),
      ("Control+1", OfTheBrowser::OtherPage),
      ("Meta+9", OfTheBrowser::OtherPage),
      ("Meta+Shift+r", OfTheBrowser::LoadAgain),
      ("Alt+F4", OfTheBrowser::Close),
      ("Control+T", OfTheBrowser::NewPage),
      ("Meta+n", OfTheBrowser::NewPage),
      ("Control+Shift+Tab", OfTheBrowser::OtherPage),
      ("Control+w", OfTheBrowser::Close),
    ] {
      assert_eq!(of(keys), Some(does), "{keys}");
    }
    for keys in [
      "ArrowLeft",
      "Alt+Shift+ArrowLeft",
      "Control+ArrowLeft",
      "Meta+ArrowLeft",
      "Control+a",
      "Control+s",
      "Control+f",
      "Control+k",
      "Control+Enter",
      "Control+0",
      "1",
      "Alt+1",
      "Alt+Shift+d",
      "Tab",
      "Shift+Tab",
      "r",
      "Alt+r",
    ] {
      assert_eq!(of(keys), None, "{keys}");
    }
  }

  #[test]
  fn web_keys_that_nobody_knows_are_refused() {
    for unknown in ["", "Return", "F13", "Hyper+a", "ж", "aa"] {
      let error = Pressed::read(unknown).unwrap_err();
      assert!(
        error.starts_with(&format!("`{unknown}` is no key. There are `Enter`")),
        "{error}"
      );
    }
    for paste in ["Control+v", "Control+Shift+V", "Shift+Insert"] {
      assert!(
        Pressed::read(paste).unwrap_err().contains("nothing to paste"),
        "{paste}"
      );
    }
    assert!(Key::of('ж').is_none() && Key::of('"').is_some());
  }
}
