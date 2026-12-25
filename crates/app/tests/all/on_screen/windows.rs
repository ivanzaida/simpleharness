//! Windows of a test, which stand past every monitor, do not become active and have no place in the taskbar.

use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use simpleharness::on_screen::place::Area;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
  BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GWL_STYLE, GWLP_USERDATA,
  GetClientRect, GetPropW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
  HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
  SHOW_WINDOW_CMD, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
  SWP_NOZORDER, SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_LBUTTONDOWN,
  WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WindowFromPoint,
};
use windows_sys::core::BOOL;

const PATIENCE: Duration = Duration::from_secs(20);

/// Between the monitors and where the marks wait for their turn.
pub fn beside_the_monitors() -> (i32, i32) {
  in_real_pixels();
  // SAFETY: they only ask.
  unsafe {
    (
      GetSystemMetrics(SM_XVIRTUALSCREEN) - 9_000,
      GetSystemMetrics(SM_YVIRTUALSCREEN) - 6_000,
    )
  }
}

pub fn in_real_pixels() {
  // SAFETY: it only changes how Windows counts for this thread.
  unsafe {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
  }
}

pub fn hwnd(window: i64) -> HWND {
  window as isize as HWND
}

fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain([0]).collect()
}

type Job = Box<dyn FnOnce() + Send>;

pub struct Windows {
  jobs: Option<Sender<Job>>,
  thread: Option<JoinHandle<()>>,
  open: Mutex<Vec<i64>>,
}

impl Windows {
  pub fn new() -> Self {
    let (jobs, asked) = mpsc::channel::<Job>();
    let thread = thread::spawn(move || {
      in_real_pixels();
      loop {
        pump();
        match asked.recv_timeout(Duration::from_millis(1)) {
          Ok(job) => job(),
          Err(mpsc::RecvTimeoutError::Timeout) => {}
          Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
      }
    });
    Self {
      jobs: Some(jobs),
      thread: Some(thread),
      open: Mutex::default(),
    }
  }

  pub fn does<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> T {
    let (says, said) = mpsc::channel();
    let job = Box::new(move || {
      let _ = says.send(job());
    });
    self.jobs.as_ref().unwrap().send(job).unwrap();
    said.recv_timeout(PATIENCE).expect("the thread of the windows answers")
  }

  pub fn open(&self, place: Area) -> i64 {
    self.open_with(place, 0, 0)
  }

  pub fn open_with(&self, place: Area, extended: u32, owner: i64) -> i64 {
    let window = self.does(move || make(place, extended, owner));
    self.open.lock().unwrap().push(window);
    window
  }

  pub fn close(&self, window: i64) {
    self.open.lock().unwrap().retain(|open| *open != window);
    // SAFETY: the window is one of that thread.
    self.does(move || unsafe { DestroyWindow(hwnd(window)) });
  }
}

impl Drop for Windows {
  fn drop(&mut self) {
    for window in std::mem::take(&mut *self.open.lock().unwrap()) {
      // SAFETY: the window is one of that thread.
      self.does(move || unsafe { DestroyWindow(hwnd(window)) });
    }
    drop(self.jobs.take());
    let _ = self.thread.take().unwrap().join();
  }
}

pub fn pump() {
  // SAFETY: the message outlives the calls.
  unsafe {
    let mut message = MSG::default();
    while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
      DispatchMessageW(&message);
    }
  }
}

/// `extended` besides what each of them has.
fn make(place: Area, extended: u32, owner: i64) -> i64 {
  static REGISTERED: Once = Once::new();
  let class = wide("simpleharness.test");
  // SAFETY: the names end with a zero, and the function stays for as long as the program.
  unsafe {
    REGISTERED.call_once(|| {
      let about = WNDCLASSW {
        lpfnWndProc: Some(draws),
        lpszClassName: class.as_ptr(),
        ..Default::default()
      };
      RegisterClassW(&about);
    });
    let window = CreateWindowExW(
      WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | extended,
      class.as_ptr(),
      class.as_ptr(),
      WS_POPUP,
      place.left,
      place.top,
      place.width(),
      place.height(),
      hwnd(owner),
      null_mut(),
      null_mut(),
      null(),
    );
    assert!(!window.is_null());
    if extended & WS_EX_LAYERED != 0 {
      SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
    }
    ShowWindow(window, SW_SHOWNOACTIVATE);
    window as i64
  }
}

const GROUND: u32 = 0x00F0_E0D0;

pub fn paint(window: i64, [red, green, blue]: [u8; 3]) {
  let colour = u32::from_le_bytes([red, green, blue, 0]);
  // SAFETY: the window is one of the test.
  unsafe {
    SetWindowLongPtrW(hwnd(window), GWLP_USERDATA, colour as isize);
    InvalidateRect(hwnd(window), null(), 1);
  }
}

/// How often it was pressed.
pub fn presses(window: i64) -> usize {
  // SAFETY: the name ends with a zero.
  unsafe { GetPropW(hwnd(window), wide(PRESSES).as_ptr()) as usize }
}

const PRESSES: &str = "presses";

unsafe extern "system" fn draws(window: HWND, message: u32, with: WPARAM, and: LPARAM) -> LRESULT {
  if message == WM_LBUTTONDOWN {
    let count = std::ptr::without_provenance_mut(presses(window as i64) + 1);
    // SAFETY: the name ends with a zero.
    unsafe {
      SetPropW(window, wide(PRESSES).as_ptr(), count);
    }
  }
  // SAFETY: it is what Windows has given to us, and all that is taken is given back.
  unsafe {
    if message != WM_PAINT {
      return DefWindowProcW(window, message, with, and);
    }
    let (mut paint, mut all) = (PAINTSTRUCT::default(), RECT::default());
    let on = BeginPaint(window, &mut paint);
    GetClientRect(window, &mut all);
    let colour = match GetWindowLongPtrW(window, GWLP_USERDATA) as u32 {
      0 => GROUND,
      colour => colour,
    };
    let brush = CreateSolidBrush(colour);
    FillRect(on, &all, brush);
    DeleteObject(brush);
    EndPaint(window, &paint);
    0
  }
}

/// `None` if it is gone.
pub fn place(window: i64) -> Option<Area> {
  in_real_pixels();
  let mut rect = RECT::default();
  // SAFETY: `rect` outlives the call.
  (unsafe { GetWindowRect(hwnd(window), &mut rect) } != 0).then_some(Area {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
  })
}

pub fn move_to(window: i64, place: Area) {
  let flags = SWP_NOZORDER | SWP_NOACTIVATE;
  // SAFETY: the window is one of the test.
  unsafe {
    SetWindowPos(
      hwnd(window),
      null_mut(),
      place.left,
      place.top,
      place.width(),
      place.height(),
      flags,
    );
  }
}

/// Behind `HWND_TOP` stands what is in front of all others but those that always are.
pub fn put(window: i64, behind: HWND) {
  // SAFETY: the window is one of the test.
  unsafe {
    SetWindowPos(
      hwnd(window),
      behind,
      0,
      0,
      0,
      0,
      SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
  }
}

pub fn raise(window: i64) {
  put(window, HWND_TOP);
}

pub fn show(window: i64, how: SHOW_WINDOW_CMD) {
  // SAFETY: the window is one of the test.
  unsafe {
    ShowWindow(hwnd(window), how);
  }
}

/// `ShowWindow` would put one that it makes as large as a monitor onto a real one.
pub fn set_style(window: i64, style: u32, is_set: bool) {
  // SAFETY: the window is one of the test.
  unsafe {
    let now = GetWindowLongPtrW(hwnd(window), GWL_STYLE) as u32;
    let new = if is_set { now | style } else { now & !style };
    SetWindowLongPtrW(hwnd(window), GWL_STYLE, new as isize);
  }
}

pub fn window_at(x: i32, y: i32) -> i64 {
  in_real_pixels();
  // SAFETY: it only asks.
  unsafe { WindowFromPoint(POINT { x, y }) as i64 }
}

pub fn front_first() -> Vec<i64> {
  unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: this is the list below, which nobody else uses meanwhile.
    unsafe { &mut *(list as *mut Vec<i64>) }.push(window as i64);
    1
  }
  let mut windows: Vec<i64> = Vec::new();
  // SAFETY: the list outlives the call.
  unsafe {
    EnumWindows(Some(each), &raw mut windows as LPARAM);
  }
  windows
}

/// Of these alone, the front one first.
pub fn order_of(windows: &[i64]) -> Vec<i64> {
  let mut all = front_first();
  all.retain(|window| windows.contains(window));
  all
}

/// But for what nobody sees: Windows does not let ours come between a window and one of a program with more rights.
pub fn lies_right_above(above: i64, below: i64) -> bool {
  let mut all = front_first();
  // SAFETY: it only asks.
  all.retain(|window| [above, below].contains(window) || unsafe { IsWindowVisible(hwnd(*window)) } != 0);
  all.windows(2).any(|two| two == [above, below])
}

/// Before all of the person's that are not always in front, and without the focus.
pub fn show_in_front(window: i64) {
  put(window, HWND_TOPMOST);
  put(window, HWND_NOTOPMOST);
}

pub fn process(window: i64) -> u32 {
  let mut process = 0;
  // SAFETY: `process` outlives the call.
  unsafe { GetWindowThreadProcessId(hwnd(window), &mut process) };
  process
}

pub fn has_property(window: i64, name: &str) -> bool {
  // SAFETY: the name ends with a zero.
  !unsafe { GetPropW(hwnd(window), wide(name).as_ptr()) }.is_null()
}

pub fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
  let began = Instant::now();
  loop {
    if let Some(found) = found() {
      return found;
    }
    assert!(began.elapsed() < PATIENCE, "it takes too long until {what}");
    thread::sleep(Duration::from_millis(1));
  }
}
