#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
  simpleharness_core::hands::serve()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
  eprintln!("Only on Windows can simpleharness use other programs yet.");
  std::process::ExitCode::FAILURE
}
