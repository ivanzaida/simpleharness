use std::env;
use std::path::Path;
use std::process::Command;

use lurq_browser::WebPage;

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

pub fn falls(folder: &Path, which: impl Fn(u32, &str) -> bool) {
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
