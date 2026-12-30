#[cfg_attr(windows, path = "ears/windows.rs")]
#[cfg_attr(target_os = "macos", path = "ears/mac.rs")]
mod system;

pub use system::*;
