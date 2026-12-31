use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use simpleharness_core::hands::{Aim, Handle, Point};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
  BeginPaint, COLOR_WINDOW, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetSysColorBrush,
  InvalidateRect, PAINTSTRUCT, UpdateWindow,
};
use windows::Win32::UI::Accessibility::{IUIAutomationInvokePattern, UIA_InvokePatternId};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HANG: u32 = WM_APP;
const OPEN_A_MENU: u32 = WM_APP + 1;
const FOCUS: u32 = WM_APP + 2;
/// As Windows has it, blue comes first.
pub const RED: u32 = 0x0000_00ff;
pub const GREEN: u32 = 0x0000_ff00;
pub const BLUE: u32 = 0x00ff_0000;

unsafe extern "system" fn draws_its_left_half(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
  // SAFETY: Windows calls this with a window of ours.
  unsafe {
    match message {
      WM_PAINT => {
        let mut paint = PAINTSTRUCT::default();
        let canvas = BeginPaint(window, &mut paint);
        let mut place = RECT::default();
        GetClientRect(window, &mut place).unwrap();
        place.right /= 2;
        let colour = GetWindowLongPtrW(window, GWLP_USERDATA) as u32;
        if colour != 0 {
          let brush = CreateSolidBrush(COLORREF(colour));
          FillRect(canvas, &place, brush);
          let _ = DeleteObject(brush.into());
        }
        let _ = EndPaint(window, &paint);
        LRESULT(0)
      }
      HANG => {
        thread::sleep(Duration::from_secs(first.0 as u64));
        LRESULT(0)
      }
      FOCUS => {
        let _ = SetFocus(Some(HWND(first.0 as _)));
        LRESULT(0)
      }
      OPEN_A_MENU => {
        let menu = CreatePopupMenu().unwrap();
        for (id, text) in [(1, w!("Open")), (2, w!("Close"))] {
          AppendMenuW(menu, MF_STRING, id, text).unwrap();
        }
        let mut at = POINT { x: 20, y: 40 };
        let _ = ClientToScreen(window, &mut at);
        let _ = TrackPopupMenu(menu, TPM_LEFTALIGN, at.x, at.y, None, window, None);
        LRESULT(0)
      }
      _ => DefWindowProcW(window, message, first, second),
    }
  }
}

/// `build` runs on the thread on which its windows then live.
pub fn made<T: Send + 'static>(build: impl FnOnce() -> T + Send + 'static) -> T {
  let (tell, told) = mpsc::channel();
  thread::spawn(move || {
    tell.send(build()).unwrap();
    let mut message = MSG::default();
    // SAFETY: `message` outlives the calls.
    unsafe {
      while GetMessageW(&mut message, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
      }
    }
  });
  told.recv().unwrap()
}

/// Nothing of it can take the focus.
pub fn window(title: &str, at: Point, (width, height): (i32, i32), owner: Option<Handle>) -> Handle {
  let (style, more) = (
    WS_POPUP | WS_CAPTION | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
  );
  let (title, owner) = (HSTRING::from(title), owner.map(HWND::from));
  // SAFETY: all that is pointed to outlives the calls.
  unsafe {
    let class = WNDCLASSW {
      lpfnWndProc: Some(draws_its_left_half),
      lpszClassName: w!("simpleharness test"),
      hbrBackground: GetSysColorBrush(COLOR_WINDOW),
      ..Default::default()
    };
    // It fails if it is there already.
    RegisterClassW(&class);
    let name = class.lpszClassName;
    let window = CreateWindowExW(
      more, name, &title, style, at.x, at.y, width, height, owner, None, None, None,
    );
    let window = window.unwrap();
    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    window.into()
  }
}

pub fn popup(owner: Handle, at: Point) -> Handle {
  let popup = window("menu", at, (180, 120), Some(owner));
  // SAFETY: the popup belongs to this thread.
  unsafe {
    SetWindowLongPtrW(popup.into(), GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
  }
  popup
}

pub fn child(parent: Handle, class: &str, text: &str, style: i32, place: [i32; 4]) -> Handle {
  // Without this two that lie over each other are drawn in any order, and each picture can be another one.
  let style = WS_CLIPSIBLINGS | WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32);
  let (class, text) = (HSTRING::from(class), HSTRING::from(text));
  let [x, y, width, height] = place;
  let parent = Some(parent.into());
  // SAFETY: all that is pointed to outlives the call.
  let child = unsafe {
    CreateWindowExW(
      WINDOW_EX_STYLE(0),
      &class,
      &text,
      style,
      x,
      y,
      width,
      height,
      parent,
      None,
      None,
      None,
    )
  };
  child.unwrap().into()
}

pub fn send(window: Handle, message: u32, first: usize, second: isize) -> isize {
  // SAFETY: the window belongs to a thread of this process that answers, and what is pointed to is there until it has.
  unsafe { SendMessageW(window.into(), message, Some(WPARAM(first)), Some(LPARAM(second))).0 }
}

pub fn send_text(window: Handle, message: u32, first: usize, text: &str) {
  let text = HSTRING::from(text);
  assert!(send(window, message, first, text.as_ptr() as isize) >= 0);
}

fn post(window: Handle, message: u32, first: usize) {
  // SAFETY: only a number goes with it.
  unsafe { PostMessageW(Some(window.into()), message, WPARAM(first), LPARAM(0)).unwrap() };
}

static USUAL: AtomicIsize = AtomicIsize::new(0);
static TAKES: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn tells_its_text_slowly(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
  if message == WM_GETTEXT || message == WM_GETTEXTLENGTH {
    thread::sleep(Duration::from_millis(TAKES.load(Ordering::Relaxed)));
  }
  // SAFETY: the number is what Windows gave for this window before, and it calls this with a window of ours.
  unsafe {
    let usual = std::mem::transmute::<isize, WNDPROC>(USUAL.load(Ordering::Relaxed));
    CallWindowProcW(usual, window, message, first, second)
  }
}

pub fn tell_the_text_slowly(control: Handle, takes: Duration) {
  TAKES.store(takes.as_millis() as u64, Ordering::Relaxed);
  if USUAL.load(Ordering::Relaxed) == 0 {
    let own = tells_its_text_slowly as *const () as isize;
    // SAFETY: the window belongs to this process, and what was there before is still called.
    unsafe {
      USUAL.store(GetWindowLongPtrW(control.into(), GWLP_WNDPROC), Ordering::Relaxed);
      SetWindowLongPtrW(control.into(), GWLP_WNDPROC, own);
    }
  }
}

pub fn press(aim: &Aim) {
  // SAFETY: the element is of a window of the test.
  unsafe {
    let button = aim.element.as_ref().unwrap();
    let button: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
    button.Invoke().unwrap();
  }
}

pub fn add_in_front(parent: Handle, name: &str, place: [i32; 4]) {
  let name = name.to_owned();
  made(move || {
    let button = child(parent, "BUTTON", &name, 0, place);
    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: a window that is gone is an error like any other.
    unsafe { SetWindowPos(button.into(), Some(HWND_TOP), 0, 0, 0, 0, how) }.unwrap();
  });
}

pub fn move_to(control: Handle, x: i32, y: i32) {
  let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
  // SAFETY: a window that is gone is an error like any other.
  unsafe { SetWindowPos(control.into(), None, x, y, 0, 0, how) }.unwrap();
}

pub fn hang(window: Handle, seconds: usize) {
  post(window, HANG, seconds);
}

/// Only the thread of the window can give the focus to something in it.
pub fn focus(window: Handle, control: Handle) {
  send(window, FOCUS, control.0 as usize, 0);
}

pub fn open_a_menu(window: Handle) {
  post(window, OPEN_A_MENU, 0);
}

pub fn close(window: Handle) {
  send(window, WM_CLOSE, 0, 0);
}

pub fn ask_to_close(window: Handle) {
  post(window, WM_CLOSE, 0);
}

pub fn minimize(window: Handle) {
  // SAFETY: a window that is gone is an error like any other.
  let _ = unsafe { ShowWindow(window.into(), SW_SHOWMINNOACTIVE) };
}

pub fn keep_from_pictures(window: Handle) {
  // SAFETY: a window that is gone is an error like any other.
  unsafe { SetWindowDisplayAffinity(window.into(), WDA_MONITOR) }.unwrap();
}

pub fn colour(window: Handle, colour: u32) {
  // SAFETY: only a number is kept with the window.
  unsafe {
    SetWindowLongPtrW(window.into(), GWLP_USERDATA, colour as isize);
    let _ = InvalidateRect(Some(window.into()), None, false);
    let _ = UpdateWindow(window.into());
  }
}

#[derive(Clone, Copy)]
pub struct Ordinary {
  pub window: Handle,
  pub name: Handle,
  pub save: Handle,
  pub colours: Handle,
  pub rows: Handle,
}

pub fn ordinary(at: Point) -> Ordinary {
  made(move || {
    let window = window("a.txt", at, (700, 600), None);
    let add = |class, text, style, place| child(window, class, text, style, place);
    add("STATIC", "Name", 0, [10, 10, 100, 24]);
    let name = add("EDIT", "Ada", WS_BORDER.0 as i32, [120, 10, 200, 24]);
    add("STATIC", "Password", 0, [10, 40, 100, 24]);
    add("EDIT", "secret", ES_PASSWORD, [120, 40, 200, 24]);
    let save = add("BUTTON", "Save", 0, [10, 80, 100, 30]);
    add("BUTTON", "Remember", BS_AUTOCHECKBOX, [120, 80, 200, 30]);
    add("BUTTON", "Send", WS_DISABLED.0 as i32, [330, 80, 100, 30]);
    add("STATIC", "Colour", 0, [10, 120, 100, 24]);
    let colours = add("COMBOBOX", "", CBS_DROPDOWNLIST, [120, 120, 200, 200]);
    add("STATIC", "Rows", 0, [10, 170, 100, 24]);
    let rows = add("LISTBOX", "", (WS_VSCROLL.0 | WS_BORDER.0) as i32, [120, 170, 300, 120]);
    for text in ["Red", "Green", "Blue"] {
      send_text(colours, CB_ADDSTRING, 0, text);
    }
    send(colours, CB_SETCURSEL, 1, 0);
    for row in 1..=40 {
      send_text(rows, LB_ADDSTRING, 0, &format!("Row {row}"));
    }
    Ordinary {
      window,
      name,
      save,
      colours,
      rows,
    }
  })
}

pub struct Script {
  child: Child,
  pub window: Handle,
}

impl Drop for Script {
  fn drop(&mut self) {
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

pub fn script(script: &str) -> Script {
  let script = format!("$ProgressPreference = 'SilentlyContinue'\n{script}\n[void]$window.ShowDialog()");
  let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
  let mut child = Command::new("powershell.exe")
    .args(["-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand"])
    .arg(STANDARD.encode(bytes))
    // A folder in it that is not there keeps `Add-Type` from building anything.
    .env_remove("LIB")
    .creation_flags(CREATE_NO_WINDOW)
    // `Add-Type` fails if a folder in it cannot be there.
    .env_remove("LIB")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let mut said = BufReader::new(child.stdout.take().unwrap()).lines();
  let ready = said.find(|line| line.as_ref().is_ok_and(|line| line == "ready"));
  assert!(ready.is_some(), "the script has ended before its window was there");
  let window = window_of(child.id());
  Script { child, window }
}

fn window_of(process: u32) -> Handle {
  unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
    let mut process = 0;
    // SAFETY: this is the pair below, which nobody else uses meanwhile.
    unsafe {
      let found = &mut *(found.0 as *mut (u32, HWND));
      GetWindowThreadProcessId(window, Some(&mut process));
      let is_it = process == found.0 && IsWindowVisible(window).as_bool();
      let has_caption = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
      if is_it && has_caption {
        found.1 = window;
      }
      (!(is_it && has_caption)).into()
    }
  }
  let mut found = (process, HWND::default());
  // SAFETY: `found` outlives the call. It says that it has failed when it is ended early.
  let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
  assert!(!found.1.is_invalid(), "the script has no window");
  found.1.into()
}

pub const OF_WPF: &str = r#"
Add-Type -AssemblyName PresentationFramework
$window = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="People" ShowActivated="False"
        ShowInTaskbar="False" WindowStartupLocation="Manual" Left="50" Top="50" Width="500" Height="400">
  <StackPanel>
    <Label Content="Name" Target="{Binding ElementName=name}"/>
    <TextBox Name="name" Text="Ada"/>
    <PasswordBox Name="word" Password="secret"/>
    <Button><TextBlock Text="Save"/></Button>
    <CheckBox Content="Remember" IsChecked="True"/>
    <ListBox Name="rows" Height="120"/>
    <Slider Minimum="0" Maximum="10" Value="4"/>
    <Expander Header="More"><TextBlock Text="deep"/></Expander>
  </StackPanel>
</Window>
'@)
$rows = $window.FindName('rows')
1..500 | ForEach-Object { [void]$rows.Items.Add("Row $_") }
$window.Add_ContentRendered({ [Console]::Out.WriteLine('ready') })
"#;

pub const OF_WPF_WITH_A_LAYER: &str = r#"
Add-Type -AssemblyName PresentationFramework
$window = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="Layers" ShowActivated="False"
        ShowInTaskbar="False" WindowStartupLocation="Manual" Left="50" Top="50" Width="500" Height="400">
  <StackPanel>
    <Button Name="show" Height="30">Show</Button>
    <Grid Height="200">
      <Button>Next</Button>
      <Button Name="layer" Visibility="Hidden">Delete</Button>
    </Grid>
  </StackPanel>
</Window>
'@)
$layer = $window.FindName('layer')
$window.FindName('show').Add_Click({ $layer.Visibility = 'Visible' })
$window.Add_ContentRendered({ [Console]::Out.WriteLine('ready') })
"#;

pub const OF_FORMS: &str = r#"
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::EnableVisualStyles()
Add-Type -ReferencedAssemblies System.Windows.Forms 'public class Quiet : System.Windows.Forms.Form {
  protected override bool ShowWithoutActivation { get { return true; } }
}'
$window = New-Object Quiet
$window.Text = 'People'; $window.ShowInTaskbar = $false; $window.StartPosition = 'Manual'
$window.Left = 50; $window.Top = 50; $window.Width = 700; $window.Height = 500
$menu = New-Object Windows.Forms.MenuStrip
$file = $menu.Items.Add('&File')
[void]$file.DropDownItems.Add('&Open...'); [void]$file.DropDownItems.Add('-'); [void]$file.DropDownItems.Add('E&xit')
$file.DropDown.MinimumSize = New-Object Drawing.Size(180, 90)
$window.MainMenuStrip = $menu
$window.Controls.Add($menu)
$name = New-Object Windows.Forms.TextBox; $name.Name = 'name'; $name.Left = 250; $name.Top = 40; $name.Text = 'Ada'
$word = New-Object Windows.Forms.TextBox; $word.Left = 250; $word.Top = 70; $word.Text = 'secret'; $word.UseSystemPasswordChar = $true
$window.Controls.Add($name); $window.Controls.Add($word)
$table = New-Object Windows.Forms.DataGridView
$table.Top = 190; $table.Width = 500; $table.Height = 200; $table.ColumnCount = 2
1..12 | ForEach-Object { [void]$table.Rows.Add("Person $_", $_) }
$window.Controls.Add($table)
$sort = New-Object Windows.Forms.Button; $sort.Text = 'Sort'; $sort.Top = 120
$sort.Add_Click({ $table.Sort($table.Columns[0], 'Descending') })
$window.Controls.Add($sort)
$file.DropDown.Add_Opened({
  [void]$window.BeginInvoke([Action]{
    $file.DropDown.Refresh()
    foreach ($item in $file.DropDownItems) {
      $bounds = $item.AccessibilityObject.Bounds
      if (!$item.Visible -or $bounds.IsEmpty -or !$file.DropDown.Bounds.Contains($bounds)) {
        [Console]::Error.WriteLine("$item at $bounds is outside the menu $($file.DropDown.Bounds)")
        $window.Close()
        return
      }
    }
    [Console]::Out.WriteLine('ready')
  })
})
$window.Add_Shown({
  $file.DropDown.DropShadowEnabled = $false
  $file.ShowDropDown()
})
"#;
