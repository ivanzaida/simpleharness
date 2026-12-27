#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(target_os = "macos", path = "system/mac.rs")]
mod own;

pub use own::name;
