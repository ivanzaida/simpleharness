use windows::Win32::UI::Input::KeyboardAndMouse::{
  HKL, VIRTUAL_KEY, VK_ADD, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT,
  VK_LEFT, VK_MENU, VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA,
  VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
  VkKeyScanExW,
};

use crate::hands::Trouble;

const NAMED: [(&str, VIRTUAL_KEY); 28] = [
  ("enter", VK_RETURN),
  ("return", VK_RETURN),
  ("tab", VK_TAB),
  ("escape", VK_ESCAPE),
  ("esc", VK_ESCAPE),
  ("space", VK_SPACE),
  ("backspace", VK_BACK),
  ("delete", VK_DELETE),
  ("del", VK_DELETE),
  ("insert", VK_INSERT),
  ("ins", VK_INSERT),
  ("home", VK_HOME),
  ("end", VK_END),
  ("pageup", VK_PRIOR),
  ("page_up", VK_PRIOR),
  ("pgup", VK_PRIOR),
  ("pagedown", VK_NEXT),
  ("page_down", VK_NEXT),
  ("pgdn", VK_NEXT),
  ("up", VK_UP),
  ("arrowup", VK_UP),
  ("down", VK_DOWN),
  ("arrowdown", VK_DOWN),
  ("left", VK_LEFT),
  ("arrowleft", VK_LEFT),
  ("right", VK_RIGHT),
  ("arrowright", VK_RIGHT),
  ("plus", VK_ADD),
];
/// Where they are on an American keyboard, for a layout that has them nowhere.
const SIGNS: [(char, VIRTUAL_KEY); 11] = [
  (';', VK_OEM_1),
  ('/', VK_OEM_2),
  ('`', VK_OEM_3),
  ('[', VK_OEM_4),
  ('\\', VK_OEM_5),
  (']', VK_OEM_6),
  ('\'', VK_OEM_7),
  (',', VK_OEM_COMMA),
  ('-', VK_OEM_MINUS),
  ('.', VK_OEM_PERIOD),
  ('=', VK_OEM_PLUS),
];
const HELD: [(&str, VIRTUAL_KEY); 5] = [
  ("ctrl", VK_CONTROL),
  ("control", VK_CONTROL),
  ("shift", VK_SHIFT),
  ("alt", VK_MENU),
  ("option", VK_MENU),
];
const OF_WINDOWS: [&str; 6] = ["win", "windows", "meta", "super", "cmd", "command"];
const KNOWN: &str = "enter, tab, escape, space, backspace, delete, insert, home, end, pageup, pagedown, up, down, left, right, \
                     f1 to f24, a letter, a digit or a sign, with ctrl, shift or alt before it, such as `ctrl+shift+s`";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
  pub held: Vec<VIRTUAL_KEY>,
  pub key: VIRTUAL_KEY,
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

pub fn stroke(said: &str, layout_of_window: HKL) -> Result<Stroke, Trouble> {
  let mut names = names(said);
  let last = names.pop().unwrap_or_default();
  let mut held = held(&names, said)?;
  let key = match held_key(&last) {
    // It opens the menu of a window. The others do nothing by themselves, and two of them change the layout.
    Some(VK_MENU) if held.is_empty() => VK_MENU,
    Some(_) => {
      return Err(Trouble::Refused(format!(
        "`{said}` only holds keys. Name the one to press as well."
      )));
    }
    None => key(&last, &mut held, layout_of_window).ok_or_else(|| unknown(&last))?,
  };
  let has = |key| held.contains(&key);
  let leads_out = match key {
    VK_TAB => has(VK_MENU),
    VK_ESCAPE => has(VK_MENU) || has(VK_CONTROL),
    VK_DELETE => has(VK_MENU) && has(VK_CONTROL),
    _ => false,
  };
  match leads_out {
    true => Err(of_windows(said)),
    false => Ok(Stroke { held, key }),
  }
}

pub fn only_held(said: &str) -> Result<Vec<VIRTUAL_KEY>, Trouble> {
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

fn held(names: &[String], said: &str) -> Result<Vec<VIRTUAL_KEY>, Trouble> {
  let mut held = Vec::new();
  for name in names {
    if OF_WINDOWS.contains(&&**name) {
      return Err(of_windows(said));
    }
    let key = held_key(name).ok_or_else(|| {
      Trouble::Refused(format!(
        "`{name}` cannot be held. The keys that can be are ctrl, shift and alt."
      ))
    })?;
    if !held.contains(&key) {
      held.push(key);
    }
  }
  Ok(held)
}

fn held_key(name: &str) -> Option<VIRTUAL_KEY> {
  HELD.iter().find(|(known, _)| *known == name).map(|(_, key)| *key)
}

fn key(name: &str, held: &mut Vec<VIRTUAL_KEY>, layout: HKL) -> Option<VIRTUAL_KEY> {
  if let Some((_, key)) = NAMED.iter().find(|(known, _)| *known == name) {
    return Some(*key);
  }
  if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<u16>().ok()) {
    return (1..=24).contains(&number).then(|| VIRTUAL_KEY(VK_F1.0 + number - 1));
  }
  let mut signs = name.chars();
  let (Some(only), None) = (signs.next(), signs.next()) else {
    return None;
  };
  match only {
    // Their keys have these numbers in every layout, also in one that writes other letters with them.
    'a'..='z' | '0'..='9' => Some(VIRTUAL_KEY(only.to_ascii_uppercase() as u16)),
    _ => sign(only, held, layout),
  }
}

/// It may need shift or other keys, which then are held too.
fn sign(sign: char, held: &mut Vec<VIRTUAL_KEY>, layout: HKL) -> Option<VIRTUAL_KEY> {
  let mut units = [0; 2];
  let [unit] = *sign.encode_utf16(&mut units) else {
    return None;
  };
  // SAFETY: it only reads the table of a layout, and a layout that is gone gives nothing.
  let [key, with] = unsafe { VkKeyScanExW(unit, layout) }.to_le_bytes();
  if (key, with) == (0xff, 0xff) {
    return SIGNS.iter().find(|(known, _)| *known == sign).map(|(_, key)| *key);
  }
  for (bit, needs) in [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)] {
    if with & bit != 0 && !held.contains(&needs) {
      held.push(needs);
    }
  }
  Some(VIRTUAL_KEY(key.into()))
}

fn of_windows(said: &str) -> Trouble {
  Trouble::Refused(format!(
    "`{said}` belongs to Windows and leads out of the app, so it is not pressed."
  ))
}

fn unknown(name: &str) -> Trouble {
  if OF_WINDOWS.contains(&name) {
    return of_windows(name);
  }
  Trouble::Refused(format!("There is no key `{name}`. Known are {KNOWN}."))
}
