#[cfg_attr(windows, path = "order/windows.rs")]
#[cfg_attr(target_os = "macos", path = "order/mac.rs")]
mod system;

pub use system::*;
