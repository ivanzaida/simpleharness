//! PDFs as text, read by a program of their own, `simpleharness-pdf`.
//!
//! What reads them, `pdf-extract` with `lopdf`, trusts the file. One whose drawing contains itself ends the whole
//! process: its stack overflows, and no `catch_unwind` holds that. Another keeps it busy for days, and a small one can
//! unpack to more than there is memory. A program of its own can be ended, and takes nobody with it.

use std::env;
use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::parts::{Naming, Pages, Part, Parts};
use crate::process::{Launch, Running};
use crate::tools::tool::Answer;

mod program;

pub use program::serve;

const NAMING: Naming = Naming {
  one: "page",
  many: "pages",
  rest: "The tools cannot show the rest of it.",
};
/// A PDF of a few hundred pages takes one or two seconds.
const LONGEST: Duration = Duration::from_secs(30);

/// What the program says, one line of JSON each: the number of pages, then page by page from the first that is wanted.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Said {
  /// Continues "`a.pdf` cannot be read: ".
  Refused(String),
  Pages(usize),
  Page {
    text: String,
    /// The text ends where something in the page could not be read.
    is_broken: bool,
  },
}

/// Why no more pages came.
enum End {
  /// All that were wanted are there, or the answer is full.
  Done,
  Late,
  /// The program is gone.
  Gone,
}

/// Blocks. The error is for the model.
pub(super) fn read(bytes: &[u8], shown: &str, pages: Pages, stop: &CancellationToken) -> Result<Answer, String> {
  let program = program_file().map_err(|error| not_started(shown, &error))?;
  read_within(&program, LONGEST, bytes, shown, pages, stop)
}

fn read_within(
  program: &Path,
  longest: Duration,
  bytes: &[u8],
  shown: &str,
  pages: Pages,
  stop: &CancellationToken,
) -> Result<Answer, String> {
  Handle::current().block_on(async {
    let running = Launch::new(program.into(), program.parent().unwrap_or(program))
      .arg(pages.first.to_string())
      .input(BASE64_STANDARD.encode(bytes))
      .start()
      .map_err(|error| not_started(shown, &error))?;
    tokio::select! {
      biased;
      () = stop.cancelled() => Err("The call was given up.".into()),
      answer = listen(running, longest, shown, pages) => answer,
    }
  })
}

fn not_started(shown: &str, error: &dyn Error) -> String {
  format!("`{shown}` cannot be read: {error}. Without that program no PDF can. Tell the user.")
}

/// Beside the program that runs now.
fn program_file() -> io::Result<PathBuf> {
  let mut folder = env::current_exe()?;
  folder.pop();
  // Cargo puts a test into `deps`, one below the programs.
  if folder.ends_with("deps") {
    folder.pop();
  }
  Ok(folder.join("simpleharness-pdf.exe"))
}

async fn listen(mut running: Running, longest: Duration, shown: &str, pages: Pages) -> Result<Answer, String> {
  let mut late = pin!(sleep(longest));
  let mut parts = None;
  let mut has_text = false;
  let mut broken = Vec::new();
  let end = loop {
    let line = tokio::select! {
      () = &mut late => break End::Late,
      line = running.next_line() => line,
    };
    let Ok(Some(line)) = line else { break End::Gone };
    match serde_json::from_str(&line) {
      Ok(Said::Refused(reason)) => {
        return Err(format!(
          "`{shown}` cannot be read: {reason}. Work without it, or ask the user for another copy."
        ));
      }
      Ok(Said::Pages(total)) => parts = Some(Parts::new(&NAMING, shown, total, pages)?),
      Ok(Said::Page { text, is_broken }) => {
        let Some(parts) = &mut parts else { break End::Gone };
        let Some(number) = parts.next() else { break End::Done };
        let is_empty = text.is_empty();
        if !parts.add(page(text, is_broken)) {
          break End::Done;
        }
        has_text |= !is_empty;
        if is_broken {
          broken.push(number);
        }
        if parts.next().is_none() {
          break End::Done;
        }
      }
      Err(_) => break End::Gone,
    }
  };
  // Ends it, if it is still at a page that nobody wants.
  drop(running);

  let seconds = longest.as_secs();
  let problem = match end {
    End::Done => None,
    End::Late => Some(format!("took longer than {seconds} seconds")),
    End::Gone => Some("is broken, and broke the program that reads PDFs".to_owned()),
  };
  let Some(mut parts) = parts else {
    let problem = problem.unwrap_or_default();
    return Err(format!(
      "`{shown}` cannot be read: it {problem}. Work without it, or ask the user for another copy."
    ));
  };
  if let Some((problem, number)) = problem.zip(parts.next()) {
    if parts.is_empty() {
      let others = if parts.total > 1 {
        "choose other `pages`"
      } else {
        "work without it"
      };
      return Err(format!(
        "Page {number} of `{shown}` cannot be read: it {problem}. Ask the user for another copy, or {others}."
      ));
    }
    let note = match end {
      // It may only have been the last of many. Asked for by itself, it has all the time.
      End::Late => format!("The {seconds} seconds for one call were over before page {number} was read."),
      _ => {
        parts.skip();
        format!("Page {number} cannot be read: it {problem}.")
      }
    };
    return Ok(parts.finish([note]));
  }
  if has_text {
    return Ok(parts.finish(None));
  }
  if broken.len() == parts.count() {
    return Err(format!(
      "`{shown}` is broken: none of these pages can be read. Work without it, or ask the user for another copy."
    ));
  }
  let mut text = format!(
    "`{shown}` has no text on {}: it is a scan, or its letters are drawn as shapes. The tools cannot recognise text in \
     images. Ask the user for a copy with text, or for what you need from it.",
    parts.shown()
  );
  if !broken.is_empty() {
    let numbers: Vec<_> = broken.iter().map(usize::to_string).collect();
    text += &format!(
      " On page {} something is broken and cannot be read.",
      numbers.join(", ")
    );
  }
  Ok(text.into())
}

fn page(mut text: String, is_broken: bool) -> Part {
  match (text.is_empty(), is_broken) {
    (true, true) => text = "[This page is broken and cannot be read.]".into(),
    (true, false) => text = "[This page has no text. It may be a scan.]".into(),
    (false, true) => text += "\n[The rest of this page is broken and cannot be read.]",
    (false, false) => {}
  }
  Part {
    about: String::new(),
    text,
    images: Vec::new(),
  }
}

#[cfg(test)]
#[path = "../../../tests/all/read_file/made.rs"]
mod made;

#[cfg(test)]
mod tests {
  use std::time::Instant;

  use super::*;

  /// Ten drawings, each of which draws the next one ten times, on the second page.
  fn endless() -> Vec<u8> {
    let drawings: Vec<_> = (2..=11).map(|next| format!("/X{next} Do ").repeat(10)).collect();
    let mut drawings: Vec<_> = drawings.iter().map(String::as_str).collect();
    drawings.push("");
    made::pdf(&made::pages(&[&made::text(&["one"]), "/X1 Do"], &drawings))
  }

  async fn read_in(longest: Duration, pages: Pages, stop: CancellationToken) -> Result<Answer, String> {
    let program = program_file().unwrap();
    let read = move || read_within(&program, longest, &endless(), "a.pdf", pages, &stop);
    tokio::task::spawn_blocking(read).await.unwrap()
  }

  #[tokio::test]
  async fn read_gives_up_a_pdf_that_takes_too_long() {
    let longest = Duration::from_secs(3);
    let answer = read_in(longest, Pages::ALL, CancellationToken::new()).await.unwrap();
    assert_eq!(
      answer.text,
      "[Page 1 of 2]\none\n\n[The 3 seconds for one call were over before page 2 was read.]\n\
       [This is page 1 of 2. To read on, call `read_file` with pages \"2-\".]\n"
    );
    // Only when it had all the time for itself is it the page that is to blame.
    let second = Pages::try_from("2".to_owned()).unwrap();
    let refusal = read_in(longest, second, CancellationToken::new()).await.err().unwrap();
    assert!(refusal.starts_with("Page 2 of `a.pdf` cannot be read: it took longer than 3 seconds."));
  }

  #[tokio::test]
  async fn read_of_a_pdf_ends_with_the_call() {
    let stop = CancellationToken::new();
    let began = Instant::now();
    let reading = tokio::spawn(read_in(Duration::from_secs(60), Pages::ALL, stop.clone()));
    tokio::task::yield_now().await;
    stop.cancel();
    assert_eq!(reading.await.unwrap().err().unwrap(), "The call was given up.");
    assert!(began.elapsed() < Duration::from_secs(30));
  }

  #[tokio::test]
  async fn read_says_when_the_program_for_pdfs_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("simpleharness-pdf.exe");
    let read = move || {
      let stop = CancellationToken::new();
      read_within(&program, LONGEST, &endless(), "a.pdf", Pages::ALL, &stop)
    };
    let refusal = tokio::task::spawn_blocking(read).await.unwrap().err().unwrap();
    assert!(
      refusal.starts_with("`a.pdf` cannot be read: simpleharness-pdf did not start: "),
      "{refusal}"
    );
    assert!(refusal.ends_with("Tell the user."), "{refusal}");
  }
}
