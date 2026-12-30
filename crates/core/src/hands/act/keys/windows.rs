use std::mem;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, MAPVK_VK_TO_VSC, MapVirtualKeyExW, ToUnicodeEx, VIRTUAL_KEY,
  VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT,
  VK_LCONTROL, VK_LEFT, VK_LSHIFT, VK_MENU, VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6,
  VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT,
  VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VkKeyScanExW,
};
use windows::core::w;

use super::{ALT_GR, Layout, SHIFT, Stroke};
use crate::hands::{Handle, window};

pub type Key = VIRTUAL_KEY;
pub type Board = HKL;

pub const NAMED: [(&str, VIRTUAL_KEY); 28] = [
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

pub const CAN_BE_HELD: &str = "ctrl, shift and alt";
/// It opens the menu of a window. The others do nothing by themselves, and two of them change the layout.
pub const OPENS_THE_MENU: Option<VIRTUAL_KEY> = Some(VK_MENU);
pub const ENTER: VIRTUAL_KEY = VK_RETURN;
pub const TAB: VIRTUAL_KEY = VK_TAB;
pub const HELD: [(&str, VIRTUAL_KEY); 5] = [
  ("ctrl", VK_CONTROL),
  ("control", VK_CONTROL),
  ("shift", VK_SHIFT),
  ("alt", VK_MENU),
  ("option", VK_MENU),
];

pub const OF_THE_SYSTEM: [&str; 6] = ["win", "windows", "meta", "super", "cmd", "command"];

pub const KNOWN: &str = "enter, tab, escape, space, backspace, delete, insert, home, end, pageup, pagedown, up, down, left, right, \
                     f1 to f24, a letter, a digit or a sign, with ctrl, shift or alt before it, such as `ctrl+shift+s`";

/// `None` if no key types just this sign.
pub fn to_type(sign: char, layout: &dyn Layout) -> Option<Stroke> {
  let (key, held) = layout.key_of(sign)?;
  // Caps Lock turns Shift round, for some keys only.
  let mut ways = [held, held ^ SHIFT].into_iter();
  let held = ways.find(|held| held & !(SHIFT | ALT_GR) == 0 && layout.typed_by(key, *held) == Some(sign))?;
  let mut stroke = Stroke::from(key);
  if held & SHIFT != 0 {
    stroke.held.push(VK_SHIFT);
  }
  match held & ALT_GR {
    0 => {}
    ALT_GR => stroke.held.extend([VK_LCONTROL, VK_RMENU]),
    _ => return None,
  }
  Some(stroke)
}

/// By the keys that go by, for Windows tells its state only to a thread that gets input, and none of ours does.
#[derive(Clone, Copy, Debug, Default)]
pub struct CapsLock {
  pub is_on: bool,
  pub shift_ends_it: bool,
  is_down: bool,
}

impl CapsLock {
  /// Right only in a thread that has just begun.
  pub fn at_the_start_of_a_thread() -> Self {
    // SAFETY: both only ask for the state of a key.
    let (state, now) = unsafe { (GetKeyState(VK_CAPITAL.0.into()), GetAsyncKeyState(VK_CAPITAL.0.into())) };
    Self {
      is_on: state & 1 != 0,
      shift_ends_it: does_shift_end_caps_lock(),
      is_down: now < 0,
    }
  }

  pub fn sees(&mut self, key: VIRTUAL_KEY, is_pressed: bool) {
    match key {
      VK_CAPITAL => {
        // A key that is held is told again and again.
        if is_pressed && !self.is_down {
          self.is_on = self.shift_ends_it || !self.is_on;
        }
        self.is_down = is_pressed;
      }
      VK_SHIFT | VK_LSHIFT | VK_RSHIFT if is_pressed && self.shift_ends_it => self.is_on = false,
      _ => {}
    }
  }
}

pub struct Installed {
  layout: HKL,
  caps_lock: CapsLock,
}

impl Installed {
  pub fn in_thread(thread: u32, caps_lock: CapsLock) -> Option<Self> {
    // SAFETY: it only asks for the layout of a thread, and one that is gone has none.
    let layout = unsafe { GetKeyboardLayout(thread) };
    let types_by_itself = thread != 0 && !layout.is_invalid() && !has_a_method_of_input(layout);
    types_by_itself.then_some(Self { layout, caps_lock })
  }
}

impl Layout for Installed {
  fn key_of(&self, sign: char) -> Option<(VIRTUAL_KEY, u8)> {
    key_in(sign, self.layout)
  }

  fn typed_by(&self, key: VIRTUAL_KEY, held: u8) -> Option<char> {
    let mut keys = [0; 256];
    let mut press = |keys_held: &[VIRTUAL_KEY]| keys_held.iter().for_each(|key| keys[usize::from(key.0)] = 0x80);
    press(&[key]);
    if held & SHIFT != 0 {
      press(&[VK_SHIFT]);
    }
    if held & ALT_GR != 0 {
      press(&[VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU]);
    }
    if self.caps_lock.is_on && (held & SHIFT == 0 || !self.caps_lock.shift_ends_it) {
      keys[usize::from(VK_CAPITAL.0)] = 1;
    }
    let mut units = [0; 8];
    // SAFETY: all that it reads and writes lives until it returns.
    let count = unsafe {
      let scan = MapVirtualKeyExW(key.0.into(), MAPVK_VK_TO_VSC, Some(self.layout));
      ToUnicodeEx(
        key.0.into(),
        scan,
        &keys,
        &mut units,
        LEAVES_THE_KEYBOARD_AS_IT_IS,
        Some(self.layout),
      )
    };
    match (count, char::from_u32(units[0].into())) {
      (1, Some(sign)) => Some(sign),
      _ => None,
    }
  }
}

const LEAVES_THE_KEYBOARD_AS_IT_IS: u32 = 1 << 2;

/// It takes the keys for itself, to make signs of several. Those are Chinese, Japanese, Korean and Vietnamese.
fn has_a_method_of_input(layout: HKL) -> bool {
  let number = layout.0 as usize;
  let language = number & 0x3ff;
  [0x04, 0x11, 0x12, 0x2a].contains(&language) || number >> 28 & 0xf == 0xe
}

/// A setting of Windows, for people who know it from a typewriter.
fn does_shift_end_caps_lock() -> bool {
  const SHIFT_ENDS_IT: u32 = 1 << 16;
  let mut how = 0_u32;
  let mut size = mem::size_of::<u32>() as u32;
  // SAFETY: Windows writes one number, and is told how large it is.
  let asked = unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      w!("Keyboard Layout"),
      w!("Attributes"),
      RRF_RT_REG_DWORD,
      None,
      Some((&raw mut how).cast()),
      Some(&mut size),
    )
  };
  asked.is_ok() && how & SHIFT_ENDS_IT != 0
}

/// It may need shift or other keys, which then are held too.
pub fn sign(sign: char, held: &mut Vec<VIRTUAL_KEY>, board: &Board) -> Option<VIRTUAL_KEY> {
  let Some((key, with)) = key_in(sign, *board) else {
    return SIGNS.iter().find(|(known, _)| *known == sign).map(|(_, key)| *key);
  };
  for (bit, needs) in [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)] {
    if with & bit != 0 && !held.contains(&needs) {
      held.push(needs);
    }
  }
  Some(key)
}

fn key_in(sign: char, layout: HKL) -> Option<(VIRTUAL_KEY, u8)> {
  let unit = u16::try_from(u32::from(sign)).ok()?;
  // SAFETY: it only reads the table of a layout, and a layout that is gone gives nothing.
  let [key, with] = unsafe { VkKeyScanExW(unit, layout) }.to_le_bytes();
  ((key, with) != (0xff, 0xff)).then_some((VIRTUAL_KEY(key.into()), with))
}

pub fn board_of(window: Handle) -> HKL {
  // SAFETY: it only asks for the layout of a thread.
  unsafe { GetKeyboardLayout(window::thread_of(window)) }
}

pub fn leads_out(held: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> bool {
  let has = |key| held.contains(&key);
  match key {
    VK_TAB => has(VK_MENU),
    VK_ESCAPE => has(VK_MENU) || has(VK_CONTROL),
    VK_DELETE => has(VK_MENU) && has(VK_CONTROL),
    _ => false,
  }
}

pub fn function_key(number: u16) -> Option<VIRTUAL_KEY> {
  (1..=24).contains(&number).then(|| VIRTUAL_KEY(VK_F1.0 + number - 1))
}

/// Their keys have these numbers in every layout, also in one that writes other letters with them.
pub fn letter_or_digit(sign: char, _: &Board) -> Option<VIRTUAL_KEY> {
  Some(VIRTUAL_KEY(sign.to_ascii_uppercase() as u16))
}

#[cfg(test)]
mod tests {
  use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, VK_A};

  use super::*;

  const AMERICAN: usize = 0x0409_0409;

  fn installed() -> Vec<HKL> {
    let mut all = [HKL::default(); 32];
    // SAFETY: Windows writes no more than there is room for.
    let count = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all[..count as usize].to_vec()
  }

  #[test]
  fn hands_type_with_each_layout_of_this_computer_only_what_its_keys_say() {
    for layout in installed().into_iter().filter(|layout| !has_a_method_of_input(*layout)) {
      for is_caps_lock_on in [false, true] {
        let caps_lock = CapsLock {
          is_on: is_caps_lock_on,
          ..Default::default()
        };
        let layout = Installed { layout, caps_lock };
        for sign in (' '..='~').chain("äöüßéñ§°€“ї😀".chars()) {
          let Some(stroke) = to_type(sign, &layout) else { continue };
          let has = |key| stroke.held.contains(&key);
          let held = if has(VK_SHIFT) { SHIFT } else { 0 } | if has(VK_RMENU) { ALT_GR } else { 0 };
          assert_eq!(layout.typed_by(stroke.key, held), Some(sign), "{:?}", layout.layout);
        }
      }
    }
  }

  #[test]
  fn hands_type_a_letter_as_it_is_meant_also_while_caps_lock_is_on() {
    let Some(layout) = installed().into_iter().find(|layout| layout.0 as usize == AMERICAN) else {
      return;
    };
    let with = |held: &[VIRTUAL_KEY]| {
      let held = held.to_vec();
      Some(Stroke { held, key: VK_A })
    };
    for (is_on, shift_ends_it, large, small) in [
      (false, false, with(&[VK_SHIFT]), with(&[])),
      (true, false, with(&[]), with(&[VK_SHIFT])),
      (true, true, with(&[VK_SHIFT]), None),
    ] {
      let caps_lock = CapsLock {
        is_on,
        shift_ends_it,
        is_down: false,
      };
      let layout = Installed { layout, caps_lock };
      assert_eq!((to_type('A', &layout), to_type('a', &layout)), (large, small));
      assert_eq!((to_type('ß', &layout), to_type('😀', &layout)), (None, None));
    }
  }

  #[test]
  fn hands_know_a_layout_that_takes_the_keys_for_itself() {
    for (number, is_so) in [
      (AMERICAN, false),
      (0x0407_0407, false),
      (0x0804_0804, true),
      (0x0411_0411, true),
      (0x0412_0412, true),
      (0xe001_0409, true),
      (0xf0a8_0422, false),
    ] {
      let layout = HKL(std::ptr::without_provenance_mut(number));
      assert_eq!(has_a_method_of_input(layout), is_so, "{number:x}");
    }
  }
}
