use std::collections::HashMap;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{mem, ptr};

use simpleharness_core::hands::{Aim, Area, Handle, Point};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement};
use windows::Win32::UI::Controls::{ICC_DATE_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx};
use windows::Win32::UI::HiDpi::{
  DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
  CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_WNDPROC, GetClassInfoW,
  GetMessageW, GetWindowLongPtrW, GetWindowRect, HMENU, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
  SW_SHOWNOACTIVATE, SendMessageW, SetWindowLongPtrW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
  WM_APP, WM_CHAR, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WNDCLASSW, WNDPROC, WS_CHILD,
  WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, Interface, PCWSTR, w};

/// Outside of every screen. A program of WinForms asks Windows which window stands where it was clicked, so no two may be in
/// the same place, also not of tests in another checkout. Not further, for at twice the scale this has to fit into 16 bits.
pub struct Place {
  pub x: i32,
  _taken: OwnedHandle,
}

impl Place {
  pub fn free() -> Self {
    let ends = Instant::now() + Duration::from_secs(60);
    loop {
      let free = (0..14).find_map(|place| {
        Some(Self {
          x: -5_000 - 700 * place,
          _taken: take_if_free(place)?,
        })
      });
      if let Some(free) = free {
        return free;
      }
      assert!(Instant::now() < ends, "all places are taken");
      thread::yield_now();
    }
  }
}

/// Windows gives it back when the program ends, however it does.
fn take_if_free(place: i32) -> Option<OwnedHandle> {
  let name = HSTRING::from(format!("simpleharness-test-place-{place}"));
  // SAFETY: the name lives until it returns, and what it gives is ours alone.
  unsafe {
    let taken = CreateMutexW(None, false, &name);
    let is_new = GetLastError() != ERROR_ALREADY_EXISTS;
    let taken = OwnedHandle::from_raw_handle(taken.ok()?.0);
    is_new.then_some(taken)
  }
}

const HIDDEN: (i32, i32) = (-9_000, -4_000);
const CLOSES: u32 = WM_APP;
const HANGS: u32 = WM_APP + 1;
const HOLDS: u32 = WM_APP + 2;
pub const COUNTS_INPUT: u32 = WM_APP + 3;

/// It does all that a field of Windows does, but by its name nobody knows that it takes messages.
pub const FIELD: PCWSTR = w!("SimpleharnessTestField");

pub struct Child {
  pub name: &'static str,
  pub class: PCWSTR,
  pub style: u32,
  pub at: (i32, i32, i32, i32),
}

pub struct Own {
  pub handle: Handle,
  children: HashMap<&'static str, Handle>,
  runs: Option<JoinHandle<()>>,
}

impl Own {
  pub fn new(children: Vec<Child>) -> Self {
    Self::that_counts(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, children)
  }

  /// The person works on this computer meanwhile, so it is where nobody sees it and never becomes active.
  pub fn that_counts(how: DPI_AWARENESS_CONTEXT, children: Vec<Child>) -> Self {
    Self::make(how, HIDDEN, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, None, children)
  }

  /// Windows closes it together with its owner.
  pub fn owned_by(owner: Handle, children: Vec<Child>) -> Self {
    let how = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    Self::make(how, HIDDEN, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, Some(owner), children)
  }

  /// Only for a test that the person has agreed to.
  pub fn shown(children: Vec<Child>) -> Self {
    Self::shown_at((200, 200), children)
  }

  pub fn shown_at(at: (i32, i32), children: Vec<Child>) -> Self {
    let how = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    Self::make(how, at, WS_EX_TOOLWINDOW, None, children)
  }

  pub fn dialog_shown_at(at: (i32, i32), owner: Handle, children: Vec<Child>) -> Self {
    let how = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    Self::make(how, at, WS_EX_TOOLWINDOW, Some(owner), children)
  }

  fn make(
    how: DPI_AWARENESS_CONTEXT,
    at: (i32, i32),
    extra: WINDOW_EX_STYLE,
    owner: Option<Handle>,
    children: Vec<Child>,
  ) -> Self {
    let (made, comes) = mpsc::channel();
    let (how, children) = (how.0 as isize, Children(children));
    let runs = thread::spawn(move || run(DPI_AWARENESS_CONTEXT(how as _), at, extra, owner, children, &made));
    let (handle, children) = comes.recv_timeout(Duration::from_secs(20)).unwrap();
    Self {
      handle,
      children,
      runs: Some(runs),
    }
  }

  pub fn child(&self, name: &str) -> Handle {
    self.children[name]
  }

  pub fn hangs(&self) {
    post(self.handle, HANGS);
  }

  pub fn holds_up(&self) {
    post(self.handle, HOLDS);
  }
}

impl Drop for Own {
  fn drop(&mut self) {
    post(self.handle, CLOSES);
    let _ = self.runs.take().unwrap().join();
  }
}

struct Children(Vec<Child>);

/// SAFETY: the names of the classes are constants.
unsafe impl Send for Children {}

fn run(
  how: DPI_AWARENESS_CONTEXT,
  at: (i32, i32),
  extra: WINDOW_EX_STYLE,
  owner: Option<Handle>,
  children: Children,
  made: &mpsc::Sender<(Handle, HashMap<&'static str, Handle>)>,
) {
  // SAFETY: the windows live on this thread until it ends, and the texts are constants.
  unsafe {
    SetThreadDpiAwarenessContext(how);
    LoadLibraryW(w!("msftedit.dll")).unwrap();
    LoadLibraryW(w!("riched20.dll")).unwrap();
    let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
      dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
      dwICC: ICC_WIN95_CLASSES | ICC_DATE_CLASSES,
    });
    for (name, does) in [
      (w!("SimpleharnessTest"), around as _),
      (w!("SimpleharnessTestDraws"), draws as _),
    ] {
      let class = WNDCLASSW {
        lpfnWndProc: Some(does),
        lpszClassName: name,
        ..Default::default()
      };
      // The second test finds it there already.
      RegisterClassW(&class);
    }
    let mut field = WNDCLASSW::default();
    GetClassInfoW(None, w!("EDIT"), &mut field).unwrap();
    field.lpszClassName = FIELD;
    RegisterClassW(&field);
    let window = |class, extra, style, (x, y, width, height), above, number| {
      let made = CreateWindowExW(
        extra,
        class,
        w!(""),
        WINDOW_STYLE(style),
        x,
        y,
        width,
        height,
        above,
        Some(HMENU(ptr::without_provenance_mut(number))),
        None,
        None,
      );
      made.unwrap()
    };
    let top = CreateWindowExW(
      extra,
      w!("SimpleharnessTest"),
      w!("own"),
      WS_POPUP,
      at.0,
      at.1,
      700,
      700,
      owner.map(HWND::from),
      None,
      None,
      None,
    );
    let top = top.unwrap();
    let mut handles = HashMap::new();
    for (child, number) in children.0.iter().zip(1..) {
      let style = child.style | WS_CHILD.0 | WS_VISIBLE.0;
      let handle = window(child.class, WINDOW_EX_STYLE(0), style, child.at, Some(top), number);
      handles.insert(child.name, handle.into());
    }
    let _ = ShowWindow(top, SW_SHOWNOACTIVATE);
    made.send((top.into(), handles)).unwrap();
    let mut message = MSG::default();
    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
      let _ = TranslateMessage(&message);
      DispatchMessageW(&message);
    }
  }
}

unsafe extern "system" fn around(window: HWND, message: u32, what: WPARAM, about: LPARAM) -> LRESULT {
  // SAFETY: Windows calls it on the thread of the window.
  unsafe {
    match message {
      CLOSES => drop(DestroyWindow(window)),
      HANGS => thread::sleep(Duration::from_secs(12)),
      HOLDS => thread::sleep(Duration::from_secs(1)),
      WM_DESTROY => PostQuitMessage(0),
      _ => return DefWindowProcW(window, message, what, about),
    }
    LRESULT(0)
  }
}

unsafe extern "system" fn draws(window: HWND, message: u32, what: WPARAM, about: LPARAM) -> LRESULT {
  use windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA;
  // SAFETY: Windows calls it on the thread of the window, and the number is only ours.
  unsafe {
    let counted = GetWindowLongPtrW(window, GWLP_USERDATA);
    match message {
      COUNTS_INPUT => return LRESULT(counted),
      WM_LBUTTONDOWN | WM_CHAR | WM_KEYDOWN | WM_MOUSEWHEEL => {
        SetWindowLongPtrW(window, GWLP_USERDATA, counted + 1);
      }
      _ => return DefWindowProcW(window, message, what, about),
    }
    LRESULT(0)
  }
}

fn post(window: Handle, message: u32) {
  post_with(window, message, 0);
}

pub fn post_with(window: Handle, message: u32, what: usize) {
  // SAFETY: it says nothing but two numbers.
  let _ = unsafe { PostMessageW(Some(window.into()), message, WPARAM(what), LPARAM(0)) };
}

pub fn ask(window: Handle, message: u32, what: usize, about: isize) -> isize {
  // SAFETY: the window is of this test, and whoever points to something keeps it until this returns.
  unsafe { SendMessageW(window.into(), message, Some(WPARAM(what)), Some(LPARAM(about))) }.0
}

pub fn ask_with(window: Handle, message: u32, what: usize, text: &str) -> isize {
  let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
  ask(window, message, what, text.as_ptr() as isize)
}

type Hears = Arc<dyn Fn(u32, usize) + Send + Sync>;

static HEARS: Mutex<Vec<(Handle, WNDPROC, Hears)>> = Mutex::new(Vec::new());

pub fn when_told(window: Handle, happens: impl Fn(u32, usize) + Send + Sync + 'static) {
  let mut all = HEARS.lock().unwrap();
  // SAFETY: the window belongs to this process, and what was there before is still called.
  unsafe {
    let usual = GetWindowLongPtrW(window.into(), GWLP_WNDPROC);
    all.push((window, mem::transmute::<isize, WNDPROC>(usual), Arc::new(happens)));
    SetWindowLongPtrW(window.into(), GWLP_WNDPROC, hears as *const () as isize);
  }
}

unsafe extern "system" fn hears(window: HWND, message: u32, what: WPARAM, about: LPARAM) -> LRESULT {
  let is_its = |(own, ..): &&(Handle, WNDPROC, Hears)| *own == Handle::from(window);
  let (_, usual, happens) = HEARS.lock().unwrap().iter().rfind(is_its).cloned().unwrap();
  happens(message, what.0);
  // SAFETY: it is what Windows gave for this window before, and it calls this with a window of ours.
  unsafe { CallWindowProcW(usual, window, message, what, about) }
}

pub fn text(window: Handle) -> String {
  use windows::Win32::UI::WindowsAndMessaging::WM_GETTEXT;
  let mut text = [0_u16; 4096];
  let length = ask(window, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
  String::from_utf16_lossy(&text[..length as usize])
}

pub fn place(window: Handle) -> Area {
  let mut place = RECT::default();
  // SAFETY: `place` lives until it returns.
  unsafe { GetWindowRect(window.into(), &mut place) }.unwrap();
  Area {
    x: place.left,
    y: place.top,
    width: place.right - place.left,
    height: place.bottom - place.top,
  }
}

pub fn has_to_draw(window: Handle) {
  use windows::Win32::Graphics::Gdi::InvalidateRect;
  // SAFETY: the window is of this test.
  unsafe { InvalidateRect(Some(window.into()), None, false) }.unwrap();
}

pub fn draws_at_once(window: Handle) {
  use windows::Win32::Graphics::Gdi::UpdateWindow;
  // SAFETY: the window is of this test.
  let _ = unsafe { UpdateWindow(window.into()) };
}

pub fn moves(window: Handle) {
  use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};
  let place = place(window);
  let how = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
  // SAFETY: the window is of this test.
  unsafe { SetWindowPos(window.into(), None, place.x - 50, place.y, 0, 0, how) }.unwrap();
}

pub fn comes_before_all(window: Handle) {
  use windows::Win32::UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos};
  let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
  // SAFETY: the window is of this test.
  unsafe { SetWindowPos(window.into(), Some(HWND_TOPMOST), 0, 0, 0, 0, how) }.unwrap();
}

pub fn hides(window: Handle) {
  use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
  // SAFETY: the window is of this test.
  let _ = unsafe { ShowWindow(window.into(), SW_HIDE) };
}

pub fn disables(window: Handle) {
  make_enabled(window, false);
}

pub fn enables(window: Handle) {
  make_enabled(window, true);
}

fn make_enabled(window: Handle, is_so: bool) {
  use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
  // SAFETY: the window is of this test.
  let _ = unsafe { EnableWindow(window.into(), is_so) };
}

pub fn middle(window: Handle) -> Point {
  let place = place(window);
  Point {
    x: place.x + place.width / 2,
    y: place.y + place.height / 2,
  }
}

struct Kept(#[expect(dead_code, reason = "it only has to be there")] IUIAutomation);

/// SAFETY: nobody calls it.
unsafe impl Send for Kept {}
/// SAFETY: as above.
unsafe impl Sync for Kept {}

unsafe extern "C" {
  fn atexit(does: extern "C" fn()) -> i32;
}

/// An ordinary end stops all other threads wherever they are and then has UI Automation clean up. Now and then that never
/// ends, and such a program cannot be killed. Only the end without a failed test comes by here, so 0 is right.
extern "C" fn end_at_once() {
  // SAFETY: it is this very program, and all that was said is written by now.
  let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}

/// Windows fails if several threads begin with it at once. The hands have one.
static FIRST: LazyLock<Kept> = LazyLock::new(|| {
  // SAFETY: the function is there until the program ends.
  assert_eq!(unsafe { atexit(end_at_once) }, 0);
  let first = make_automation();
  // SAFETY: only calls of COM.
  unsafe { first.CreateCacheRequest() }.unwrap();
  Kept(first)
});

pub fn automation() -> IUIAutomation {
  LazyLock::force(&FIRST);
  make_automation()
}

fn make_automation() -> IUIAutomation {
  // SAFETY: only calls of COM, in the apartment for many threads. Without the second line it would give the windows that
  // it looks into the focus, which is the person's.
  unsafe {
    CoIncrementMTAUsage().unwrap();
    let all: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
    all.cast::<IUIAutomation2>().unwrap().SetAutoSetFocus(false).unwrap();
    all
  }
}

pub fn element(window: Handle) -> IUIAutomationElement {
  // SAFETY: only calls of COM.
  unsafe { automation().ElementFromHandle(window.into()) }.unwrap()
}

pub fn aim(window: Handle, element: Option<IUIAutomationElement>, point: Point) -> Aim {
  Aim {
    element,
    control: None,
    which: None,
    handle: window,
    point,
    is_in_sight: true,
    gets_its_click: None,
  }
}

pub fn insert_row(rows: Handle, name: &str) {
  use windows::Win32::UI::Controls::{
    LVCF_TEXT, LVCF_WIDTH, LVCOLUMNW, LVIF_TEXT, LVITEMW, LVM_INSERTCOLUMNW, LVM_INSERTITEMW,
  };
  let mut name: Vec<u16> = name.encode_utf16().chain([0]).collect();
  let text = windows::core::PWSTR(name.as_mut_ptr());
  let column = LVCOLUMNW {
    mask: LVCF_TEXT | LVCF_WIDTH,
    cx: 150,
    pszText: text,
    ..Default::default()
  };
  ask(rows, LVM_INSERTCOLUMNW, 0, &raw const column as isize);
  let row = LVITEMW {
    mask: LVIF_TEXT,
    iItem: i32::MAX,
    pszText: text,
    ..Default::default()
  };
  ask(rows, LVM_INSERTITEMW, 0, &raw const row as isize);
}

pub fn insert_branch(tree: Handle, name: &str) {
  use windows::Win32::UI::Controls::{TVIF_TEXT, TVINSERTSTRUCTW, TVINSERTSTRUCTW_0, TVITEMEXW, TVM_INSERTITEMW};
  let mut name: Vec<u16> = name.encode_utf16().chain([0]).collect();
  let branch = TVINSERTSTRUCTW {
    Anonymous: TVINSERTSTRUCTW_0 {
      itemex: TVITEMEXW {
        mask: TVIF_TEXT,
        pszText: windows::core::PWSTR(name.as_mut_ptr()),
        ..Default::default()
      },
    },
    ..Default::default()
  };
  ask(tree, TVM_INSERTITEMW, 0, &raw const branch as isize);
}

pub fn insert_tab(tabs: Handle, at: usize, name: &str) {
  use windows::Win32::UI::Controls::{TCIF_TEXT, TCITEMW, TCM_INSERTITEMW};
  let mut name: Vec<u16> = name.encode_utf16().chain([0]).collect();
  let tab = TCITEMW {
    mask: TCIF_TEXT,
    pszText: windows::core::PWSTR(name.as_mut_ptr()),
    ..Default::default()
  };
  ask(tabs, TCM_INSERTITEMW, at, &raw const tab as isize);
}

pub fn dropped(combo: Handle) -> Handle {
  use windows::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo};
  let mut about = COMBOBOXINFO {
    cbSize: size_of::<COMBOBOXINFO>() as u32,
    ..Default::default()
  };
  // SAFETY: `about` says how large it is.
  unsafe { GetComboBoxInfo(combo.into(), &mut about) }.unwrap();
  about.hwndList.into()
}

/// By nothing but their class, for the rest is the person's.
pub fn of_apps() -> Vec<Handle> {
  use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible};
  let mut found = Vec::new();
  for class in [w!("ApplicationFrameWindow"), w!("WinUIDesktopWin32WindowClass")] {
    let mut last = None;
    // SAFETY: the texts are constants, and a window that has gone meanwhile only ends the search.
    while let Ok(next) = unsafe { FindWindowExW(None, last, class, None) } {
      last = Some(next);
      // SAFETY: it only asks.
      if unsafe { IsWindowVisible(next) }.as_bool() {
        found.push(next.into());
      }
    }
  }
  found
}

pub fn desktop() -> Handle {
  use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
  // SAFETY: it only asks.
  unsafe { GetShellWindow() }.into()
}

pub fn taskbar() -> Handle {
  use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
  // SAFETY: the text is a constant.
  unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap().into()
}

pub fn titled(title: &str) -> Option<Handle> {
  use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
  // SAFETY: the text lives until it returns.
  let found = unsafe { FindWindowW(None, &HSTRING::from(title)) };
  found.ok().map(Handle::from)
}

pub struct Ends(pub Handle);

impl Drop for Ends {
  fn drop(&mut self) {
    use windows::Win32::UI::WindowsAndMessaging::WM_CLOSE;
    post(self.0, WM_CLOSE);
  }
}

pub fn program_of_the_parent(window: Handle) -> String {
  use windows::Win32::Foundation::CloseHandle;
  use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
  };
  use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
  let mut all = HashMap::new();
  let mut process = 0;
  let mut entry = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  // SAFETY: `entry` says how large it is, and the list is closed at the end.
  unsafe {
    GetWindowThreadProcessId(window.into(), Some(&mut process));
    let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
    let mut next = Process32FirstW(list, &mut entry);
    while next.is_ok() {
      let name = entry.szExeFile.split(|unit| *unit == 0).next().unwrap();
      all.insert(
        entry.th32ProcessID,
        (entry.th32ParentProcessID, String::from_utf16_lossy(name)),
      );
      next = Process32NextW(list, &mut entry);
    }
    let _ = CloseHandle(list);
  }
  all[&all[&process].0].1.to_lowercase()
}
