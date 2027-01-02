use jiff::civil::Date;
use windows::Win32::Foundation::{ERROR_NOT_ENOUGH_QUOTA, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETSEL, TB_ENDTRACK, TB_THUMBPOSITION, TBS_VERT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetKeyboardLayout, MAPVK_VK_TO_VSC, MapVirtualKeyExW, VIRTUAL_KEY, VK_RETURN, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
  BM_CLICK, CB_FINDSTRINGEXACT, CB_GETCOUNT, CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_SETCURSEL, CBN_SELCHANGE,
  CBN_SELENDOK, CBS_DROPDOWNLIST, CBS_HASSTRINGS, CBS_OWNERDRAWFIXED, CBS_OWNERDRAWVARIABLE, CS_DBLCLKS, ES_MULTILINE,
  ES_READONLY, GCL_STYLE, GetClassLongPtrW, GetClientRect, GetDlgCtrlID, GetParent, IsChild, LB_FINDSTRINGEXACT,
  LB_GETCOUNT, LB_GETCURSEL, LB_GETSEL, LB_GETTEXT, LB_GETTEXTLEN, LB_SETCURSEL, LB_SETSEL, LBN_SELCHANGE,
  LBS_EXTENDEDSEL, LBS_HASSTRINGS, LBS_MULTIPLESEL, PostMessageW, RealChildWindowFromPoint, SMTO_ABORTIFHUNG,
  SMTO_ERRORONEXIT, SendMessageTimeoutW, WHEEL_DELTA, WM_CHAR, WM_COMMAND, WM_GETTEXT, WM_GETTEXTLENGTH, WM_HSCROLL,
  WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP,
  WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_USER, WM_VSCROLL,
};

use crate::hands::act::input::is_extended;
use crate::hands::act::{NAMES_TOLD, ONLY_A_NUMBER, READ_ONLY, Went, frame, lines, not_among, out_of_range};
use crate::hands::patience::LONGEST_ANSWER;
use crate::hands::stop::View;
use crate::hands::{App, Button, Handle, Point, Stop, Trouble, Way, window};

const SEVERAL: &str =
  "Several things in it have that name. Scroll to the one that you mean, look again, and use `press`.";
const ROOM: usize = 4_096;
const EM_GETPASSWORDCHAR: u32 = 0xD2;
const TBM_GETPOS: u32 = WM_USER;
const TBM_GETRANGEMIN: u32 = WM_USER + 1;
const TBM_GETRANGEMAX: u32 = WM_USER + 2;
const TBM_SETPOS: u32 = WM_USER + 5;
const FORMS: &str = "windowsforms10.";
/// Both kinds have the same numbers for it.
const DRAWN: u32 = (CBS_OWNERDRAWFIXED | CBS_OWNERDRAWVARIABLE) as u32;

struct OfAList {
  has_names: u32,
  find: u32,
  choose: u32,
  chosen: u32,
  count: u32,
  length: u32,
  name: u32,
  notices: &'static [u32],
}

const COMBO: OfAList = OfAList {
  has_names: CBS_HASSTRINGS as u32,
  find: CB_FINDSTRINGEXACT,
  choose: CB_SETCURSEL,
  chosen: CB_GETCURSEL,
  count: CB_GETCOUNT,
  length: CB_GETLBTEXTLEN,
  name: CB_GETLBTEXT,
  notices: &[CBN_SELENDOK, CBN_SELCHANGE],
};
const LIST: OfAList = OfAList {
  has_names: LBS_HASSTRINGS as u32,
  find: LB_FINDSTRINGEXACT,
  choose: LB_SETCURSEL,
  chosen: LB_GETCURSEL,
  count: LB_GETCOUNT,
  length: LB_GETTEXTLEN,
  name: LB_GETTEXT,
  notices: &[LBN_SELCHANGE],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
  Click,
  Keys,
  Scroll,
  Drag,
}

use Takes::{Click, Drag, Keys, Scroll};

/// The classes of windows that do with a message what they do with the mouse and the keyboard, each tried in a test with a
/// window of its own. All others get real input. WPF takes no message for such; Chromium and what draws itself look where
/// the mouse really is; the field of the new Notepad is a class of its own that nobody else can open to try it.
const KINDS: [(&str, &[Takes]); 13] = [
  // It selects by the moves that it is sent.
  ("edit", &[Click, Keys, Scroll, Drag]),
  // For what it selects it asks Windows where the mouse really is.
  ("richedit50w", &[Click, Keys, Scroll]),
  ("richedit20w", &[Click, Keys, Scroll]),
  // It has nothing to scroll and nothing to drag.
  ("button", &[Click, Keys]),
  // What is dragged out of these three goes by the real mouse.
  ("listbox", &[Click, Keys, Scroll]),
  ("syslistview32", &[Click, Keys, Scroll]),
  ("systreeview32", &[Click, Keys, Scroll]),
  ("combobox", &[Click, Keys, Scroll]),
  // The keys go to its combo box, which keeps the focus.
  ("combolbox", &[Click]),
  ("systabcontrol32", &[Click, Keys]),
  // Each of its fields takes digits and arrows.
  ("sysdatetimepick32", &[Click, Keys]),
  // It follows the moves that it is sent.
  ("msctls_trackbar32", &[Click, Keys, Scroll, Drag]),
  // What a program in WinForms draws itself. It hears a click by the message.
  ("window", &[Click, Keys, Scroll]),
];

pub struct Taker {
  app: String,
  view: View,
  window: HWND,
  kind: &'static str,
  is_of_forms: bool,
}

impl Taker {
  fn new(app: &App, stop: &Stop, window: Handle, what: Takes) -> Option<Self> {
    let class = window::class(window);
    // `WindowsForms10.EDIT.app.0.141b42a_r6_ad1`, where the last two parts change from start to start.
    let forms = class.strip_prefix(FORMS).and_then(|class| class.split('.').next());
    let (kind, takes) = KINDS.iter().find(|(kind, _)| *kind == forms.unwrap_or(&class))?;
    let is_of_forms = forms.is_some();
    // Any program can call a class of its own `window`.
    (takes.contains(&what) && (is_of_forms || *kind != "window")).then(|| Self {
      app: app.name.clone(),
      view: stop.view(),
      window: window.into(),
      kind,
      is_of_forms,
    })
  }

  pub fn under(app: &App, stop: &Stop, window: Handle, point: Point, what: Takes) -> Option<Self> {
    let mut at = window;
    loop {
      // SAFETY: a window that is gone has no child.
      let inner = unsafe { RealChildWindowFromPoint(at.into(), in_what_it_draws(at, point)?) };
      match inner.is_invalid() || Handle::from(inner) == at {
        true => return Self::new(app, stop, at, what),
        false => at = inner.into(),
      }
    }
  }

  pub fn focused(app: &App, stop: &Stop, window: Handle, found_by_look: Option<Handle>) -> Option<Self> {
    let root = window::root(window).unwrap_or(window);
    // SAFETY: a window that is gone is no child.
    let is_in = |other: &Handle| *other == root || unsafe { IsChild(root.into(), (*other).into()) }.as_bool();
    let focus = window::keyboard_in(window::thread_of(root)).and_then(|keyboard| keyboard.focus);
    Self::new(app, stop, found_by_look.into_iter().chain(focus).find(is_in)?, Keys)
  }

  pub fn of(app: &App, stop: &Stop, window: Handle) -> Option<Self> {
    Self::new(app, stop, window, Click)
  }

  pub fn is_button(&self) -> bool {
    self.kind == "button"
  }

  /// UI Automation chooses in the first three without a word to the program. What WinForms draws itself answers no question
  /// any more while a dialog is open that was opened that way.
  pub fn wants_a_click(&self) -> bool {
    ["listbox", "combolbox", "systabcontrol32", "window"].contains(&self.kind)
  }

  pub fn press(&self) -> Result<(), Trouble> {
    self.post(BM_CLICK, 0, 0)
  }

  pub fn has(&self, point: Point) -> bool {
    in_what_it_draws(self.window.into(), point).is_some()
  }

  pub fn set_if_it_can(&self, value: &str, sent: &mut Option<Way>) -> Result<Option<Went>, Trouble> {
    match self.kind {
      "edit" | "richedit50w" | "richedit20w" => self.write(value, sent).map(Some),
      "combobox" | "listbox" => self.choose_if_it_can(value, sent),
      "msctls_trackbar32" => self.slide(value, sent).map(Some),
      "sysdatetimepick32" => self.set_date(value, sent).map(Some),
      _ => Ok(None),
    }
  }

  fn set_date(&self, value: &str, sent: &mut Option<Way>) -> Result<Went, Trouble> {
    let window = self.window.into();
    let Some(wanted) = window::iso_date(value) else {
      return Err(super::refused("The date must be a valid YYYY-MM-DD."));
    };
    let Some(before) = window::displayed_date(window) else {
      return Err(super::refused(
        "This date picker does not show a supported YYYY-MM-DD date.",
      ));
    };
    // With yyyy-dd-MM even an exact match could be a different date. Only a value above 12 proves the order.
    let check_day = if before.day() <= 12 && wanted.month() != wanted.day() {
      if wanted.day() <= 12 {
        return Err(super::refused(
          "The date picker does not tell which field is the month. No date was entered.",
        ));
      }
      let Ok(date) = Date::new(before.year(), before.month(), wanted.day()) else {
        return Err(super::refused(
          "The requested day does not fit the displayed month. The field order is unclear. No date was entered.",
        ));
      };
      Some(date)
    } else {
      None
    };
    if before == wanted {
      *sent = Some(Way::Message);
      return Ok(Went::ReadBack);
    }
    let mut size = RECT::default();
    // SAFETY: the rectangle lives until the call returns.
    if unsafe { GetClientRect(self.window, &mut size) }.is_err() || size.right < 48 || size.bottom < 8 {
      return Err(Trouble::Changed);
    }
    // DTM_SETSYSTEMTIME takes a pointer in the other process. Select the year and enter the displayed parts instead.
    let first = pack(POINT {
      x: 8,
      y: size.bottom / 2,
    });
    let select_year = || {
      self.send(WM_LBUTTONDOWN, 1, first)?;
      self.send(WM_LBUTTONUP, 0, first)
    };
    let next = || {
      let about = self.about(VK_RIGHT);
      self.send(WM_KEYDOWN, VK_RIGHT.0.into(), about)?;
      self.send(WM_KEYUP, VK_RIGHT.0.into(), about | 0xC000_0000)
    };
    let unconfirmed =
      || super::refused("The date control did not confirm the requested date. It may have changed in part.");
    let enter = |part: &str| {
      for digit in part.chars() {
        self.sign(digit)?;
      }
      window::displayed_date(window).ok_or_else(unconfirmed)
    };
    *sent = Some(Way::Message);
    select_year()?;
    if let Some(expected) = check_day {
      next()?;
      next()?;
      if enter(&value[8..])? != expected {
        return Err(unconfirmed());
      }
      if expected == wanted {
        return Ok(Went::ReadBack);
      }
      select_year()?;
    }
    if enter(&value[..4])?.year() != wanted.year() {
      return Err(unconfirmed());
    }
    next()?;
    let now = enter(&value[5..7])?;
    if now.year() != wanted.year() || now.month() != wanted.month() {
      return Err(unconfirmed());
    }
    if now != wanted {
      next()?;
      if enter(&value[8..])? != wanted {
        return Err(unconfirmed());
      }
    }
    Ok(Went::ReadBack)
  }

  /// As if it was typed over all that was there. A long field says nothing to its program of a text that is only set.
  fn write(&self, value: &str, sent: &mut Option<Way>) -> Result<Went, Trouble> {
    if window::style(self.window.into()) & ES_READONLY as u32 != 0 {
      return Err(Trouble::Refused(READ_ONLY.into()));
    }
    let wanted = lines(value);
    *sent = Some(Way::Message);
    self.send(EM_SETSEL, 0, -1)?;
    self.send_text(EM_REPLACESEL, 1, &wanted.replace('\n', "\r\n"))?;
    let mut now = vec![0_u16; self.send(WM_GETTEXTLENGTH, 0, 0)? + 1];
    let length = self.send(WM_GETTEXT, now.len(), now.as_mut_ptr() as isize)?;
    let now = lines(&String::from_utf16_lossy(&now[..length.min(now.len())]));
    Ok(Went::read_back_if(now == wanted))
  }

  /// By UI Automation the program would not hear of it.
  fn choose_if_it_can(&self, name: &str, sent: &mut Option<Way>) -> Result<Option<Went>, Trouble> {
    let style = window::style(self.window.into());
    let of = if self.kind == "combobox" { &COMBO } else { &LIST };
    // One that the program draws has perhaps no names, and gives numbers instead.
    if style & DRAWN != 0 && style & of.has_names == 0 {
      return Ok(None);
    }
    let at = self.send_text(of.find, usize::MAX, name)?;
    // -1 in the width of the other program.
    if at as i32 == -1 {
      // Into the others anything can be written.
      let is_only_to_choose = self.kind != "combobox" || style & CBS_DROPDOWNLIST as u32 == CBS_DROPDOWNLIST as u32;
      return match is_only_to_choose {
        true => Err(not_among(&self.names(of)?)),
        false => Ok(None),
      };
    }
    if self.send_text(of.find, at, name)? != at {
      return Err(Trouble::Refused(SEVERAL.into()));
    }
    *sent = Some(Way::Message);
    let takes_many = self.kind == "listbox" && style & (LBS_MULTIPLESEL | LBS_EXTENDEDSEL) as u32 != 0;
    let is_chosen = match takes_many {
      true => {
        self.send(LB_SETSEL, 0, -1)?;
        let chosen = self.send(LB_SETSEL, 1, at as isize);
        chosen.and_then(|_| Ok(self.send(LB_GETSEL, at, 0)? as i32 > 0))
      }
      false => {
        self.send(of.choose, at, 0)?;
        self.send(of.chosen, 0, 0).map(|chosen| chosen == at)
      }
    };
    // SAFETY: a window that is gone has no number.
    let number = unsafe { GetDlgCtrlID(self.window) } as usize & 0xffff;
    // The list shows another choice by now, so its program hears of it also if the call was stopped meanwhile.
    for notice in of.notices {
      self.tells(WM_COMMAND, (*notice as usize) << 16 | number)?;
    }
    Ok(Some(Went::arrived_if(is_chosen?)))
  }

  fn names(&self, of: &OfAList) -> Result<Vec<String>, Trouble> {
    let mut names = Vec::new();
    for at in 0..self.send(of.count, 0, 0)?.min(NAMES_TOLD) {
      let length = self.send(of.length, at, 0)? as i32;
      // Windows writes all that there is, and it can have grown since then.
      let mut name = vec![0_u16; length.max(0) as usize + ROOM];
      self.send(of.name, at, name.as_mut_ptr() as isize)?;
      names.push(
        name
          .split(|unit| *unit == 0)
          .next()
          .map(String::from_utf16_lossy)
          .unwrap_or_default(),
      );
    }
    Ok(names)
  }

  fn slide(&self, value: &str, sent: &mut Option<Way>) -> Result<Went, Trouble> {
    let Ok(number) = value.trim().parse::<f64>() else {
      return Err(Trouble::Refused(ONLY_A_NUMBER.into()));
    };
    let (least, most) = (
      self.send(TBM_GETRANGEMIN, 0, 0)? as i32,
      self.send(TBM_GETRANGEMAX, 0, 0)? as i32,
    );
    let (least, most) = (f64::from(least), f64::from(most));
    if !(least..=most).contains(&number.round()) {
      return Err(out_of_range(least, most));
    }
    let to = number.round() as i32;
    *sent = Some(Way::Message);
    self.send(TBM_SETPOS, 1, to as isize)?;
    let turned = match window::style(self.window.into()) & TBS_VERT != 0 {
      true => WM_VSCROLL,
      false => WM_HSCROLL,
    };
    self.tells(turned, (to as usize & 0xffff) << 16 | TB_THUMBPOSITION as usize)?;
    self.tells(turned, TB_ENDTRACK as usize)?;
    Ok(Went::read_back_if(self.send(TBM_GETPOS, 0, 0)? as i32 == to))
  }

  /// A control tells its program only of what a person does. So this says it in its name.
  fn tells(&self, message: u32, what: usize) -> Result<(), Trouble> {
    // SAFETY: a window that is gone has none.
    match unsafe { GetParent(self.window) } {
      Ok(parent) => self.post_to(parent, message, what, self.window.0 as isize),
      Err(_) => Ok(()),
    }
  }

  pub fn is_on(&self) -> bool {
    frame::is_enabled(self.window.into())
  }

  pub fn is_same(&self, other: &Self) -> bool {
    self.window == other.window
  }

  /// WinForms asks Windows what lies at the place of a click, and drops it if that is another window.
  pub fn has_to_be_seen(&self) -> bool {
    self.is_of_forms
  }

  pub fn draws_itself(&self) -> bool {
    self.kind == "window"
  }

  pub fn is(&self, window: Handle) -> bool {
    self.window == window.into()
  }

  pub fn is_password(&self) -> Result<bool, Trouble> {
    match self.kind {
      "edit" | "richedit50w" | "richedit20w" => Ok(self.send(EM_GETPASSWORDCHAR, 0, 0)? != 0),
      _ => Ok(false),
    }
  }

  pub fn click(&self, at: Point, button: Button, times: u32) -> Result<(), Trouble> {
    let (down, up, twice, held) = match button {
      Button::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, 0x1),
      Button::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_RBUTTONDBLCLK, 0x2),
      Button::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MBUTTONDBLCLK, 0x10),
    };
    let place = pack(in_it(self.window, at));
    // SAFETY: a window that is gone has no style.
    let knows_twice = unsafe { GetClassLongPtrW(self.window, GCL_STYLE) } as u32 & CS_DBLCLKS.0 != 0;
    for time in 0..times {
      let down = if knows_twice && time % 2 == 1 { twice } else { down };
      self.post(down, held, place)?;
      self.post(up, 0, place)?;
    }
    Ok(())
  }

  pub fn drag(&self, from: Point, over: &[Point]) -> Result<(), Trouble> {
    let place = |at: &Point| pack(in_it(self.window, *at));
    self.post(WM_LBUTTONDOWN, 0x1, place(&from))?;
    let moved = over
      .iter()
      .try_for_each(|point| self.post(WM_MOUSEMOVE, 0x1, place(point)));
    let end = if moved.is_ok() {
      over.last().unwrap_or(&from)
    } else {
      &from
    };
    moved.and(self.post(WM_LBUTTONUP, 0, place(end)))
  }

  pub fn turn_wheel(&self, at: Point, down: i32, right: i32) -> Result<(), Trouble> {
    let place = pack(POINT { x: at.x, y: at.y });
    for (message, notch) in [(WM_MOUSEWHEEL, -down), (WM_MOUSEHWHEEL, right)] {
      if notch != 0 {
        let turned = (notch * WHEEL_DELTA as i32) as i16 as u16;
        self.send(message, usize::from(turned) << 16, place)?;
      }
    }
    Ok(())
  }

  pub fn key(&self, key: VIRTUAL_KEY) -> Result<(), Trouble> {
    let about = self.about(key);
    self.post(WM_KEYDOWN, key.0.into(), about)?;
    self.post(WM_KEYUP, key.0.into(), about | 0xC000_0000)
  }

  pub fn sign(&self, sign: char) -> Result<(), Trouble> {
    for (at, unit) in sign.encode_utf16(&mut [0; 2]).iter().enumerate() {
      // Its first half can have made it a field for a password.
      if at > 0 && self.is_password()? {
        return Err(super::refused(super::PASSWORD));
      }
      self.send(WM_CHAR, usize::from(*unit), 1)?;
    }
    Ok(())
  }

  /// In a field of one line Enter is a key, and does something.
  pub fn new_line_if_it_has_lines(&self) -> Result<bool, Trouble> {
    let is_long = window::style(self.window.into()) & ES_MULTILINE as u32 != 0;
    match self.kind {
      "edit" if is_long => self.sign('\r')?,
      "richedit50w" | "richedit20w" if is_long => {
        let about = self.about(VK_RETURN);
        self.send(WM_KEYDOWN, VK_RETURN.0.into(), about)?;
        self.send(WM_KEYUP, VK_RETURN.0.into(), about | 0xC000_0000)?;
      }
      _ => return Ok(false),
    }
    Ok(true)
  }

  /// As the keyboard itself would say it: once, from which key, and whether that is one of the later ones.
  fn about(&self, key: VIRTUAL_KEY) -> isize {
    let thread = window::thread_of(self.window.into());
    // SAFETY: both only read a table.
    let scan = unsafe { MapVirtualKeyExW(key.0.into(), MAPVK_VK_TO_VSC, Some(GetKeyboardLayout(thread))) };
    (1 | scan << 16 | u32::from(is_extended(key)) << 24) as isize
  }

  fn send(&self, message: u32, what: usize, about: isize) -> Result<usize, Trouble> {
    if !matches!(message, WM_KEYUP | WM_LBUTTONUP) {
      self.view.check()?;
    }
    let mut answer = 0;
    let flags = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
    // SAFETY: what a message points to lives until it returns, and so does `answer`.
    let is_answered = unsafe {
      SendMessageTimeoutW(
        self.window,
        message,
        WPARAM(what),
        LPARAM(about),
        flags,
        LONGEST_ANSWER.as_millis() as u32,
        Some(&mut answer),
      )
    };
    match is_answered.0 != 0 {
      true => Ok(answer),
      false if window::exists(self.window.into()) => Err(self.hangs()),
      false => Err(Trouble::Closed),
    }
  }

  /// Windows takes the text over to the other program itself, for these messages are its own.
  fn send_text(&self, message: u32, what: usize, text: &str) -> Result<usize, Trouble> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    self.send(message, what, text.as_ptr() as isize)
  }

  fn hangs(&self) -> Trouble {
    Trouble::Hangs { app: self.app.clone() }
  }

  fn post(&self, message: u32, what: usize, about: isize) -> Result<(), Trouble> {
    // A key or button already down must still come up.
    if !matches!(message, WM_KEYUP | WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP) {
      self.view.check()?;
    }
    self.post_to(self.window, message, what, about)
  }

  fn post_to(&self, window: HWND, message: u32, what: usize, about: isize) -> Result<(), Trouble> {
    // SAFETY: none of the messages that are posted points to anything.
    match unsafe { PostMessageW(Some(window), message, WPARAM(what), LPARAM(about)) } {
      Ok(()) => Ok(()),
      Err(error) if error.code() == ERROR_NOT_ENOUGH_QUOTA.to_hresult() => Err(self.hangs()),
      Err(_) => Err(Trouble::Closed),
    }
  }
}

/// In the pixels of the screen. Windows makes others of them for a window that does not know its scale.
fn pack(point: POINT) -> isize {
  ((point.y & 0xffff) << 16 | point.x & 0xffff) as isize
}

fn in_it(window: HWND, point: Point) -> POINT {
  let mut at = POINT { x: point.x, y: point.y };
  // SAFETY: `at` lives until it returns. A window that is gone leaves it as it is.
  let _ = unsafe { ScreenToClient(window, &mut at) };
  at
}

fn in_what_it_draws(window: Handle, point: Point) -> Option<POINT> {
  let at = in_it(window.into(), point);
  let mut size = RECT::default();
  // SAFETY: `size` lives until it returns.
  let is_known = unsafe { GetClientRect(window.into(), &mut size) }.is_ok();
  (is_known && (0..size.right).contains(&at.x) && (0..size.bottom).contains(&at.y)).then_some(at)
}
