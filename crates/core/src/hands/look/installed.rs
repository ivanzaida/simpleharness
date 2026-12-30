use super::super::Program;

#[cfg_attr(windows, path = "installed/windows.rs")]
#[cfg_attr(target_os = "macos", path = "installed/mac.rs")]
mod system;

pub use system::*;

#[derive(Clone, Debug)]
pub struct Listed {
  pub name: String,
  /// `None` for what is no program: a web page, or a part of the management console.
  pub program: Option<Program>,
  /// It is more than the program alone. `cmd.exe` is listed several times, each time with other words behind it.
  pub has_arguments: bool,
}
