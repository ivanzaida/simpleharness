#[cfg(windows)]
fn main() {
  simpleharness_core::hands::serve()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
  eprintln!("Only on Windows can simpleharness use other programs yet.");
  std::process::ExitCode::FAILURE
}
