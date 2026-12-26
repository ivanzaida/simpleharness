use std::fmt::Write;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use grep_matcher::{ByteSet, LineMatchKind, LineTerminator, Match, Matcher, NoCaptures};
use grep_regex::{ErrorKind, RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch, sinks};
use ignore::DirEntry;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::list_files::MOST_FOUND_FOR_A_SCRIPT;
use super::list_files::answer::{Few, Kept, MOST_BYTES, many, with_notes};
use super::list_files::walk::{Files, Start, check_length, failed};
use super::path::{self, Place, holds_keys, shortened};
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool};
use crate::scripts::uses::Uses;

const NAME: &str = "search";
/// In bytes.
const MOST_OF_A_LINE: usize = 500;
const MOST_AROUND: usize = 100;
const MOST_BYTES_OF_A_LINE_FOR_A_SCRIPT: usize = 4096;
/// For each thread: the longest line of a file, or with `multiline` all of it.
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

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
  #[default]
  Content,
  FilesWithMatches,
  Count,
}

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
                            project's folder.",
          },
          "glob": {
            "type": "string",
            "description": "Search only these files: `*.rs` at any depth, `src/**/*.{ts,tsx}` counted from the folder \
                            that is searched. `!*.min.js` searches all others. Brackets and braces also stand for \
                            themselves: `app/[slug]/*` means what is in a folder called `[slug]`.",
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
    let start = Start::find(call, given.path.as_deref(), given.include_ignored == Some(true));
    let is_named =
      |uses: &Uses| matches!(&start, Ok(start) if !start.place.outside && uses.may_read(&start.place.shown));
    if let Some(uses) = call.script.filter(|uses| !is_named(uses)) {
      return Ok(in_what_is_not_named(start, Query::new(&given)?, uses.clone()));
    }
    let start = start?;
    let query = Query::new(&given)?;
    let place = &start.place;
    // Whether there is a folder of this name outside, the model may not know yet.
    if !place.outside && place.holds_keys() {
      return Err(format!(
        "`{}` is likely to hold keys, and a search never shows those. If you need it, call `read_file`; the user is \
         asked then.",
        shortened(&place.shown)
      ));
    }
    let script = call.script.cloned();
    Ok(Plan {
      needs: vec![Need::Read(place.clone())],
      act: Act::look(move |stop| search(&start, &query, script.as_deref(), stop)),
    })
  }
}

/// A command is not told what is there that its manifest does not name. So whatever goes wrong there is answered as if nothing
/// matched.
fn in_what_is_not_named(start: Result<Start, String>, query: Query, uses: Arc<Uses>) -> Plan {
  let start = start.ok().filter(|start| !start.place.outside);
  let look = move |stop: &CancellationToken| {
    let found = start.and_then(|start| search(&start, &query, Some(&uses), stop).ok());
    Ok(found.unwrap_or_else(|| Answer {
      value: Some(json!([])),
      ..String::from("Nothing matches.").into()
    }))
  };
  Plan {
    needs: Vec::new(),
    act: Act::look(look),
  }
}

pub(super) fn of_lines(pattern: &str) -> Result<RegexMatcher, String> {
  let over_lines = "The pattern has the end of a line in it, but each line is looked at alone. Leave that out.";
  // Nobody knows how many lines there will be.
  build(regex(false).size_limit(1 << 20), pattern, over_lines)
}

fn build(regex: &RegexMatcherBuilder, pattern: &str, if_over_lines: &str) -> Result<RegexMatcher, String> {
  check_length(pattern)?;
  regex.build(pattern).map_err(|error| match error.kind() {
    ErrorKind::NotAllowed(_) => if_over_lines.into(),
    _ => wrong(&error),
  })
}

fn regex(multiline: bool) -> RegexMatcherBuilder {
  let mut regex = RegexMatcherBuilder::new();
  regex
    .multi_line(true)
    .dot_matches_new_line(multiline)
    // `$` is before `\r\n` too. This would also set the line's end, so what comes next has to come next.
    .crlf(true)
    .line_terminator((!multiline).then_some(b'\n'))
    // Ripgrep allows 100 MB and 1 GB, the second for each thread.
    .size_limit(10 << 20)
    .dfa_size_limit(10 << 20);
  regex
}

struct Query {
  matcher: RegexMatcher,
  searcher: SearcherBuilder,
  mode: Mode,
  multiline: bool,
  files: Option<Files>,
}

impl Query {
  fn new(given: &Arguments) -> Result<Self, String> {
    let multiline = given.multiline == Some(true);
    let mut regex = regex(multiline);
    regex.case_insensitive(given.ignore_case == Some(true));
    let over_lines = "The pattern has the end of a line in it, and a match stays within one line unless `multiline` is \
                      true. Set that, or search for one of the lines.";
    let matcher = build(&regex, &given.pattern, over_lines)?;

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
    let Some(text) = text_of(file)? else {
      hits.binary = true;
      return Ok(());
    };
    let matcher = Until {
      regex: &self.matcher,
      stop,
    };
    // A model writes `\n`, whatever the file has.
    searcher.search_slice(matcher, text.replace("\r\n", "\n").as_bytes(), hits)
  }
}

fn text_of(mut file: impl Read) -> io::Result<Option<String>> {
  let mut bytes = Vec::new();
  for up_to in [64 << 10, MOST_IN_MEMORY + 1] {
    let more = up_to - bytes.len();
    file.by_ref().take(more as u64).read_to_end(&mut bytes)?;
    if utf16(&bytes).is_none() && bytes.contains(&0) {
      return Ok(None);
    }
  }
  if bytes.len() > MOST_IN_MEMORY {
    return Err(io::Error::other("it has more than 32 MB, too much for `multiline`"));
  }
  let text = match utf16(&bytes) {
    Some(unit) => {
      let units: Vec<_> = bytes[2..]
        .chunks_exact(2)
        .map(|pair| unit([pair[0], pair[1]]))
        .collect();
      String::from_utf16_lossy(&units)
    }
    None => String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()),
  };
  Ok((!text.contains('\0')).then_some(text))
}

fn utf16(file: &[u8]) -> Option<fn([u8; 2]) -> u16> {
  match file {
    [0xff, 0xfe, ..] => Some(u16::from_le_bytes),
    [0xfe, 0xff, ..] => Some(u16::from_be_bytes),
    _ => None,
  }
}

fn wrong(error: &grep_regex::Error) -> String {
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

/// With `multiline` each match may look at all the rest of the file, and the searcher does not come back in between.
struct Until<'a> {
  regex: &'a RegexMatcher,
  stop: &'a CancellationToken,
}

impl Until<'_> {
  fn go_on(&self) -> Result<(), String> {
    if self.stop.is_cancelled() {
      return Err("stopped".into());
    }
    Ok(())
  }
}

impl Matcher for Until<'_> {
  type Captures = NoCaptures;
  type Error = String;

  fn find_at(&self, text: &[u8], at: usize) -> Result<Option<Match>, String> {
    self.go_on()?;
    self.regex.find_at(text, at).map_err(|error| error.to_string())
  }

  fn new_captures(&self) -> Result<NoCaptures, String> {
    Ok(NoCaptures::new())
  }

  fn shortest_match_at(&self, text: &[u8], at: usize) -> Result<Option<usize>, String> {
    self.go_on()?;
    self
      .regex
      .shortest_match_at(text, at)
      .map_err(|error| error.to_string())
  }

  fn find_candidate_line(&self, text: &[u8]) -> Result<Option<LineMatchKind>, String> {
    self.go_on()?;
    self.regex.find_candidate_line(text).map_err(|error| error.to_string())
  }

  fn non_matching_bytes(&self) -> Option<&ByteSet> {
    self.regex.non_matching_bytes()
  }

  fn line_terminator(&self) -> Option<LineTerminator> {
    self.regex.line_terminator()
  }
}

#[derive(Default)]
struct Found {
  files: Kept<PathBuf>,
  lines: usize,
  binary: usize,
  keys: Few,
  unread: Few,
  values: Vec<Value>,
}

fn search(start: &Start, query: &Query, script: Option<&Uses>, stop: &CancellationToken) -> Result<Answer, String> {
  start.metadata()?;
  let found = Mutex::new(Found::default());
  let missed = start.walk(None, stop, || {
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
      if script.is_some_and(|uses| !uses.may_read(&place.shown)) {
        return;
      }
      let found = || found.lock().unwrap_or_else(PoisonError::into_inner);
      if holds_keys(&place.full) {
        found().keys.add(format!("`{}`", place.shown));
        return;
      }
      let mut hits = Hits::new(query, &place);
      hits.values = script.map(|_| Vec::new());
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
          if found.values.len() <= MOST_FOUND_FOR_A_SCRIPT {
            found.values.extend(hits.values.into_iter().flatten());
          }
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
    mut values,
  } = found.into_inner().unwrap_or_else(PoisonError::into_inner);

  let count = files.count;
  let (text, whole) = files.text();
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
  notes += &keys.note("Not searched, for they are likely to hold keys; `read_file` shows one if the user allows it");
  notes += &missed.notes();
  notes += &unread.note("Could not be searched");
  if values.len() > MOST_FOUND_FOR_A_SCRIPT {
    return Ok(Answer::too_much_for_a_script(format!(
      "More than {MOST_FOUND_FOR_A_SCRIPT} lines match. Search for something that fewer have."
    )));
  }
  let place = |value: &Value| (value["path"].as_str().map(str::to_owned), value["line"].as_u64());
  values.sort_by_cached_key(place);
  Ok(Answer {
    value: script.map(|_| values.into()),
    ..with_notes(text, &notes).into()
  })
}

struct Hits<'a> {
  query: &'a Query,
  path: &'a str,
  text: String,
  lines: usize,
  binary: bool,
  values: Option<Vec<Value>>,
}

impl<'a> Hits<'a> {
  fn new(query: &'a Query, place: &'a Place) -> Self {
    Self {
      query,
      path: &place.shown,
      text: String::new(),
      lines: 0,
      binary: false,
      values: None,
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

  /// A search says only which line has a match, so it is asked again for one part after the other. They overlap.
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
      if let Some(values) = self
        .values
        .as_mut()
        .filter(|values| values.len() <= MOST_FOUND_FOR_A_SCRIPT)
      {
        let line = &line[..line.len().min(MOST_BYTES_OF_A_LINE_FOR_A_SCRIPT)];
        let text = String::from_utf8_lossy(line);
        values.push(json!({"path": self.path, "line": number, "text": text.trim_end_matches(['\r', '\n'])}));
      }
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
  use std::sync::mpsc;
  use std::time::Duration;
  use std::{fs, thread};

  use super::*;
  use crate::tools::path::Workspace;

  #[test]
  fn search_of_single_lines_refuses_only_a_real_end_of_a_line() {
    for (pattern, line) in [
      (r"src\\notes", r"error in src\notes.rs"),
      (r"C:\\node", r"C:\node\npm.cmd"),
      (r"\s", "a b"),
      ("^b$", "b"),
    ] {
      let fits = of_lines(pattern).unwrap().is_match(line.as_bytes());
      assert!(fits.unwrap(), "{pattern}");
    }
    for pattern in ["a\nb", r"a\nb", r"a\x0ab", r"a[\n]b", r"a\\\nb"] {
      let why = of_lines(pattern).unwrap_err();
      assert!(why.contains("each line is looked at alone"), "{pattern}: {why}");
    }
  }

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

  #[test]
  fn search_over_lines_stops_within_a_file() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.txt"), "a\nx\n".repeat(250_000)).unwrap();
    let place = Workspace::open(folder.path(), &[], None)
      .unwrap()
      .find("a.txt")
      .unwrap();
    let given = json!({"pattern": "a(.*zzz)?", "multiline": true});
    let query = Query::new(&serde_json::from_value(given).unwrap()).unwrap();

    let stop = CancellationToken::new();
    let (done, ended) = mpsc::channel();
    let given_up = stop.clone();
    thread::spawn(move || {
      let mut hits = Hits::new(&query, &place);
      let searched = query.look_into(&mut query.searcher.build(), &place, &given_up, &mut hits);
      let _ = done.send(searched.is_err());
    });
    // It takes minutes. By now the file is read, so only the search itself can notice the stop.
    assert_eq!(
      ended.recv_timeout(Duration::from_secs(1)),
      Err(mpsc::RecvTimeoutError::Timeout)
    );
    stop.cancel();
    assert_eq!(ended.recv_timeout(Duration::from_secs(20)), Ok(true));
  }
}
