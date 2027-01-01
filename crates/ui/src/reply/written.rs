use std::borrow::Cow;
use std::collections::BTreeMap;
use std::mem;
use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, LinkType, OffsetIter, Options, Parser, Tag, TagEnd};
use simpleharness_link::visible::written_out;

use super::leads::{addresses, sign_behind};
use super::meant::meant;

/// Each round reads what the one before has written. No agent writes so many tags into each other.
const ROUNDS: usize = 8;

const TAGS_WITHOUT_MARKDOWN: [&str; 6] = ["<pre", "<script", "<style", "<textarea", "<!", "<?"];

/// All that lurq reads but formulas: what stands between two dollars is Markdown as well.
fn options() -> Options {
  Options::ENABLE_TABLES
    | Options::ENABLE_STRIKETHROUGH
    | Options::ENABLE_TASKLISTS
    | Options::ENABLE_FOOTNOTES
    | Options::ENABLE_GFM
}

pub(crate) fn read(source: &str) -> OffsetIter<'_> {
  Parser::new_ext(source, options()).into_offset_iter()
}

/// lurq loads a picture, from another computer as well, and shows neither a tag nor a formula as it is written.
fn can_be_given_to_lurq(text: &str) -> bool {
  let mut events = Parser::new_ext(text, options() | Options::ENABLE_MATH);
  !events.any(|event| {
    matches!(
      event,
      Event::Start(Tag::Image { .. } | Tag::HtmlBlock)
        | Event::Html(_)
        | Event::InlineHtml(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_)
    )
  })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressesByName(BTreeMap<String, String>);

impl AddressesByName {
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
  let words: Vec<_> = name.split_whitespace().collect();
  // A dollar is escaped in the name of a link as well, but not where the name is given its address.
  words.join(" ").to_lowercase().replace("\\$", "$")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
  pub source: String,
  pub names_without_address: Vec<String>,
  pub codes_before: usize,
  pub codes: Arc<[Code]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
  pub language: String,
  pub text: String,
}

/// What a text has besides itself.
#[derive(Clone, Copy)]
pub struct Shows<'a> {
  pub unnamed_picture: &'a str,
  /// A sign behind each address, which opens it beside the talk.
  pub pages_beside: bool,
}

pub(crate) fn written(
  source: &str,
  meant_text: &str,
  defined: &AddressesByName,
  codes_before: usize,
  shows: Shows<'_>,
) -> Written {
  let mut text = meant_text.to_owned();
  for _ in 0..ROUNDS {
    let mut round = Round::of(&text, defined, shows);
    round.read();
    let next = round.names() + &round.edits.made(&text);
    // Whatever was changed can have made something else of the text around it.
    if next != text {
      text = meant(&next, false).text.into_owned();
      continue;
    }
    let source = round.last.made(&text);
    if !can_be_given_to_lurq(&source) {
      break;
    }
    return Written {
      source,
      names_without_address: round.lacks,
      codes_before,
      codes: round.codes.into(),
    };
  }
  Written {
    source: as_written(source),
    codes_before,
    ..Written::default()
  }
}

struct Round<'a> {
  source: &'a str,
  defined: &'a AddressesByName,
  shows: Shows<'a>,
  edits: Edits,
  /// Once no round changes anything any more, or each would do it again.
  last: Edits,
  lacks: Vec<String>,
  names: BTreeMap<String, String>,
  codes: Vec<Code>,
}

#[derive(Default)]
struct Words {
  range: Range<usize>,
  deep: usize,
  text: String,
}

impl<'a> Round<'a> {
  fn of(source: &'a str, defined: &'a AddressesByName, shows: Shows<'a>) -> Self {
    Self {
      source,
      defined,
      shows,
      edits: Edits::default(),
      last: Edits::default(),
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
    let mut ends_of_open_tags: Vec<usize> = Vec::new();
    let mut picture: Option<Words> = None;
    let mut code: Option<Code> = None;
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut links: Vec<(LinkType, String)> = Vec::new();
    let mut read_until = 0;
    let mut scanned = 0;
    for (event, range) in parser.into_offset_iter() {
      let is_start = matches!(event, Event::Start(_));
      let words_end = mem::replace(&mut read_until, if is_start { range.start } else { range.end });
      if let Some(words) = &mut picture {
        if words.ends_with(&event) {
          self
            .edits
            .put(words.range.clone(), words.shown_or(self.shows.unnamed_picture));
          picture = None;
        }
        continue;
      }
      match event {
        Event::Start(Tag::Image { .. }) => {
          picture = Some(Words {
            range,
            ..Words::default()
          });
        }
        Event::Start(tag) => {
          ends_of_open_tags.push(range.end);
          match tag {
            Tag::Link {
              link_type, dest_url, ..
            } => links.push((link_type, dest_url.into_string())),
            Tag::CodeBlock(kind) => {
              let language = match &kind {
                CodeBlockKind::Fenced(said) => {
                  self.quiet_fence(range);
                  said.split_whitespace().next().unwrap_or_default()
                }
                CodeBlockKind::Indented => "",
              };
              code = Some(Code {
                language: written_out(language).into_owned(),
                text: String::new(),
              });
            }
            _ => {}
          }
        }
        Event::End(tag) => {
          ends_of_open_tags.pop();
          match tag {
            TagEnd::Link => {
              let Some((link, address)) = links.pop() else { continue };
              if !is_address(link) {
                self.dollars(words_end..range.end);
              }
              if self.shows.pages_beside
                && let Some(sign) = sign_behind(&address)
              {
                self.last.put(range.end..range.end, sign);
              }
            }
            TagEnd::CodeBlock => {
              if let Some(mut code) = code.take() {
                code.text.truncate(code.text.trim_end_matches('\n').len());
                self.codes.push(code);
              }
            }
            TagEnd::HtmlBlock => self.part_tags_from_markdown(range, &mem::take(&mut lines)),
            _ => {}
          }
        }
        Event::Text(text) if code.is_some() => {
          if let Some(code) = &mut code {
            code.text += &written_out(&text);
          }
          self.write_out(range);
        }
        Event::Text(_) => {
          if links.is_empty() {
            let most = ends_of_open_tags.last().copied().unwrap_or(source.len());
            // An address can extend beyond the Markdown text event that started it.
            scanned = scanned.max(self.edits.done);
            for (at, plain, _) in addresses(source, range.clone(), &mut scanned, most, true) {
              self.edits.put(at, format!("<{plain}>"));
            }
          }
          if !links.last().is_some_and(|(link, _)| is_address(*link)) {
            self.dollars(range);
          }
        }
        Event::Code(_) => self.write_out(range),
        Event::Html(_) => lines.push(range),
        Event::InlineHtml(tag) => {
          self.edits.put(range, escaped(&tag.replace('\n', " ")));
        }
        _ => {}
      }
    }
    (self.lacks, self.names) = (lacks, names);
  }

  /// lurq puts what a fence says into what is copied, and `sh` before a command would run a shell.
  fn quiet_fence(&mut self, block: Range<usize>) {
    let line = self.source[block.clone()].lines().next().unwrap_or_default();
    let marks = line.len() - line.trim_start_matches(['`', '~']).len();
    self.last.put(block.start + marks..block.start + line.len(), "");
  }

  fn write_out(&mut self, code: Range<usize>) {
    if let Cow::Owned(shown) = written_out(&self.source[code.clone()]) {
      self.edits.put(code, shown);
    }
  }

  /// For lurq a formula can also end in a link or in code, so that no dollar may begin one.
  fn dollars(&mut self, text: Range<usize>) {
    for (at, _) in self.source[text.clone()].match_indices('$') {
      let at = text.start + at;
      if !is_escaped(self.source, at) {
        self.edits.put(at..at, "\\");
      }
    }
  }

  fn before_in_line(&self, at: usize) -> &'a str {
    &self.source[line_of(self.source, at)..at]
  }

  fn part_tags_from_markdown(&mut self, block: Range<usize>, lines: &[Range<usize>]) {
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
    let is_raw = TAGS_WITHOUT_MARKDOWN.iter().any(|raw| first.starts_with(raw));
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
      Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) => {
        self.text.push_str(text);
      }
      Event::SoftBreak | Event::HardBreak => self.text.push(' '),
      _ => {}
    }
    false
  }

  fn shown_or(&self, unnamed: &str) -> String {
    match self.text.trim() {
      "" => escaped(unnamed),
      words => escaped(&words.replace('\n', " ")),
    }
  }
}

#[derive(Default)]
pub(crate) struct Edits {
  made: Vec<(Range<usize>, String)>,
  done: usize,
}

impl Edits {
  pub fn put(&mut self, range: Range<usize>, text: impl Into<String>) {
    self.done = self.done.max(range.end);
    self.made.push((range, text.into()));
  }

  pub fn is_empty(&self) -> bool {
    self.made.is_empty()
  }

  pub fn len(&self) -> usize {
    self.made.len()
  }

  pub fn truncate(&mut self, len: usize) {
    self.made.truncate(len);
  }

  pub fn made(&mut self, source: &str) -> String {
    self.made_of(source, 0..source.len())
  }

  /// Nothing outside of `part` may have been changed.
  fn made_of(&mut self, source: &str, part: Range<usize>) -> String {
    let mut text = String::with_capacity(part.len());
    let mut taken = part.start;
    self.made.sort_by_key(|(range, _)| range.start);
    for (range, put) in self.made.drain(..) {
      if range.start < taken {
        continue;
      }
      text.push_str(&source[taken..range.start]);
      text.push_str(&put);
      taken = range.end;
    }
    text.push_str(&source[taken..part.end]);
    text
  }
}

pub(crate) fn line_of(text: &str, at: usize) -> usize {
  text[..at].rfind('\n').map_or(0, |at| at + 1)
}

pub(crate) fn is_escaped(text: &str, at: usize) -> bool {
  let before = &text[..at];
  (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
}

pub(crate) fn is_block(tag: &Tag<'_>) -> bool {
  let is_in_a_line = matches!(
    tag,
    Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
  );
  !is_in_a_line
}

fn is_address(link: LinkType) -> bool {
  matches!(link, LinkType::Autolink | LinkType::Email)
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

/// With much room before it a line would be code. What was code is not known any more, so all of it is written out.
fn as_written(text: &str) -> String {
  let mut written = String::with_capacity(text.len() * 2);
  for line in text.split_inclusive('\n') {
    let words = line.trim();
    written += &escaped(&written_out(words));
    if line.ends_with('\n') {
      written += if words.is_empty() { "\n" } else { "  \n" };
    }
  }
  written
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Illustration {
  pub name: String,
  pub address: String,
}

pub(super) enum Section {
  Text(Written),
  Pictures(Vec<Illustration>),
}

pub(super) fn illustrated(source: &str, defined: &AddressesByName, codes: usize, shows: Shows<'_>) -> Vec<Section> {
  let resolve = |link: BrokenLink<'_>| Some((defined.0.get(&key(&link.reference))?.clone().into(), "".into()));
  let parser = Parser::new_with_broken_link_callback(source, options(), Some(resolve));
  let mut sections = Sections {
    source,
    defined,
    codes,
    shows,
    begins: 0,
    edits: Edits::default(),
    made: Vec::new(),
  };
  let (mut deep, mut links) = (0, 0);
  let mut block = Block::default();
  let mut current: Option<(Words, String)> = None;
  for (event, range) in parser.into_offset_iter() {
    if let Some((words, _)) = &mut current {
      if words.ends_with(&event)
        && let Some((words, address)) = current.take()
      {
        let name = match words.text.trim() {
          "" => shows.unnamed_picture.to_owned(),
          name => name.replace('\n', " "),
        };
        block.pictures.push(Found {
          range: words.range,
          shows: Illustration { name, address },
          is_in_link: links > 0,
          is_marked: deep > 1,
        });
      }
      continue;
    }
    match event {
      Event::Start(Tag::Image { dest_url, .. }) => {
        let words = Words {
          range,
          ..Words::default()
        };
        current = Some((words, dest_url.into_string()));
      }
      Event::Start(tag) => {
        if deep == 0 {
          block = Block {
            begins: range.start,
            is_paragraph: matches!(tag, Tag::Paragraph),
            ..Block::default()
          };
        }
        let is_link = matches!(tag, Tag::Link { .. });
        links += usize::from(is_link);
        block.has_words |= is_link || matches!(tag, Tag::CodeBlock(_));
        deep += 1;
      }
      Event::End(tag) => {
        links -= usize::from(matches!(tag, TagEnd::Link));
        deep -= 1;
        if deep == 0 {
          sections.add(mem::take(&mut block), range.end);
        }
      }
      Event::SoftBreak | Event::HardBreak => {}
      Event::Text(text) => block.has_words |= !text.trim().is_empty(),
      _ => block.has_words = true,
    }
  }
  if !sections.made.is_empty() {
    sections.text_until(source.len());
  }
  sections.made
}

#[derive(Default)]
struct Block {
  begins: usize,
  is_paragraph: bool,
  has_words: bool,
  pictures: Vec<Found>,
}

struct Found {
  range: Range<usize>,
  shows: Illustration,
  is_in_link: bool,
  /// Within bold words or a list, which cannot be cut in two.
  is_marked: bool,
}

struct Sections<'a> {
  source: &'a str,
  defined: &'a AddressesByName,
  codes: usize,
  shows: Shows<'a>,
  begins: usize,
  edits: Edits,
  made: Vec<Section>,
}

impl Sections<'_> {
  fn add(&mut self, block: Block, ends: usize) {
    if block.pictures.is_empty() {
      return;
    }
    if !block.has_words {
      self.text_until(block.begins);
      self.begins = ends;
      self.pictures(block.pictures.into_iter().map(|found| found.shows).collect());
      return;
    }
    let source = self.source;
    let alone = alone_in_their_lines(&source[..ends], &block);
    let mut below = Vec::new();
    for (found, is_alone) in block.pictures.into_iter().zip(alone) {
      let Range { start, end } = found.range;
      if is_alone {
        self.text_until(start);
        let rest = &source[end..ends];
        let rest = rest.strip_prefix('\\').unwrap_or(rest).trim_start();
        self.begins = ends - rest.len();
        below.push(found.shows);
        self.pictures(mem::take(&mut below));
        continue;
      }
      let is_said =
        !found.is_in_link && plain_end(&source[self.begins.max(block.begins)..start]) == plain_end(&found.shows.name);
      let name = match is_said {
        true => String::new(),
        false => escaped(&found.shows.name),
      };
      self.edits.put(start..end, name);
      below.push(found.shows);
    }
    self.text_until(ends);
    self.pictures(below);
  }

  fn text_until(&mut self, end: usize) {
    let text = self.edits.made_of(self.source, self.begins..end);
    self.begins = end;
    // What broke the line before a picture would be a character of its own at the end.
    let whole = text.trim_end();
    let text = match whole.strip_suffix('\\') {
      Some(before) if !is_escaped(whole, before.len()) => before,
      _ => &*text,
    };
    if text.trim().is_empty() {
      return;
    }
    let safe = written(text, text, self.defined, self.codes, self.shows);
    if read(&safe.source).next().is_some() {
      self.codes += safe.codes.len();
      self.made.push(Section::Text(safe));
    }
  }

  fn pictures(&mut self, mut more: Vec<Illustration>) {
    match self.made.last_mut() {
      _ if more.is_empty() => {}
      Some(Section::Pictures(before)) => before.append(&mut more),
      _ => self.made.push(Section::Pictures(more)),
    }
  }
}

fn alone_in_their_lines(source: &str, block: &Block) -> Vec<bool> {
  let pictures = &block.pictures;
  let mut alone: Vec<bool> = pictures
    .iter()
    .map(|found| block.is_paragraph && !found.is_marked)
    .collect();
  let mut is_free = true;
  let mut ends = block.begins;
  for (found, alone) in pictures.iter().zip(&mut alone) {
    let between = &source[ends..found.range.start];
    is_free = match between.rsplit_once('\n') {
      Some((_, line)) => line.trim().is_empty(),
      None => is_free && between.trim().is_empty(),
    };
    *alone &= is_free;
    ends = found.range.end;
  }
  let mut is_free = true;
  let mut begins = source.len();
  for (found, alone) in pictures.iter().zip(&mut alone).rev() {
    let between = &source[found.range.end..begins];
    is_free = match between.split_once('\n') {
      Some((line, _)) => matches!(line.trim(), "" | "\\"),
      None => is_free && between.trim().is_empty(),
    };
    *alone &= is_free;
    begins = found.range.start;
  }
  alone
}

pub(super) fn plain_end(text: &str) -> String {
  let line = text
    .lines()
    .rev()
    .find(|line| !line.trim().is_empty())
    .unwrap_or_default();
  let words: String = line.chars().filter(|char| !"*_#\\`~|>:".contains(*char)).collect();
  let words = words.trim();
  let number = words.trim_start_matches(|char: char| char.is_ascii_digit());
  let after_number = number.strip_prefix(['.', ')']).filter(|_| number.len() < words.len());
  let after = after_number.or_else(|| words.strip_prefix(['-', '+']));
  let after = after.and_then(|rest| rest.strip_prefix(' '));
  after.unwrap_or(words).trim().to_lowercase()
}
