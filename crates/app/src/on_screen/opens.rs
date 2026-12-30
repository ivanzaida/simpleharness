#[cfg_attr(windows, path = "opens/windows.rs")]
#[cfg_attr(target_os = "macos", path = "opens/mac.rs")]
mod system;

pub use system::*;
