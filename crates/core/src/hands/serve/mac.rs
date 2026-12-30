use objc2_app_kit::NSApplication;

use crate::hands::act;
use crate::hands::mac::{ax, server};

pub fn prepare() -> Result<(), String> {
  server::begin();
  ax::wait_no_longer_than_usual();
  // Without it macOS finds no window under any point, and no click would be allowed.
  if !NSApplication::load() {
    return Err("macOS does not tell it which window lies under a point.".into());
  }
  // macOS ends a program that asks for this on any thread but the first.
  act::learn_the_keys();
  Ok(())
}
