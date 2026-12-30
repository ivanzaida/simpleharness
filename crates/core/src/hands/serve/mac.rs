use crate::hands::act;
use crate::hands::mac::{ax, server};

pub fn prepare() -> Result<(), String> {
  server::begin();
  ax::wait_no_longer_than_usual();
  // macOS ends a program that asks for this on any thread but the first.
  act::learn_the_keys();
  Ok(())
}
