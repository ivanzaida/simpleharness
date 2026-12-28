#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
  simpleharness_core::tools::read_file::pdf::serve();
}
