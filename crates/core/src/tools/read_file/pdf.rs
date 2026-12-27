//! `pdf-extract` trusts the file: one whose drawing contains itself overflows the stack, which no `catch_unwind`
//! holds, and others take days or more than there is memory. So it runs in a program of its own.

use std::env::{self, consts::EXE_SUFFIX};
use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::time::{Instant, sleep};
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
const LIMITS: Limits = Limits {
  starting: Duration::from_secs(60),
  reading: Duration::from_secs(30),
};

#[derive(Clone, Copy)]
struct Limits {
  /// Windows looks through a program that is new to it before it runs, and a busy computer takes long for that.
  starting: Duration,
  reading: Duration,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Said {
  Started,
  Refused(String),
  Pages(usize),
  Page { text: String, is_broken: bool },
}

enum End {
  Done,
  Late,
  Gone,
}

pub(super) fn read(bytes: &[u8], shown: &str, pages: Pages, stop: &CancellationToken) -> Result<Answer, String> {
  let program = program_file().map_err(|error| not_started(shown, error))?;
  read_within(&program, LIMITS, bytes, shown, pages, stop)
}

fn read_within(
  program: &Path,
  limits: Limits,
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
      .map_err(|error| not_started(shown, error))?;
    tokio::select! {
      biased;
      () = stop.cancelled() => Err("The call was given up.".into()),
      answer = listen(running, limits, shown, pages) => answer,
    }
  })
}

fn not_started(shown: &str, error: impl Display) -> String {
  format!("`{shown}` cannot be read: {error}. Without that program no PDF can. Tell the user.")
}

fn program_file() -> io::Result<PathBuf> {
  let mut folder = env::current_exe()?;
  folder.pop();
  // Cargo puts a test into `deps`, one below the programs.
  if folder.ends_with("deps") {
    folder.pop();
  }
  Ok(folder.join(format!("simpleharness-pdf{EXE_SUFFIX}")))
}

async fn listen(mut running: Running, limits: Limits, shown: &str, pages: Pages) -> Result<Answer, String> {
  let mut late = pin!(sleep(limits.starting));
  let mut has_started = false;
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
      Ok(Said::Started) => {
        has_started = true;
        late.as_mut().reset(Instant::now() + limits.reading);
      }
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

  if !has_started {
    let why = match end {
      End::Late => format!("did not start within {} seconds", limits.starting.as_secs()),
      _ => "ended before it had started".to_owned(),
    };
    return Err(not_started(shown, format!("simpleharness-pdf {why}")));
  }
  let seconds = limits.reading.as_secs();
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
  use std::fs;

  use tempfile::TempDir;

  use super::*;

  const MINUTE: Duration = Duration::from_secs(60);

  fn endless() -> Vec<u8> {
    let drawings: Vec<_> = (2..=11).map(|next| format!("/X{next} Do ").repeat(10)).collect();
    let mut drawings: Vec<_> = drawings.iter().map(String::as_str).collect();
    drawings.push("");
    made::pdf(&made::pages(&[&made::text(&["one"]), "/X1 Do"], &drawings))
  }

  async fn read_with(
    program: PathBuf,
    limits: Limits,
    pages: Pages,
    stop: CancellationToken,
  ) -> Result<Answer, String> {
    let read = move || read_within(&program, limits, &endless(), "a.pdf", pages, &stop);
    tokio::task::spawn_blocking(read).await.unwrap()
  }

  async fn read_in(reading: Duration, pages: Pages, stop: CancellationToken) -> Result<Answer, String> {
    let limits = Limits { reading, ..LIMITS };
    read_with(program_file().unwrap(), limits, pages, stop).await
  }

  #[cfg(not(windows))]
  fn reader_that(does: &str) -> (TempDir, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("simpleharness-pdf");
    fs::write(&program, format!("#!/bin/sh\n{does}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    (folder, program)
  }

  #[cfg(windows)]
  fn reader_that(does: &str) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("simpleharness-pdf.cmd");
    fs::write(&program, format!("@{does}\r\n")).unwrap();
    (folder, program)
  }

  #[tokio::test]
  async fn read_gives_up_a_pdf_that_takes_too_long() {
    let second = Pages::try_from("2".to_owned()).unwrap();
    let [all, second] =
      [Pages::ALL, second].map(|pages| read_in(Duration::from_secs(5), pages, CancellationToken::new()));
    let (answer, refusal) = tokio::join!(all, second);
    assert_eq!(
      answer.unwrap().text,
      "[Page 1 of 2]\none\n\n[The 5 seconds for one call were over before page 2 was read.]\n\
       [This is page 1 of 2. To read on, call `read_file` with pages \"2-\".]\n"
    );
    let refusal = refusal.err().unwrap();
    assert!(refusal.starts_with("Page 2 of `a.pdf` cannot be read: it took longer than 5 seconds."));
  }

  #[tokio::test]
  async fn read_does_not_count_until_the_reader_of_a_pdf_has_started() {
    let (folder, program) = reader_that(match cfg!(windows) {
      true => "ping -n 4 127.0.0.1 >nul & type \"%~dp0said\"",
      false => "sleep 3; cat \"$(dirname \"$0\")/said\"",
    });
    let page = |text: &str| Said::Page {
      text: text.into(),
      is_broken: false,
    };
    let said = [Said::Started, Said::Pages(2), page("one"), page("two")];
    let said: Vec<_> = said.iter().map(|said| serde_json::to_string(said).unwrap()).collect();
    fs::write(folder.path().join("said"), said.join("\n") + "\n").unwrap();
    let limits = Limits {
      starting: MINUTE,
      reading: Duration::from_secs(2),
    };
    let answer = read_with(program, limits, Pages::ALL, CancellationToken::new()).await;
    assert_eq!(answer.unwrap().text, "[Page 1 of 2]\none\n\n[Page 2 of 2]\ntwo\n\n");
  }

  #[tokio::test]
  async fn read_gives_up_a_reader_of_pdfs_that_does_not_start() {
    let waits = if cfg!(windows) {
      "ping -n 60 127.0.0.1 >nul"
    } else {
      "sleep 60"
    };
    for (does, starting, expected) in [
      (waits, 1, "did not start within 1 seconds"),
      ("exit 1", 60, "ended before it had started"),
    ] {
      let (_folder, program) = reader_that(does);
      let limits = Limits {
        starting: Duration::from_secs(starting),
        reading: MINUTE,
      };
      let read = read_with(program, limits, Pages::ALL, CancellationToken::new());
      assert_eq!(
        read.await.err().unwrap(),
        format!(
          "`a.pdf` cannot be read: simpleharness-pdf {expected}. Without that program no PDF can. Tell the user."
        )
      );
    }
  }

  #[cfg(windows)]
  #[test]
  fn read_of_a_pdf_that_ends_its_reader_leaves_no_crash_report() {
    use std::ffi::c_void;
    use std::io::{BufRead, BufReader};
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::ptr;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Threading::{CREATE_DEFAULT_ERROR_MODE, CREATE_NO_WINDOW};

    const DEFAULT_HARD_ERROR_MODE: i32 = 12;
    const SEM_NOGPFAULTERRORBOX: u32 = 2;
    #[link(name = "ntdll")]
    unsafe extern "system" {
      fn NtQueryInformationProcess(
        process: HANDLE,
        what: i32,
        into: *mut c_void,
        length: u32,
        written: *mut u32,
      ) -> i32;
    }
    let mut reader = Command::new(program_file().unwrap())
      // Otherwise it has what whoever runs the tests has set.
      .creation_flags(CREATE_NO_WINDOW | CREATE_DEFAULT_ERROR_MODE)
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let mut said = String::new();
    let mut stdout = BufReader::new(reader.stdout.take().unwrap());
    stdout.read_line(&mut said).unwrap();
    let mut mode = 0u32;
    // SAFETY: `reader` lives until the call is over, and `mode` has the size that is given.
    let status = unsafe {
      NtQueryInformationProcess(
        reader.as_raw_handle(),
        DEFAULT_HARD_ERROR_MODE,
        (&raw mut mode).cast(),
        size_of_val(&mode) as u32,
        ptr::null_mut(),
      )
    };
    reader.kill().unwrap();
    assert!(matches!(serde_json::from_str(&said), Ok(Said::Started)), "{said}");
    assert_eq!((status, mode & SEM_NOGPFAULTERRORBOX), (0, SEM_NOGPFAULTERRORBOX));
  }

  #[tokio::test]
  async fn read_of_a_pdf_ends_with_the_call() {
    let stop = CancellationToken::new();
    let began = Instant::now();
    let reading = tokio::spawn(read_in(MINUTE, Pages::ALL, stop.clone()));
    tokio::task::yield_now().await;
    stop.cancel();
    assert_eq!(reading.await.unwrap().err().unwrap(), "The call was given up.");
    assert!(began.elapsed() < Duration::from_secs(30));
  }

  #[tokio::test]
  async fn read_says_when_the_program_for_pdfs_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("simpleharness-pdf.exe");
    let read = read_with(program, LIMITS, Pages::ALL, CancellationToken::new());
    let refusal = read.await.err().unwrap();
    assert!(
      refusal.starts_with("`a.pdf` cannot be read: simpleharness-pdf did not start: "),
      "{refusal}"
    );
    assert!(refusal.ends_with("Tell the user."), "{refusal}");
  }
}
