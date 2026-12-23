use std::collections::BTreeMap;
use std::mem;
use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, OffsetIter, Options, Parser, Tag, TagEnd};
use simpleharness_link::visible::written_out;

use super::leads;

/// Each round finds the tags that stood in others in the round before. No agent writes so many into each other.
const ROUNDS: usize = 8;

/// What stands in these is no Markdown, `<pre>` and comments above all.
const RAW: [&str; 6] = ["<pre", "<script", "<style", "<textarea", "<!", "<?"];

/// The same that lurq reads, so that both find the same in a text.
pub(crate) fn options() -> Options {
  Options::ENABLE_TABLES
    | Options::ENABLE_STRIKETHROUGH
    | Options::ENABLE_TASKLISTS
    | Options::ENABLE_FOOTNOTES
    | Options::ENABLE_MATH
    | Options::ENABLE_GFM
}

pub(crate) fn read(source: &str) -> OffsetIter<'_> {
  Parser::new_ext(source, options()).into_offset_iter()
}

/// The addresses that `[name]` stands for, wherever in a reply they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defined(BTreeMap<String, String>);

impl Defined {
  pub fn of(source: &str) -> Self {
    let mut parser = read(source);
    parser.by_ref().for_each(drop);
    let defined = parser.reference_definitions().iter();
    Self(defined.map(|(name, link)| (key(name), link.dest.to_string())).collect())
  }

  /// Of two with the same name the first one counts.
  pub fn add(&mut self, other: &Self) {
    for (name, address) in &other.0 {
      self.0.entry(name.clone()).or_insert_with(|| address.clone());
    }
  }

  pub fn has(&self, name: &str) -> bool {
    self.0.contains_key(name)
  }
}

fn key(name: &str) -> String {
  name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A text of Markdown that lurq can be given: it has no tag, no picture and no formula, and its code is written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
  pub source: String,
  pub names_without_address: Vec<String>,
  pub codes: Arc<[Code]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
  pub number: usize,
  pub language: String,
  pub text: String,
}

/// `codes` is how many blocks of code stand before it in the reply.
pub(crate) fn written(source: &str, defined: &Defined, codes: usize) -> Written {
  let mut text = source.to_owned();
  for _ in 0..ROUNDS {
    let mut round = Round::of(&text, defined);
    round.read();
    if round.has_tags {
      text = round.edits.made(&text);
      continue;
    }
    round.quiet_fences();
    let codes = round.codes.drain(..).enumerate().map(|(number, code)| Code {
      number: codes + number,
      language: code.language,
      text: code.text.trim_end_matches('\n').to_owned(),
    });
    let codes = codes.collect();
    return Written {
      source: round.names() + &round.edits.made(&text),
      names_without_address: round.lacks,
      codes,
    };
  }
  Written {
    source: as_written(source),
    ..Written::default()
  }
}

struct Round<'a> {
  source: &'a str,
  defined: &'a Defined,
  edits: Edits,
  has_tags: bool,
  lacks: Vec<String>,
  names: BTreeMap<String, String>,
  codes: Vec<Fenced>,
}

struct Fenced {
  said: Range<usize>,
  language: String,
  text: String,
}

#[derive(Default)]
struct Words {
  range: Range<usize>,
  deep: usize,
  text: String,
}

impl<'a> Round<'a> {
  fn of(source: &'a str, defined: &'a Defined) -> Self {
    Self {
      source,
      defined,
      edits: Edits::default(),
      has_tags: false,
      lacks: Vec::new(),
      names: BTreeMap::new(),
      codes: Vec::new(),
    }
  }

  fn read(&mut self) {
    let (defined, source) = (self.defined, self.source);
    let (mut lacks, mut names) = (Vec::new(), BTreeMap::new());
    let mut address_of = |link: BrokenLink<'_>| {
      let name = key(&link.reference);
      let Some(address) = defined.0.get(&name) else {
        lacks.push(name);
        return None;
      };
      names.insert(link.reference.to_string(), address.clone());
      Some((address.clone().into(), "".into()))
    };
    let parser = Parser::new_with_broken_link_callback(source, options(), Some(&mut address_of));
    // Each open tag ends there at the latest what stands in it.
    let mut ends: Vec<usize> = Vec::new();
    let mut picture: Option<Words> = None;
    let mut code: Option<Fenced> = None;
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut links = 0;
    let (mut notes, mut noted) = (Vec::new(), Vec::new());
    for (event, range) in parser.into_offset_iter() {
      if let Some(words) = &mut picture {
        if words.ends_with(&event) {
          self.edits.put(words.range.clone(), words.shown());
          picture = None;
        }
        continue;
      }
      match event {
        Event::Start(Tag::Image { .. }) => {
          self.has_tags = true;
          picture = Some(Words {
            range,
            ..Words::default()
          });
        }
        Event::Start(tag) => {
          ends.push(range.end);
          match tag {
            Tag::Link { .. } => links += 1,
            Tag::CodeBlock(kind) => {
              let (said, language) = match kind {
                CodeBlockKind::Fenced(said) => (self.said_by_fence(range), written_out(first_word(&said)).into_owned()),
                CodeBlockKind::Indented => (range.start..range.start, String::new()),
              };
              code = Some(Fenced {
                said,
                language,
                text: String::new(),
              });
            }
            Tag::HtmlBlock => self.has_tags = true,
            Tag::FootnoteDefinition(name) => notes.push((name, range.start)),
            _ => {}
          }
        }
        Event::End(tag) => {
          ends.pop();
          match tag {
            TagEnd::Link => links -= 1,
            TagEnd::CodeBlock => self.codes.extend(code.take()),
            TagEnd::HtmlBlock => self.tags(range, &mem::take(&mut lines)),
            _ => {}
          }
        }
        Event::Text(text) if code.is_some() => {
          if let Some(code) = &mut code {
            code.text += &written_out(&text);
          }
          self.edits.put(range.clone(), written_out(&source[range]));
        }
        Event::Text(_) if links == 0 => {
          let most = ends.last().copied().unwrap_or(source.len());
          self.addresses(range, most);
        }
        Event::Code(_) => self.edits.put(range.clone(), written_out(&source[range])),
        Event::Html(_) => lines.push(range),
        Event::InlineHtml(tag) => {
          self.has_tags = true;
          self.edits.put(range, escaped(&tag.replace('\n', " ")));
        }
        Event::InlineMath(sum) => {
          self.has_tags = true;
          self.edits.put(range, as_written(&format!("${sum}$")));
        }
        Event::DisplayMath(sum) => {
          self.has_tags = true;
          self.edits.put(range, as_written(&format!("$${sum}$$")));
        }
        Event::FootnoteReference(name) => noted.push(name),
        _ => {}
      }
    }
    // lurq leaves out a note that nothing in the same text refers to.
    for (name, at) in notes {
      if !noted.contains(&name) {
        self.edits.put(at..at, "\\");
      }
    }
    (self.lacks, self.names) = (lacks, names);
  }

  fn said_by_fence(&self, block: Range<usize>) -> Range<usize> {
    let line = self.source[block.clone()].lines().next().unwrap_or_default();
    let marks = line.len() - line.trim_start_matches(['`', '~']).len();
    block.start + marks..block.start + line.len()
  }

  /// lurq puts what a fence says into what is copied, and `sh` before a command would run a shell. It stays only where the
  /// same code stands twice and nothing else tells which of the two is meant.
  fn quiet_fences(&mut self) {
    for (at, code) in self.codes.iter().enumerate() {
      let mut before = self.codes[..at].iter();
      let is_other = before.any(|before| before.text == code.text && before.language != code.language);
      let said = if is_other {
        escaped(&code.language)
      } else {
        String::new()
      };
      self.edits.put(code.said.clone(), said);
    }
  }

  fn before_in_line(&self, at: usize) -> &'a str {
    &self.source[line_of(self.source, at)..at]
  }

  /// Lines that begin with a tag become a paragraph of their own, and what stands between them is Markdown again.
  fn tags(&mut self, block: Range<usize>, lines: &[Range<usize>]) {
    let source = self.source;
    let start = |at: usize| line_of(source, at);
    let begins = self.before_in_line(block.start);
    let empty = begins.replace(|char| char != '>', " ").trim_end().to_owned() + "\n";
    let begins_a_line = begins.chars().all(|char| char == '>' || char.is_whitespace());
    if start(block.start) > 0 && begins_a_line {
      self.edits.put(start(block.start)..start(block.start), &*empty);
    }
    let words = |line: &Range<usize>| source[line.clone()].trim();
    let first = lines.first().map(words).unwrap_or_default().to_lowercase();
    let is_raw = RAW.iter().any(|raw| first.starts_with(raw));
    let mut fence: Option<&str> = None;
    let mut was_tag = true;
    for line in lines {
      let words = words(line);
      let marks = &words[..words.len() - words.trim_start_matches(['`', '~']).len()];
      let is_fence = marks.len() >= 3;
      let is_tag = is_raw || fence.is_none() && words.starts_with('<');
      if is_tag != was_tag && fence.is_none() {
        self.edits.put(start(line.start)..start(line.start), &*empty);
      }
      was_tag = is_tag;
      if is_tag {
        let tag = if is_raw {
          words.len()
        } else {
          words.find('>').map_or(words.len(), |at| at + 1)
        };
        let ends = match (words.is_empty(), source[line.clone()].ends_with('\n')) {
          (false, true) => "  \n",
          (true, true) => "\n",
          (_, false) => "",
        };
        self
          .edits
          .put(line.clone(), escaped(&words[..tag]) + &words[tag..] + ends);
      } else if is_fence {
        fence = match fence {
          Some(open) if marks.starts_with(open) => None,
          Some(open) => Some(open),
          None => Some(marks),
        };
      }
    }
    if source[..block.end].ends_with('\n') && block.end < source.len() {
      self.edits.put(block.end..block.end, empty);
    }
  }

  /// Until `most`, for what looks like Markdown in an address has parted the text of it.
  fn addresses(&mut self, text: Range<usize>, most: usize) {
    let source = self.source;
    let mut from = text.start.max(self.edits.done);
    while let Some(at) = source
      .get(from..text.end)
      .and_then(|rest| rest.find("://"))
      .map(|at| from + at)
    {
      from = at + 3;
      let scheme = source[..at].bytes().rev().take_while(u8::is_ascii_alphabetic).count();
      let begin = at - scheme;
      if begin < text.start || source[..begin].ends_with(|char: char| char.is_alphanumeric()) {
        continue;
      }
      if let Some((address, length)) = leads::begins_with(&source[begin..most]) {
        from = begin + length;
        self.edits.put(begin..from, format!("<{address}>"));
      }
    }
  }

  fn names(&self) -> String {
    let mut names = String::new();
    for (name, address) in &self.names {
      let address = address
        .replace(['\n', '\r'], "")
        .replace('\\', "\\\\")
        .replace('<', "\\<")
        .replace('>', "\\>");
      names += &format!("[{name}]: <{address}>\n");
    }
    if !names.is_empty() {
      names.push('\n');
    }
    names
  }
}

impl Words {
  fn ends_with(&mut self, event: &Event<'_>) -> bool {
    match event {
      Event::Start(Tag::Image { .. }) => self.deep += 1,
      Event::End(TagEnd::Image) if self.deep == 0 => return true,
      Event::End(TagEnd::Image) => self.deep -= 1,
      Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) | Event::InlineMath(text) => {
        self.text.push_str(text);
      }
      Event::SoftBreak | Event::HardBreak => self.text.push(' '),
      _ => {}
    }
    false
  }

  fn shown(&self) -> String {
    match self.text.trim() {
      "" => "Picture".to_owned(),
      words => escaped(&words.replace('\n', " ")),
    }
  }
}

#[derive(Default)]
struct Edits {
  made: Vec<(Range<usize>, String)>,
  done: usize,
}

impl Edits {
  fn put(&mut self, range: Range<usize>, text: impl Into<String>) {
    self.done = self.done.max(range.end);
    self.made.push((range, text.into()));
  }

  fn made(&mut self, source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut taken = 0;
    self.made.sort_by_key(|(range, _)| range.start);
    for (range, put) in self.made.drain(..) {
      if range.start < taken {
        continue;
      }
      text.push_str(&source[taken..range.start]);
      text.push_str(&put);
      taken = range.end;
    }
    text.push_str(&source[taken..]);
    text
  }
}

pub(crate) fn line_of(text: &str, at: usize) -> usize {
  text[..at].rfind('\n').map_or(0, |at| at + 1)
}

fn first_word(text: &str) -> &str {
  text.split_whitespace().next().unwrap_or_default()
}

fn escaped(text: &str) -> String {
  let mut escaped = String::with_capacity(text.len() * 2);
  for char in text.chars() {
    if char.is_ascii_punctuation() {
      escaped.push('\\');
    }
    escaped.push(char);
  }
  escaped
}

/// Each line stays a line. The room before it goes, for with much of it the line would be code.
fn as_written(text: &str) -> String {
  let mut written = String::with_capacity(text.len() * 2);
  for line in text.split_inclusive('\n') {
    let words = line.trim();
    written += &escaped(words);
    if line.ends_with('\n') {
      written += if words.is_empty() { "\n" } else { "  \n" };
    }
  }
  written
}
