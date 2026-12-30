use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
  GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
  GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_ESCAPE, VK_LAUNCH_APP2,
  VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RETURN, VK_RMENU, VK_RWIN,
  VK_SHIFT, VK_TAB, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::{
  CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, KillTimer,
  LLKHF_ALTDOWN, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW,
  UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
  WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};
use windows::core;

use super::{Heard, Touch};
use crate::hands::act::keys::CapsLock;
use crate::hands::{Handle, window};

const LOOKS_EVERY: Duration = Duration::from_millis(50);

/// Windows marks with it the left Ctrl that it presses and lifts by itself with each AltGr, also with ours.
const MADE_UP: u32 = 0x200;

const HOLDS: [VIRTUAL_KEY; 10] = [
  VK_LBUTTON,
  VK_RBUTTON,
  VK_MBUTTON,
  VK_XBUTTON1,
  VK_XBUTTON2,
  VK_SHIFT,
  VK_CONTROL,
  VK_MENU,
  VK_LWIN,
  VK_RWIN,
];

thread_local! {
  static EAR: RefCell<Option<Arc<Heard>>> = const { RefCell::new(None) };
}

pub fn idle_so_far() -> Duration {
  let mut last = LASTINPUTINFO {
    cbSize: size_of::<LASTINPUTINFO>() as u32,
    dwTime: 0,
  };
  // SAFETY: `last` says how large it is.
  match unsafe { GetLastInputInfo(&mut last) }.as_bool() {
    // SAFETY: it only reads a clock.
    true => Duration::from_millis(unsafe { GetTickCount() }.wrapping_sub(last.dwTime).into()),
    false => Duration::ZERO,
  }
}

pub struct Ear {
  thread: u32,
  listens: JoinHandle<()>,
}

impl Ear {
  /// Nothing is pressed unheard any more once this is back.
  pub fn opens(heard: Arc<Heard>) -> Option<Self> {
    let (begun, begins) = mpsc::channel();
    let listens = thread::spawn(move || listen(heard, &begun));
    let thread = begins.recv().ok()?.ok()?;
    Some(Self { thread, listens })
  }

  pub fn closes(self) {
    // SAFETY: the thread is ours, and it is there until it was joined.
    let told = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    if told.is_ok() {
      let _ = self.listens.join();
    }
  }
}

/// A key or a button that is not ours.
pub fn is_held(ours: Option<VIRTUAL_KEY>) -> bool {
  // SAFETY: it only asks for the state of a key.
  let is_down = |key: &VIRTUAL_KEY| Some(*key) != ours && unsafe { GetAsyncKeyState(key.0.into()) } < 0;
  HOLDS.iter().any(is_down)
}

fn listen(heard: Arc<Heard>, begun: &Sender<core::Result<u32>>) {
  EAR.set(Some(heard.clone()));
  // SAFETY: Windows calls all hooks on this very thread while it waits for messages below, and they are gone before it
  // ends. It takes a hook away that is slow to answer, so this thread goes before others.
  unsafe {
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    // The place of a click comes in real pixels.
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let hooks = GetModuleHandleW(None).and_then(|ours| {
      let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), Some(ours.into()), 0)?;
      let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(ours.into()), 0);
      if mouse.is_err() {
        let _ = UnhookWindowsHookEx(keys);
      }
      Ok([keys, mouse?])
    });
    let hooks = match hooks {
      Ok(hooks) => hooks,
      Err(error) => return drop(begun.send(Err(error))),
    };
    let fronts = SetWinEventHook(
      EVENT_SYSTEM_FOREGROUND,
      EVENT_SYSTEM_FOREGROUND,
      None,
      Some(front),
      0,
      0,
      WINEVENT_OUTOFCONTEXT,
    );
    // The hooks are there already and wait for this thread, so nothing is pressed unseen meanwhile.
    heard.since().caps_lock = CapsLock::at_the_start_of_a_thread();
    looks_until_told_to_end(begun);
    for hook in hooks {
      let _ = UnhookWindowsHookEx(hook);
    }
    let _ = UnhookWinEvent(fronts);
  }
}

fn looks_until_told_to_end(begun: &Sender<core::Result<u32>>) {
  // SAFETY: the timer and the messages are of this thread, and the timer is gone before it ends.
  unsafe {
    let looks = SetTimer(None, 0, LOOKS_EVERY.as_millis() as u32, Some(looks_by_itself));
    if looks == 0 {
      return drop(begun.send(Err(core::Error::from_thread())));
    }
    let mut message = MSG::default();
    // Until it has once asked for a message it cannot be told to end.
    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
    let _ = begun.send(Ok(GetCurrentThreadId()));
    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
      DispatchMessageW(&message);
    }
    let _ = KillTimer(None, looks);
  }
}

/// It asks for itself which one is in front, for what Windows tells here can be over by now.
unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
  looks_at_the_front();
}

/// Windows does not tell of each window: one that an app brings up right as the person clicks is left out.
unsafe extern "system" fn looks_by_itself(_: HWND, _: u32, _: usize, _: u32) {
  looks_at_the_front();
}

fn looks_at_the_front() {
  EAR.with_borrow(|heard| {
    if let Some(heard) = heard {
      heard.looks_at_the_front();
    }
  });
}

unsafe extern "system" fn key(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
  // SAFETY: with this code Windows points to one of these until we return.
  let key = (code == HC_ACTION as i32).then(|| unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) });
  let is_pressed = [WM_KEYDOWN, WM_SYSKEYDOWN].contains(&(what.0 as u32));
  if let Some(key) = key {
    let touch = match is_pressed {
      true => {
        // SAFETY: it only asks for the state of a key.
        let is_ctrl_held = unsafe { GetAsyncKeyState(VK_CONTROL.0.into()) } < 0;
        let is_alt_held = key.flags.contains(LLKHF_ALTDOWN);
        let front = window::front().unwrap_or(Handle(0));
        match VIRTUAL_KEY(key.vkCode as u16) {
          // With the Alt of an agent the person has not switched windows but wants it to stop.
          VK_ESCAPE if is_alt_held && only_the_agent_holds_alt() => Touch::Esc(front),
          key => touch_of(key, is_ctrl_held, is_alt_held, front),
        }
      }
      false => Touch::Other,
    };
    if [VK_MENU, VK_LMENU, VK_RMENU].contains(&VIRTUAL_KEY(key.vkCode as u16)) {
      EAR.with_borrow(|heard| {
        if let Some(heard) = heard {
          heard.since().sees_alt(key.dwExtraInfo, is_pressed);
        }
      });
    }
    if !is_made_up(key) {
      hears(key.dwExtraInfo, touch);
    }
  }

  // SAFETY: it is called with what we got.
  let taken = unsafe { CallNextHookEx(None, code, what, about) };
  // Another program can take a key away, for example to make another one of Caps Lock.
  if let Some(key) = key.filter(|_| taken == LRESULT(0)) {
    EAR.with_borrow(|heard| {
      if let Some(heard) = heard {
        let key = VIRTUAL_KEY(key.vkCode as u16);
        heard.since().caps_lock.sees(key, is_pressed);
      }
    });
  }

  taken
}

fn only_the_agent_holds_alt() -> bool {
  EAR.with_borrow(|heard| {
    let since = heard.as_ref().map(|heard| heard.since());
    since.is_some_and(|since| since.agent_holds_alt && !since.person_holds_alt)
  })
}

fn is_made_up(key: &KBDLLHOOKSTRUCT) -> bool {
  key.vkCode == u32::from(VK_LCONTROL.0) && key.scanCode & MADE_UP != 0
}

fn touch_of(key: VIRTUAL_KEY, is_ctrl_held: bool, is_alt_held: bool, front: Handle) -> Touch {
  match key {
    VK_LWIN | VK_RWIN => Touch::Switch,
    VK_TAB | VK_ESCAPE if is_alt_held => Touch::Switch,
    VK_ESCAPE => Touch::Esc(front),
    VK_CAPITAL => Touch::Other,
    // The keys for the sound and the browser stand between these two as well, and are for no window.
    _ if (VK_LSHIFT.0..=VK_LAUNCH_APP2.0).contains(&key.0) => Touch::Other,
    VK_RETURN => Touch::Command(front),
    // Both at once is what AltGr gives, and that types signs such as @.
    _ if is_ctrl_held != is_alt_held => Touch::Command(front),
    _ => Touch::Key(front),
  }
}

unsafe extern "system" fn mouse(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
  if code == HC_ACTION as i32 {
    // SAFETY: with this code Windows points to one of these until we return.
    let mouse = unsafe { &*(about.0 as *const MSLLHOOKSTRUCT) };
    let goes_down = [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN].contains(&(what.0 as u32));
    let touch = match goes_down {
      true => touch_of_a_click(window_at(mouse.pt)),
      false => Touch::Mouse,
    };
    hears(mouse.dwExtraInfo, touch);
  }

  // SAFETY: it is called with what we got.
  unsafe { CallNextHookEx(None, code, what, about) }
}

/// What shows an agent never comes to the front, so whoever clicks on it stays where they were.
fn touch_of_a_click(on: Handle) -> Touch {
  match window::shows_an_agent(on) {
    true => Touch::Mouse,
    false => Touch::Click(on),
  }
}

fn window_at(point: POINT) -> Handle {
  // SAFETY: it only asks which window is there.
  unsafe { WindowFromPoint(point) }.into()
}

fn hears(mark: usize, touch: Touch) {
  EAR.with_borrow(|heard| {
    if let Some(heard) = heard {
      heard.hears(mark, touch);
    }
  });
}

#[cfg(test)]
mod tests {
  use std::ptr;

  use simpleharness_link::on_screen::WINDOW_PROPERTY;
  use windows::Win32::Foundation::HANDLE;
  use windows::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_VOLUME_UP};
  use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetPropW, WINDOW_EX_STYLE, WM_KEYUP, WS_POPUP,
  };
  use windows::core::{HSTRING, w};

  use std::sync::atomic::AtomicIsize;

  use super::super::*;
  use super::*;

  const LONG: Duration = Duration::from_secs(60);

  #[test]
  fn hands_leave_the_person_where_they_are_when_they_click_on_what_shows_an_agent() {
    let is_so = HANDLE(ptr::without_provenance_mut(1));
    // SAFETY: the window is never shown, and is gone at the end of the test.
    unsafe {
      let (class, no_style) = (w!("STATIC"), WINDOW_EX_STYLE(0));
      let made = CreateWindowExW(no_style, class, w!(""), WS_POPUP, 0, 0, 9, 9, None, None, None, None);
      let window = made.unwrap();
      let on = Handle::from(window);
      assert_eq!(touch_of_a_click(on), Touch::Click(on));
      SetPropW(window, &HSTRING::from(WINDOW_PROPERTY), Some(is_so)).unwrap();
      assert_eq!(touch_of_a_click(on), Touch::Mouse);
      DestroyWindow(window).unwrap();
    }
  }

  #[test]
  fn hands_know_the_keys_that_lead_to_another_window() {
    let front = Handle(7);
    let (none, ctrl, alt, alt_gr) = ((false, false), (true, false), (false, true), (true, true));
    for (key, (is_ctrl_held, is_alt_held), touch) in [
      (VK_A, none, Touch::Key(front)),
      (VK_A, ctrl, Touch::Command(front)),
      (VK_A, alt, Touch::Command(front)),
      (VK_A, alt_gr, Touch::Key(front)),
      (VK_RETURN, none, Touch::Command(front)),
      (VK_TAB, none, Touch::Key(front)),
      (VK_TAB, alt, Touch::Switch),
      (VK_ESCAPE, alt, Touch::Switch),
      (VK_ESCAPE, none, Touch::Esc(front)),
      (VK_LWIN, none, Touch::Switch),
      (VK_LSHIFT, none, Touch::Other),
      (VK_LCONTROL, ctrl, Touch::Other),
      (VK_VOLUME_UP, none, Touch::Other),
    ] {
      let is = touch_of(key, is_ctrl_held, is_alt_held, front);
      assert_eq!(is, touch, "{key:?} {is_ctrl_held} {is_alt_held}");
    }
  }

  #[test]
  fn hands_do_not_take_the_ctrl_that_windows_adds_to_alt_gr_for_the_person() {
    let pressed = |key: VIRTUAL_KEY, scan| KBDLLHOOKSTRUCT {
      vkCode: key.0.into(),
      scanCode: scan,
      ..Default::default()
    };
    assert!(is_made_up(&pressed(VK_LCONTROL, 0x21d)));
    assert!(!is_made_up(&pressed(VK_LCONTROL, 0x1d)));
    assert!(!is_made_up(&pressed(VK_A, 0x21e)));
  }

  #[test]
  fn hands_follow_caps_lock_by_the_keys_that_go_by() {
    let heard = Arc::new(Heard {
      stop: Stop::after(LONG),
      is_esc_for_us: AtomicBool::new(false),
      since: Mutex::new(Since::new(Instant::now())),
      in_front: || None,
    });
    EAR.set(Some(heard.clone()));
    let goes_by = |pressed: VIRTUAL_KEY, what: u32| {
      let about = KBDLLHOOKSTRUCT {
        vkCode: pressed.0.into(),
        ..Default::default()
      };
      // SAFETY: it is called as Windows does, and what it points to lives until it returns.
      unsafe {
        key(
          HC_ACTION as i32,
          WPARAM(what as usize),
          LPARAM(&raw const about as isize),
        )
      };
      heard.since().caps_lock.is_on
    };
    // It is held, and Windows says so again and again.
    let held = [WM_KEYDOWN, WM_KEYDOWN, WM_KEYUP];
    assert_eq!(held.map(|what| goes_by(VK_CAPITAL, what)), [true; 3]);
    assert!(goes_by(VK_LSHIFT, WM_KEYDOWN) && goes_by(VK_LSHIFT, WM_KEYUP));
    assert_eq!(held.map(|what| goes_by(VK_CAPITAL, what)), [false; 3]);

    heard.since().caps_lock.shift_ends_it = true;
    for _ in 0..2 {
      assert_eq!(held.map(|what| goes_by(VK_CAPITAL, what)), [true; 3]);
    }
    assert!(!goes_by(VK_LSHIFT, WM_KEYDOWN));
    EAR.set(None);
  }

  #[test]
  fn hands_stop_by_esc_also_while_they_hold_alt() {
    let goes_by = |pressed: VIRTUAL_KEY, what: u32, mark: usize| {
      let about = KBDLLHOOKSTRUCT {
        vkCode: pressed.0.into(),
        flags: LLKHF_ALTDOWN,
        dwExtraInfo: mark,
        ..Default::default()
      };
      // SAFETY: it is called as Windows does, and what it points to lives until it returns.
      unsafe {
        key(
          HC_ACTION as i32,
          WPARAM(what as usize),
          LPARAM(&raw const about as isize),
        )
      };
    };
    let (down, up, theirs) = (WM_SYSKEYDOWN, WM_KEYUP, 0);
    for alt in [VK_MENU, VK_LMENU, VK_RMENU] {
      for (before, is_stopped) in [
        (vec![(down, OURS)], true),
        (vec![(down, theirs), (down, OURS), (up, theirs)], true),
        (vec![(down, OURS), (down, theirs)], false),
        (vec![(down, theirs), (down, OURS), (up, OURS)], false),
        // It was down before anybody listened.
        (vec![], false),
      ] {
        let heard = Arc::new(Heard {
          stop: Stop::after(LONG),
          is_esc_for_us: AtomicBool::new(true),
          since: Mutex::new(Since::new(Instant::now())),
          in_front: || None,
        });
        EAR.set(Some(heard.clone()));
        for (what, mark) in &before {
          goes_by(alt, *what, *mark);
        }
        goes_by(VK_ESCAPE, down, theirs);
        EAR.set(None);
        let stopped = heard.stop.check() == Err(Trouble::Stopped(Why::Esc));
        assert_eq!(stopped, is_stopped, "{alt:?} {before:?}");
        assert_eq!(heard.since().touches.window_switch.is_some(), !is_stopped, "{before:?}");
      }
    }
  }

  #[test]
  fn hands_know_when_a_window_came_that_windows_tells_nothing_of() {
    static IN_FRONT: AtomicIsize = AtomicIsize::new(4);
    let heard = Arc::new(Heard {
      stop: Stop::after(LONG),
      is_esc_for_us: AtomicBool::new(false),
      since: Mutex::new(Since::new(Instant::now())),
      in_front: || Some(Handle(IN_FRONT.load(Ordering::Relaxed))),
    });
    let ((begun, begins), ear) = (mpsc::channel(), heard.clone());
    let listens = thread::spawn(move || {
      EAR.set(Some(ear));
      looks_until_told_to_end(&begun);
    });
    let thread = begins.recv().unwrap().unwrap();
    let person = Person {
      heard,
      hears_since: Instant::now(),
      ear: Some(Ear { thread, listens }),
    };
    let waits_for = |window: Handle| {
      let ends = Instant::now() + LONG;
      while !person.heard.since().fronts.iter().any(|came| came.window == window) {
        assert!(Instant::now() < ends, "nobody has looked");
        thread::sleep(Duration::from_millis(1));
      }
    };
    waits_for(Handle(4));
    person.heard.hears(0, Touch::Click(Handle(4)));
    let came_at = Instant::now();
    IN_FRONT.store(8, Ordering::Relaxed);
    waits_for(Handle(8));
    person.heard.hears(0, Touch::Key(Handle(8)));
    let fronts = person.fronts();
    let came = fronts.iter().find(|came| came.window == Handle(8)).unwrap();
    let late = came.when.saturating_duration_since(came_at);
    assert!(late < Duration::from_millis(100), "{late:?}");
    assert!(came.touches.click.is_some() && came.touches.key.is_none());
  }
}
