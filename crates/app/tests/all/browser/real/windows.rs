use std::env;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use lurq_browser::WebPage;
use simpleharness::web::Page;
use tokio::runtime::Runtime;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
  EnumThreadWindows, IsIconic, IsWindowVisible, SW_SHOWMINNOACTIVE, ShowWindow,
};
use windows::core::BOOL;

use super::still::Still;

pub const PYTHON: &str = "python";
pub const WISH: &str = "This page wants to know where you are.";

pub fn stays_here() {
  // SAFETY: Windows keeps the variables itself, and has a lock for them.
  unsafe {
    env::set_var(
      "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
      "--host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost\"",
    );
  }
}

/// Each with its number before its command line.
pub fn processes_in(folder: &Path) -> Vec<String> {
  let asks = "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | \
    ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }";
  let said = Command::new("powershell")
    .args(["-NoProfile", "-NonInteractive", "-Command", asks])
    .output()
    .unwrap();
  let folder = folder.file_name().unwrap().to_str().unwrap().to_owned();
  let said = String::from_utf8_lossy(&said.stdout);
  let own = said.lines().filter(|line| line.contains(&folder));
  own.map(str::to_owned).collect()
}

pub fn has_the_pages_fall(folder: &Path) {
  falls(folder, |_, command| command.contains("--type=renderer"));
}

pub const WAYS_TO_BE_MADE_ANEW: [&str; 2] = ["the browser has fallen", "the page did not come back where it was"];

/// Gives what holds once the page is in another view.
pub fn has_to_be_made_anew(
  way: &str,
  folder: &Path,
  page: &Arc<dyn Page>,
  runtime: &Runtime,
) -> impl Fn(&dyn Page) -> bool + use<> {
  if way == WAYS_TO_BE_MADE_ANEW[0] {
    falls(folder, |_, command| !command.contains("--type="));
  } else {
    let still = Still::next_of(folder);
    let has_come = || {
      let answers = async { tokio::time::timeout(Duration::from_secs(2), page.is_used_by_keys()).await };
      runtime.block_on(answers).is_ok()
    };
    let mut tries = 0;
    while has_come() {
      tries += 1;
      assert!(tries < 8, "it came back each time");
      falls(folder, |number, command| {
        command.contains("--type=renderer") && !still.is(number)
      });
    }
  }
  // What was before is known only to the view that is gone.
  |page| !page.can_go_back().get_untracked()
}

fn falls(folder: &Path, which: impl Fn(u32, &str) -> bool) {
  for process in processes_in(folder) {
    let (number, command) = process.split_once(' ').unwrap();
    if which(number.parse().unwrap(), command) {
      let ends = Command::new("taskkill").args(["/F", "/PID", number]).output();
      assert!(ends.is_ok());
    }
  }
}

pub fn crashes(page: &WebPage) {
  drop(page.cdp("Page.crash", serde_json::json!({})));
}

/// That of the screen, which its test has made on its own thread. Others there, such as that of the browser, are hidden.
fn the_window() -> HWND {
  unsafe extern "system" fn finds(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: it is called only below, with a list that outlives the call.
    unsafe {
      if IsWindowVisible(window).as_bool() {
        (*(found.0 as *mut Vec<HWND>)).push(window);
      }
    }
    true.into()
  }
  let mut found: Vec<HWND> = Vec::new();
  // SAFETY: the list is there until the call is over.
  let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(finds), LPARAM(&raw mut found as isize)) };
  let [window] = found[..] else {
    panic!("{found:?}");
  };
  window
}

pub fn minimizes_the_window() {
  // SAFETY: the window is there for as long as its screen.
  let _ = unsafe { ShowWindow(the_window(), SW_SHOWMINNOACTIVE) };
  assert!(is_the_window_minimized());
}

pub fn is_the_window_minimized() -> bool {
  // SAFETY: as above.
  unsafe { IsIconic(the_window()) }.as_bool()
}
