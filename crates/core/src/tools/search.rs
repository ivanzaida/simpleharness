//! Searches the contents of files, with ripgrep's own libraries.

use std::fmt::Write;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use grep_regex::{ErrorKind, RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch, sinks};
use ignore::DirEntry;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::list_files::answer::{Few, Kept, MOST_BYTES, many, with_notes};
use super::list_files::walk::{Files, Start, failed};
use super::path::{self, Place, holds_keys};
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool};

const NAME: &str = "search";
/// What is shown of one line, in bytes.
const MOST_OF_A_LINE: usize = 500;
/// Lines before and after a match.
const MOST_AROUND: usize = 100;
/// What each thread holds of a file: its longest line, or with `multiline` all of it.
const MOST_IN_MEMORY: usize = 32 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  pattern: String,
  path: Option<String>,
  glob: Option<String>,
  output_mode: Option<Mode>,
  context: Option<usize>,
  before: Option<usize>,
  after: Option<usize>,
  ignore_case: Option<bool>,
  multiline: Option<bool>,
  include_ignored: Option<bool>,
}

/// Named as in Claude Code.
#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
  #[default]
  Content,
  FilesWithMatches,
  Count,
}

/// `search`.
pub struct Search;

impl Tool for Search {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: "Searches the contents of files for a regular expression, in a folder and all below it. It answers \
                    with the lines and their numbers, below the path of each file, or with the files or counts alone. \
                    Hidden files are searched. What `.gitignore` names is left out unless you ask for it; `.git`, \
                    binary files and files that hold keys are always left out, and links are not followed. A file \
                    still has to be read before it can be edited. Take this rather than a command such as `rg`, \
                    `grep` or `findstr`."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "pattern": {
            "type": "string",
            "description": "The regular expression, in the syntax of ripgrep: `\\{` is a literal brace, and there is no \
                            look-around. `^` and `$` are the beginning and the end of a line.",
          },
          "path": {
            "type": "string",
            "description": "The folder or the file to search, relative to the workspace or absolute. Without it, the \
                            workspace.",
          },
          "glob": {
            "type": "string",
            "description": "Search only these files: `*.rs` at any depth, `src/**/*.{ts,tsx}` counted from the folder \
                            that is searched. `!*.min.js` searches all others.",
          },
          "output_mode": {
            "type": "string",
            "enum": ["content", "files_with_matches", "count"],
            "description": "`content` gives the lines and is what you get without it, `files_with_matches` only the \
                            paths, `count` the number of matching lines in each file.",
          },
          "context": {
            "type": "integer",
            "minimum": 0,
            "description": "How many lines to show before and after each match, at most 100.",
          },
          "before": {"type": "integer", "minimum": 0, "description": "How many lines to show before each match."},
          "after": {"type": "integer", "minimum": 0, "description": "How many lines to show after each match."},
          "ignore_case": {"type": "boolean", "description": "Take upper and lower case for the same."},
          "multiline": {
            "type": "boolean",
            "description": "Let a match go over several lines: `.` then also matches the end of a line, and `\\n` is \
                            the end of a line in every file.",
          },
          "include_ignored": {
            "type": "boolean",
            "description": "Also search what `.gitignore` names, such as build results and installed packages.",
          },
        },
        "required": ["pattern"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let given: Arguments = arguments(call.arguments)?;
    let start = Start::find(call, given.path.as_deref(), given.include_ignored == Some(true))?;
    let query = Query::new(&given)?;
    let place = &start.place;
    // Nothing of it would be shown, so the person need not be asked about it. Whether there is a folder of this name
    // outside, the model may not know yet.
    if !place.outside && holds_keys(&place.full) && !place.full.is_dir() {
      return Err(format!(
        "`{}` is likely to hold keys, and a search never shows those. If you need it, call `read_file`; the user is \
         asked then.",
        place.shown
      ));
    }
    Ok(Plan {
      needs: vec![Need::Read(place.clone())],
      act: Act::look(move |stop| search(&start, &query, stop)),
    })
  }
}

struct Query {
  matcher: RegexMatcher,
  searcher: SearcherBuilder,
  mode: Mode,
  multiline: bool,
  files: Option<Files>,
}

impl Query {
  /// The error is for the model.
  fn new(given: &Arguments) -> Result<Self, String> {
    let multiline = given.multiline == Some(true);
    let mut regex = RegexMatcherBuilder::new();
    regex
      .case_insensitive(given.ignore_case == Some(true))
      .multi_line(true)
      .dot_matches_new_line(multiline)
      // `$` is before `\r\n` too. This would also set the line's end, so what comes next has to come next.
      .crlf(true)
      .line_terminator((!multiline).then_some(b'\n'))
      // Ripgrep allows 100 MB and 1 GB, the second for each thread.
      .size_limit(10 << 20)
      .dfa_size_limit(10 << 20);
    let matcher = regex.build(&given.pattern).map_err(|error| wrong(&error))?;

    let mode = given.output_mode.unwrap_or_default();
    let mut searcher = SearcherBuilder::new();
    searcher
      .multi_line(multiline)
      .binary_detection(BinaryDetection::quit(0))
      .heap_limit(Some(MOST_IN_MEMORY));
    if mode == Mode::Content {
      let around = |lines: Option<usize>| lines.or(given.context).unwrap_or(0).min(MOST_AROUND);
      searcher
        .before_context(around(given.before))
        .after_context(around(given.after));
    }
    Ok(Self {
      matcher,
      searcher,
      mode,
      multiline,
      files: given.glob.as_deref().map(Files::matching).transpose()?,
    })
  }

  fn look_into(
    &self,
    searcher: &mut Searcher,
    place: &Place,
    stop: &CancellationToken,
    hits: &mut Hits,
  ) -> io::Result<()> {
    let file = Stoppable {
      file: path::open(place)?,
      stop,
    };
    if !self.multiline {
      let searched = searcher.search_reader(&self.matcher, file, hits);
      // What does not come from Windows is the limit of the searcher.
      return searched.map_err(|error| match error.raw_os_error() {
        Some(_) => error,
        None => io::Error::other("it has a line of more than 32 MB"),
      });
    }
    let mut bytes = Vec::new();
    file.take(MOST_IN_MEMORY as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MOST_IN_MEMORY {
      return Err(io::Error::other("it has more than 32 MB, too much for `multiline`"));
    }
    let text = decoded(&bytes);
    if text.contains('\0') {
      hits.binary = true;
      return Ok(());
    }
    // A model writes `\n`, whatever the file has.
    searcher.search_slice(&self.matcher, text.replace("\r\n", "\n").as_bytes(), hits)
  }
}

fn wrong(error: &grep_regex::Error) -> String {
  if let ErrorKind::NotAllowed(_) = error.kind() {
    return "The pattern has the end of a line in it, and a match stays within one line unless `multiline` is true. Set \
            that, or search for one of the lines."
      .into();
  }
  // It repeats the pattern and points to the place. What is wrong comes last.
  let said = error.to_string();
  let said = if said.len() > 500 {
    said.lines().last().unwrap_or_default()
  } else {
    &said
  };
  let said = &said[..said.floor_char_boundary(500)];
  format!(
    "The pattern is not a regular expression that ripgrep understands: {said}\nCorrect it and call again. To search for \
     a character such as `(` or `{{` itself, write a `\\` before it."
  )
}

/// Text in UTF-16 is known by its mark, as the searcher knows it when it reads a file by itself. PowerShell writes it.
fn decoded(bytes: &[u8]) -> String {
  let utf16 = |bytes: &[u8], unit: fn([u8; 2]) -> u16| {
    let units: Vec<_> = bytes.chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
    String::from_utf16_lossy(&units)
  };
  match bytes {
    [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
    [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
    _ => String::from_utf8_lossy(bytes).into_owned(),
  }
}

/// A file that cannot be read any further after a stop.
struct Stoppable<'a, R> {
  file: R,
  stop: &'a CancellationToken,
}

impl<R: Read> Read for Stoppable<'_, R> {
  fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
    if self.stop.is_cancelled() {
      return Err(io::Error::other("stopped"));
    }
    self.file.read(into)
  }
}

#[derive(Default)]
struct Found {
  /// What is shown of each file that has a match.
  files: Kept<PathBuf>,
  lines: usize,
  binary: usize,
  keys: Few,
  unread: Few,
}

fn search(start: &Start, query: &Query, stop: &CancellationToken) -> Result<Answer, String> {
  start.metadata()?;
  let found = Mutex::new(Found::default());
  let folders = start.walk(None, stop, || {
    let mut searcher = query.searcher.build();
    let found = &found;
    move |entry: DirEntry| {
      let named = query
        .files
        .as_ref()
        .is_none_or(|files| files.contain(start, entry.path()));
      if !entry.file_type().is_some_and(|kind| kind.is_file()) || entry.depth() > 0 && !named {
        return;
      }
      let place = start.below(entry.into_path());
      let found = || found.lock().unwrap_or_else(PoisonError::into_inner);
      if holds_keys(&place.full) {
        found().keys.add(format!("`{}`", place.shown));
        return;
      }
      let mut hits = Hits::new(query, &place);
      let searched = query.look_into(&mut searcher, &place, stop, &mut hits);
      let mut found = found();
      match searched {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => found.unread.add(failed(&place, &error)),
        Ok(()) if hits.binary => found.binary += 1,
        Ok(()) if hits.lines == 0 => {}
        Ok(()) => {
          found.lines += hits.lines;
          let shown = hits.shown();
          found.files.add(place.full, shown);
        }
      }
    }
  })?;
  let Found {
    files,
    lines,
    binary,
    keys,
    unread,
  } = found.into_inner().unwrap_or_else(PoisonError::into_inner);

  let count = files.count;
  let (text, whole) = files.text();
  // Each file ends with an empty line, to part it from the next.
  let mut text = format!("{}\n", text.trim_end_matches('\n'));
  if count == 0 {
    text = format!("Nothing in `{}` matches.{}\n", start.place.shown, start.left_out());
  }
  let mut notes = String::new();
  let files = many(count, "file");
  let all = match query.mode {
    Mode::FilesWithMatches => format!("{files} with a match"),
    _ => format!("{} in {files}", many(lines, "matching line")),
  };
  if !whole {
    notes = format!("[Cut here: there are {all}. Narrow it with `path`, `glob` or a longer `pattern`.]\n");
  } else if count > 0 && query.mode == Mode::Count {
    notes = format!("[{all}.]\n");
  }
  if count == 0 && binary > 0 {
    let _ = writeln!(notes, "[Not searched: {}.]", many(binary, "binary file"));
  }
  notes += &keys.note("Not searched, for they are likely to hold keys");
  notes += &folders.note("Could not be read");
  notes += &unread.note("Could not be searched");
  Ok(with_notes(text, &notes).into())
}

/// What one file has.
struct Hits<'a> {
  query: &'a Query,
  path: &'a str,
  /// The lines to show, as far as an answer can hold them.
  text: String,
  /// All that match.
  lines: usize,
  binary: bool,
}

impl<'a> Hits<'a> {
  fn new(query: &'a Query, place: &'a Place) -> Self {
    Self {
      query,
      path: &place.shown,
      text: String::new(),
      lines: 0,
      binary: false,
    }
  }

  fn shown(&self) -> String {
    let Self { path, text, lines, .. } = self;
    match self.query.mode {
      Mode::Content => format!("{path}\n{text}\n"),
      Mode::FilesWithMatches => format!("{path}\n"),
      Mode::Count => format!("{path}:{lines}\n"),
    }
  }

  /// `12:` before a line that matches and `12-` before one around it, as ripgrep does it.
  fn show(&mut self, number: u64, matches: bool, line: &[u8]) {
    if self.query.mode != Mode::Content || self.text.len() > MOST_BYTES {
      return;
    }
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let mark = if matches { ':' } else { '-' };
    let _ = write!(self.text, "{number}{mark}");
    if line.len() <= MOST_OF_A_LINE {
      let _ = writeln!(self.text, "{}", String::from_utf8_lossy(line));
      return;
    }
    let from = if matches { self.place_of_match(line) } else { 0 };
    let to = line.len().min(from + MOST_OF_A_LINE);
    let part = String::from_utf8_lossy(&line[from..to]);
    let _ = writeln!(
      self.text,
      "{}{}{} [cut: this line has {} bytes]",
      if from > 0 { "..." } else { "" },
      // A character at either end may be cut in two.
      part.trim_matches(char::REPLACEMENT_CHARACTER),
      if to < line.len() { "..." } else { "" },
      line.len()
    );
  }

  /// Where to begin with a long line, so that a match can be seen. A search says only which line has one, so it is asked
  /// again for one part after the other. They overlap, and a match that no part holds is shown from the line's beginning.
  fn place_of_match(&self, line: &[u8]) -> usize {
    let mut searcher = Searcher::new();
    let mut matches = |from: usize| {
      let part = &line[from..line.len().min(from + MOST_OF_A_LINE)];
      let mut found = false;
      let sink = sinks::Bytes(|_, _| {
        found = true;
        Ok(false)
      });
      searcher.search_slice(&self.query.matcher, part, sink).is_ok() && found
    };
    let mut parts = (0..line.len()).step_by(MOST_OF_A_LINE / 2);
    parts.find(|from| matches(*from)).unwrap_or(0)
  }
}

impl Sink for Hits<'_> {
  type Error = io::Error;

  fn matched(&mut self, _: &Searcher, found: &SinkMatch) -> io::Result<bool> {
    let first = found.line_number().unwrap_or(1);
    // With `multiline` it can be several.
    for (number, line) in (first..).zip(found.lines()) {
      self.lines += 1;
      self.show(number, true, line);
    }
    Ok(self.query.mode != Mode::FilesWithMatches)
  }

  fn context(&mut self, _: &Searcher, around: &SinkContext) -> io::Result<bool> {
    self.show(around.line_number().unwrap_or(1), false, around.bytes());
    Ok(true)
  }

  fn context_break(&mut self, _: &Searcher) -> io::Result<bool> {
    if self.text.len() <= MOST_BYTES {
      self.text.push_str("--\n");
    }
    Ok(true)
  }

  fn binary_data(&mut self, _: &Searcher, _: u64) -> io::Result<bool> {
    self.binary = true;
    Ok(false)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn search_stops_within_a_file() {
    let stop = CancellationToken::new();
    let mut endless = Stoppable {
      file: io::repeat(b'a'),
      stop: &stop,
    };
    assert_eq!(endless.read(&mut [0; 8]).unwrap(), 8);
    stop.cancel();
    assert!(endless.read(&mut [0; 8]).is_err());
  }
}
