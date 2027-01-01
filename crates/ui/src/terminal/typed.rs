use std::fmt::Write;

use lurq::app::events::KeyboardEvent;
use simpleharness_link::terminal::{Modes, Mouse};

/// What a key is to the shell, or `None` if it is nothing to it. AltGr comes as no key that is held, or on Windows as Ctrl and
/// Alt together, and Option writes signs on a Mac: so what is no letter and no digit by then is what the person writes.
pub(super) fn typed(event: &KeyboardEvent, modes: Modes, is_a_mac: bool) -> Option<String> {
  if event.meta {
    return None;
  }
  if let Some(code) = of_a_named_key(event, modes) {
    return Some(code);
  }
  let text = written(&event.key)?;
  let is_sign = text
    .chars()
    .all(|letter| !letter.is_ascii_alphanumeric() && letter != ' ');
  let writes_a_sign = is_sign && event.alt && (event.ctrl || is_a_mac) && *text != *on_an_american_keyboard(event);
  if writes_a_sign || !(event.ctrl || event.alt) {
    return Some(text.to_owned());
  }
  let code = match event.ctrl {
    true => with_ctrl(event)?.to_string(),
    false => text.to_owned(),
  };
  Some(match event.alt {
    true => format!("\x1b{code}"),
    false => code,
  })
}

/// The names of keys are of more than one letter, all of them ASCII.
fn written(key: &str) -> Option<&str> {
  let is_name = key.chars().nth(1).is_some() && key.is_ascii();
  (!key.is_empty() && !is_name && !key.chars().any(char::is_control)).then_some(key)
}

/// Empty for a place that has a letter or a digit there.
fn on_an_american_keyboard(event: &KeyboardEvent) -> &'static str {
  let pair = match event.code.as_str() {
    "Minus" => ["-", "_"],
    "Equal" => ["=", "+"],
    "BracketLeft" => ["[", "{"],
    "BracketRight" => ["]", "}"],
    "Backslash" => ["\\", "|"],
    "Semicolon" => [";", ":"],
    "Quote" => ["'", "\""],
    "Backquote" => ["`", "~"],
    "Comma" => [",", "<"],
    "Period" => [".", ">"],
    "Slash" => ["/", "?"],
    _ => [""; 2],
  };
  pair[usize::from(event.shift)]
}

fn with_ctrl(event: &KeyboardEvent) -> Option<char> {
  let letter = event.key.chars().next().filter(char::is_ascii);
  let letter = letter.or_else(|| {
    let place = event.code.strip_prefix("Key").or(event.code.strip_prefix("Digit"))?;
    place.chars().next()
  })?;
  let code = match letter.to_ascii_lowercase() {
    letter @ 'a'..='z' => letter as u8 - b'a' + 1,
    ' ' | '@' | '2' => 0,
    '[' | '{' | '3' => 0x1b,
    '\\' | '|' | '4' => 0x1c,
    ']' | '}' | '5' => 0x1d,
    '^' | '~' | '6' => 0x1e,
    '_' | '-' | '/' | '?' | '7' => 0x1f,
    '8' => 0x7f,
    letter => letter as u8,
  };
  Some(char::from(code))
}

fn of_a_named_key(event: &KeyboardEvent, modes: Modes) -> Option<String> {
  let held = 1 + u8::from(event.shift) + 2 * u8::from(event.alt) + 4 * u8::from(event.ctrl);
  let with_a_letter = |letter: char| match held {
    1 if modes.arrows_of_program => format!("\x1bO{letter}"),
    1 => format!("\x1b[{letter}"),
    _ => format!("\x1b[1;{held}{letter}"),
  };
  let first_four = |letter: char| match held {
    1 => format!("\x1bO{letter}"),
    _ => format!("\x1b[1;{held}{letter}"),
  };
  let with_a_number = |number: u8| match held {
    1 => format!("\x1b[{number}~"),
    _ => format!("\x1b[{number};{held}~"),
  };
  let after_esc = |code: &str| match event.alt {
    true => format!("\x1b{code}"),
    false => code.to_owned(),
  };
  Some(match event.key.as_str() {
    "ArrowUp" => with_a_letter('A'),
    "ArrowDown" => with_a_letter('B'),
    "ArrowRight" => with_a_letter('C'),
    "ArrowLeft" => with_a_letter('D'),
    "End" => with_a_letter('F'),
    "Home" => with_a_letter('H'),
    "Insert" => with_a_number(2),
    "Delete" => with_a_number(3),
    "PageUp" => with_a_number(5),
    "PageDown" => with_a_number(6),
    "F1" => first_four('P'),
    "F2" => first_four('Q'),
    "F3" => first_four('R'),
    "F4" => first_four('S'),
    "F5" => with_a_number(15),
    "F6" => with_a_number(17),
    "F7" => with_a_number(18),
    "F8" => with_a_number(19),
    "F9" => with_a_number(20),
    "F10" => with_a_number(21),
    "F11" => with_a_number(23),
    "F12" => with_a_number(24),
    "Enter" if event.ctrl => after_esc("\n"),
    "Enter" => after_esc("\r"),
    "Tab" if event.shift => "\x1b[Z".to_owned(),
    "Tab" => after_esc("\t"),
    "Escape" => after_esc("\x1b"),
    "Backspace" if event.ctrl => after_esc("\x08"),
    "Backspace" => after_esc("\x7f"),
    _ => return None,
  })
}

pub(super) fn arrows(lines: i64, modes: Modes) -> String {
  let arrow = match (lines < 0, modes.arrows_of_program) {
    (true, true) => "\x1bOA",
    (true, false) => "\x1b[A",
    (false, true) => "\x1bOB",
    (false, false) => "\x1b[B",
  };
  arrow.repeat(usize::try_from(lines.unsigned_abs()).unwrap_or_default())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Held {
  pub shift: bool,
  pub alt: bool,
  pub ctrl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointer {
  Down(u8),
  Up(u8),
  /// With the button that is held, if one is.
  Moves(Option<u8>),
  Wheel {
    is_up: bool,
  },
}

/// `None` if the program has not asked for this.
pub(super) fn pointed(pointer: Pointer, (column, row): (u16, u16), held: Held, mouse: Mouse) -> Option<String> {
  let is_asked_for = match pointer {
    Pointer::Down(_) | Pointer::Up(_) | Pointer::Wheel { .. } => mouse != Mouse::None,
    Pointer::Moves(Some(_)) => matches!(mouse, Mouse::Drags | Mouse::Moves),
    Pointer::Moves(None) => mouse == Mouse::Moves,
  };
  if !is_asked_for {
    return None;
  }
  let button = match pointer {
    Pointer::Down(button) | Pointer::Up(button) => button,
    Pointer::Moves(button) => 32 + button.unwrap_or(3),
    Pointer::Wheel { is_up: true } => 64,
    Pointer::Wheel { is_up: false } => 65,
  };
  let button = button + 4 * u8::from(held.shift) + 8 * u8::from(held.alt) + 16 * u8::from(held.ctrl);
  let end = if matches!(pointer, Pointer::Up(_)) { 'm' } else { 'M' };
  let mut code = String::new();
  let _ = write!(code, "\x1b[<{button};{};{}{end}", column + 1, row + 1);
  Some(code)
}

#[cfg(test)]
mod tests {
  use lurq::core::NodeId;

  use super::*;

  /// With `^`, `!` and `+` before it for Ctrl, Alt and Shift.
  fn event(written: &str, code: &str) -> KeyboardEvent {
    let key = written.trim_start_matches(['^', '!', '+']);
    let key = if key.is_empty() {
      &written[written.len() - 1..]
    } else {
      key
    };
    let held = &written[..written.len() - key.len()];
    let [ctrl, alt, shift] = ['^', '!', '+'].map(|sign| held.contains(sign));
    KeyboardEvent::new(key, code, shift, ctrl, alt, false, NodeId::UNASSIGNED)
  }

  fn code(written: &str, code: &str) -> Option<String> {
    typed(&event(written, code), Modes::default(), false)
  }

  #[test]
  fn keys_are_the_codes_that_a_shell_knows() {
    let all = [
      ("a", "a"),
      ("+A", "A"),
      ("é", "é"),
      ("Enter", "\r"),
      ("^Enter", "\n"),
      ("Tab", "\t"),
      ("+Tab", "\x1b[Z"),
      ("Escape", "\x1b"),
      ("Backspace", "\x7f"),
      ("^Backspace", "\x08"),
      ("^c", "\x03"),
      ("^+C", "\x03"),
      ("^ ", "\0"),
      ("^[", "\x1b"),
      ("!b", "\x1bb"),
      ("^!b", "\x1b\x02"),
      ("ArrowUp", "\x1b[A"),
      ("^ArrowRight", "\x1b[1;5C"),
      ("+ArrowLeft", "\x1b[1;2D"),
      ("Home", "\x1b[H"),
      ("End", "\x1b[F"),
      ("Delete", "\x1b[3~"),
      ("^Delete", "\x1b[3;5~"),
      ("PageUp", "\x1b[5~"),
      ("F1", "\x1bOP"),
      ("F4", "\x1bOS"),
      ("+F4", "\x1b[1;2S"),
      ("F5", "\x1b[15~"),
      ("F7", "\x1b[18~"),
      ("F11", "\x1b[23~"),
      ("F12", "\x1b[24~"),
    ];
    for (key, expected) in all {
      assert_eq!(code(key, "").as_deref(), Some(expected), "{key}");
    }
    for key in ["Shift", "Control", "CapsLock", "AudioVolumeUp"] {
      assert_eq!(code(key, ""), None, "{key}");
    }
  }

  #[test]
  fn arrows_are_others_while_a_program_wants_them() {
    let of_vim = Modes {
      arrows_of_program: true,
      ..Modes::default()
    };
    for (key, expected) in [
      ("ArrowUp", "\x1bOA"),
      ("Home", "\x1bOH"),
      ("End", "\x1bOF"),
      ("^ArrowUp", "\x1b[1;5A"),
    ] {
      assert_eq!(
        typed(&event(key, ""), of_vim, false).as_deref(),
        Some(expected),
        "{key}"
      );
    }
    assert_eq!(arrows(-2, of_vim), "\x1bOA\x1bOA");
    assert_eq!(arrows(1, Modes::default()), "\x1b[B");
  }

  #[test]
  fn what_alt_gr_and_option_write_is_written() {
    assert_eq!(code("^!@", "KeyQ").as_deref(), Some("@"));
    assert_eq!(code("^!\\", "Minus").as_deref(), Some("\\"));
    assert_eq!(code("^!€", "KeyE").as_deref(), Some("€"));
    let on_a_mac = |written: &str, code: &str| typed(&event(written, code), Modes::default(), true);
    assert_eq!(on_a_mac("!@", "KeyL").as_deref(), Some("@"));
    assert_eq!(on_a_mac("!b", "KeyB").as_deref(), Some("\x1bb"));
    assert_eq!(code("!.", "Period").as_deref(), Some("\x1b."));
  }

  #[test]
  fn ctrl_goes_by_the_place_of_a_letter_in_another_alphabet() {
    assert_eq!(code("^с", "KeyC").as_deref(), Some("\x03"));
    assert_eq!(code("^ж", "Semicolon"), None);
  }

  #[test]
  fn a_program_hears_of_the_pointer_only_what_it_has_asked_for() {
    let none = Held::default();
    let said = |pointer, mouse| pointed(pointer, (4, 2), none, mouse);
    assert_eq!(said(Pointer::Down(0), Mouse::None), None);
    assert_eq!(said(Pointer::Down(0), Mouse::Presses).as_deref(), Some("\x1b[<0;5;3M"));
    assert_eq!(said(Pointer::Up(2), Mouse::Presses).as_deref(), Some("\x1b[<2;5;3m"));
    assert_eq!(said(Pointer::Moves(Some(0)), Mouse::Presses), None);
    assert_eq!(
      said(Pointer::Moves(Some(0)), Mouse::Drags).as_deref(),
      Some("\x1b[<32;5;3M")
    );
    assert_eq!(said(Pointer::Moves(None), Mouse::Drags), None);
    assert_eq!(
      said(Pointer::Moves(None), Mouse::Moves).as_deref(),
      Some("\x1b[<35;5;3M")
    );
    let wheel = Pointer::Wheel { is_up: true };
    let held = Held { ctrl: true, ..none };
    assert_eq!(
      pointed(wheel, (0, 0), held, Mouse::Presses).as_deref(),
      Some("\x1b[<80;1;1M")
    );
  }
}
