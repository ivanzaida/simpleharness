use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use lurq_browser::WebPage;
use simpleharness::web::Page;
use simpleharness_ui::screen::first_thread;
use tokio::runtime::Runtime;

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
  signals("-KILL", &processes_in(folder));
}

fn signals(what: &str, processes: &[i32]) {
  for process in processes {
    let ends = Command::new("kill").args([what, &process.to_string()]).status();
    assert!(ends.unwrap().success());
  }
}

pub const WAYS_TO_BE_MADE_ANEW: [&str; 2] = ["the page has fallen", "the page stood still and got another view"];

/// Gives what holds once the page is there again.
pub fn has_to_be_made_anew(
  way: &str,
  folder: &Path,
  page: &Arc<dyn Page>,
  _runtime: &Runtime,
) -> impl Fn(&dyn Page) -> bool + use<> {
  let before = processes_in(folder);
  match way == WAYS_TO_BE_MADE_ANEW[0] {
    true => signals("-KILL", &before),
    false => {
      signals("-STOP", &before);
      page.load_again();
    }
  }
  let folder = folder.to_owned();
  move |page| {
    let (old, new): (Vec<_>, Vec<_>) = processes_in(&folder)
      .into_iter()
      .partition(|process| before.contains(process));
    let is_there = !new.is_empty() && !page.loads().get_untracked();
    if is_there {
      signals("-KILL", &old);
    }
    is_there
  }
}

pub fn crashes(_page: &WebPage) {
  has_the_pages_fall(Path::new(""));
}
