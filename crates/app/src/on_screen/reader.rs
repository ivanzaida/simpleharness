#[cfg_attr(windows, path = "reader/windows.rs")]
#[cfg_attr(target_os = "macos", path = "reader/mac.rs")]
mod system;

#[cfg(target_os = "macos")]
pub use system::Timer;
pub use system::{Bell, Reader};

pub enum Comes {
  Words,
  Time(usize),
}

pub type Reads = fn(Comes);
