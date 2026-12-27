//! Not a port, which would be open to every account that is signed in on this computer.

#[cfg_attr(windows, path = "pipe/windows.rs")]
#[cfg_attr(target_os = "macos", path = "pipe/mac.rs")]
mod system;

pub use system::pipes;
