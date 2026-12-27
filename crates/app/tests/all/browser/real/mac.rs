use std::path::Path;
use std::process::Command;

use lurq_browser::WebPage;

use simpleharness_ui::screen::first_thread;

pub const PYTHON: &str = "python3";
pub const WISH: &str = "This page wants to read what you have copied.";

/// No page here goes further than this computer: `.invalid` is no name of a site, and the system asks nobody for it.
pub fn stays_here() {
  first_thread::is_an_apps();
}

/// Of all pages of this program, for one test runs at a time.
pub fn processes_in(_folder: &Path) -> Vec<i32> {
  first_thread::processes_of_pages()
}

pub fn has_the_pages_fall(folder: &Path) {
  for process in processes_in(folder) {
    let ends = Command::new("kill").args(["-9", &process.to_string()]).status();
    assert!(ends.unwrap().success());
  }
}

pub fn crashes(_page: &WebPage) {
  has_the_pages_fall(Path::new(""));
}
