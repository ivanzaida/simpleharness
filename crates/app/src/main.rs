#![windows_subsystem = "windows"]

use std::env;
use std::process::ExitCode;

use simpleharness::{on_screen, start};
use simpleharness_link::on_screen::ARGUMENT;

fn main() -> ExitCode {
  match env::args_os().nth(1).is_some_and(|argument| argument == ARGUMENT) {
    true => on_screen::run(),
    false => start::window(),
  }
}
