//! The inside of `simpleharness-pdf`: a PDF as Base64 on stdin, its pages on stdout.

use std::any::Any;
use std::fmt;
use std::io::{self, Read, Write};
use std::panic::{self, AssertUnwindSafe, catch_unwind};
use std::{env, mem, ptr, thread};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use pdf_extract::{ConvertToFmt, Document, Object, PlainTextOutput, output_doc_page};
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
  JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::Said;
use crate::tools::read_file::MOST_BYTES;

/// The largest file we take needs about half of it.
const MOST_MEMORY: usize = 1024 * 1024 * 1024;
/// A PDF may nest what it holds a hundred deep, and in a debug build that needs more than the usual one or two.
const STACK: usize = 32 * 1024 * 1024;

/// All of the program. Its argument is the first page that is wanted; whoever reads ends it when they have enough.
pub fn serve() {
  // What broke may be a piece of the document, and it is nobody's to see.
  panic::set_hook(Box::new(|_| {}));
  let first = env::args().nth(1).and_then(|first| first.parse().ok()).unwrap_or(1);
  if let Err(error) = limit_memory() {
    return say(&Said::Refused(format!("its memory cannot be limited ({error})")));
  }
  let reading = thread::Builder::new().stack_size(STACK).spawn(move || read(first));
  // If this thread broke it has said so by saying no more.
  let _ = reading.map(thread::JoinHandle::join);
}

fn read(first: u32) {
  let document = match catch_unwind(open).unwrap_or_else(|_: Box<dyn Any + Send>| Err("it is broken".into())) {
    Ok(document) => document,
    Err(reason) => return say(&Said::Refused(reason)),
  };
  let total = document.get_pages().len();
  if total == 0 {
    return say(&Said::Refused("it is broken, for it has no pages".into()));
  }
  say(&Said::Pages(total));
  for number in first..=total as u32 {
    let mut page = Page::default();
    // Whatever it had read before it broke stays in `page`.
    let done = catch_unwind(AssertUnwindSafe(|| {
      output_doc_page(&document, &mut PlainTextOutput::new(&mut page), number)
    }));
    let is_whole = matches!(done, Ok(Ok(()))) || page.is_full();
    say(&Said::Page {
      text: tidy(&page.text),
      is_broken: !is_whole,
    });
  }
}

/// The error continues "cannot be read: ".
fn open() -> Result<Document, String> {
  let mut base64 = String::new();
  let read = io::stdin().read_to_string(&mut base64);
  read.map_err(|error| error.to_string())?;
  let bytes = BASE64_STANDARD.decode(&base64).map_err(|error| error.to_string())?;
  drop(base64);
  // One that is locked opens with an empty password by itself, if that is the right one.
  let mut document = Document::load_mem(&bytes).map_err(|error| format!("it is broken ({error})"))?;
  if document.is_encrypted() {
    return Err("it is locked with a password, and the tools can only open one without".into());
  }
  // `pdf-extract` takes an image for a drawing, and its bytes for the commands in it.
  for object in document.objects.values_mut() {
    if let Object::Stream(stream) = object
      && let Ok(b"Image") = stream.dict.get(b"Subtype").and_then(Object::as_name)
    {
      stream.set_plain_content(Vec::new());
    }
  }
  Ok(document)
}

fn say(said: &Said) {
  let line = serde_json::to_string(said).expect("texts and numbers can always be written as JSON");
  // If nobody reads any more, nobody needs the rest either.
  if writeln!(io::stdout(), "{line}").is_err() {
    std::process::exit(1);
  }
}

/// The text of one page, up to more than an answer can hold.
#[derive(Default)]
struct Page {
  text: String,
  /// The bytes in it that [`tidy`] leaves there.
  solid: usize,
}

impl Page {
  fn is_full(&self) -> bool {
    self.solid > MOST_BYTES
  }
}

impl fmt::Write for Page {
  fn write_str(&mut self, text: &str) -> fmt::Result {
    if self.is_full() {
      return Err(fmt::Error);
    }
    let solid = text
      .chars()
      .filter(|letter| !letter.is_whitespace() && !letter.is_control());
    self.solid += solid.map(char::len_utf8).sum::<usize>();
    self.text.push_str(text);
    Ok(())
  }
}

impl ConvertToFmt for &mut Page {
  type Writer = Self;

  fn convert(self) -> Self {
    self
  }
}

/// Without empty lines in a row, spaces at the end of lines, and characters that mean nothing in a text.
fn tidy(text: &str) -> String {
  let mut tidy = String::with_capacity(text.len());
  for line in text.lines() {
    let line: String = line
      .chars()
      .filter(|letter| !letter.is_control() || *letter == '\t')
      .collect();
    let line = line.trim_end();
    if !line.is_empty() || !(tidy.is_empty() || tidy.ends_with("\n\n")) {
      tidy.push_str(line);
      tidy.push('\n');
    }
  }
  tidy.truncate(tidy.trim_end().len());
  tidy
}

/// Beyond it, asking for memory fails, and that ends this program.
fn limit_memory() -> io::Result<()> {
  // SAFETY: all of it is numbers, and zero is a value of each.
  let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { mem::zeroed() };
  limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
  limits.ProcessMemoryLimit = MOST_MEMORY;
  // SAFETY: `limits` lives until the call is over and has the size that is given. The job is a handle of ours, which
  // stays open as long as this program runs.
  let done = unsafe {
    let job = CreateJobObjectW(ptr::null(), ptr::null());
    SetInformationJobObject(
      job,
      JobObjectExtendedLimitInformation,
      ptr::from_ref(&limits).cast(),
      size_of_val(&limits) as u32,
    ) != 0
      && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
  };
  match done {
    true => Ok(()),
    false => Err(io::Error::last_os_error()),
  }
}
