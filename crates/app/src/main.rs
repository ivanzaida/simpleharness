#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

use simpleharness::{on_screen, start};
use simpleharness_link::on_screen::ARGUMENT;

fn main() -> ExitCode {
  if std::env::args_os().nth(1).is_some_and(|argument| argument == ARGUMENT) {
    return on_screen::run();
  }
  start::window()
}
