use std::ops::Range;
use std::sync::Arc;

use simpleharness_link::approval::{FileChange, Part};
use simpleharness_link::changes::Lines;
use simpleharness_link::diff;

use crate::code::{Ends, Item, Line, Note, Place, Sign, parts, text_of};
use crate::theme::Space;

const AROUND: usize = 3;

#[derive(Clone)]
pub(super) struct Wanted {
  pub(super) change: Arc<FileChange>,
  pub(super) moved_from: Option<Arc<str>>,
  pub(super) is_proposed: bool,
}

impl PartialEq for Wanted {
  fn eq(&self, other: &Self) -> bool {
    let is_same = Arc::ptr_eq(&self.change, &other.change) || self.change == other.change;
    is_same && self.moved_from == other.moved_from && self.is_proposed == other.is_proposed
  }
}

pub(super) struct Compared {
  pub(super) wanted: Wanted,
  pub(super) lines: Option<Lines>,
  blocks: Vec<Block>,
  before: Vec<usize>,
  after: Vec<usize>,
}

enum Block {
  Note(Note),
  Same(Same),
  /// Only what is not near a change.
  Folded(Same),
  Removed(Range<usize>),
  Added(Range<usize>),
}

#[derive(Clone, Copy)]
struct Same {
  before: usize,
  after: usize,
  many: usize,
}

#[derive(Clone, Default)]
pub(super) struct Opened {
  /// Lines of the text before: that one stays while an agent goes on changing the file.
  folded: Vec<Range<usize>>,
  lines: Vec<(Sign, usize)>,
}

impl Opened {
  pub(super) fn open(&mut self, place: &Place) {
    match place {
      Place::Folded(lines) => self.folded.push(lines.clone()),
      Place::Line(sign, at) => self.lines.push((*sign, *at)),
    }
  }

  fn has(&self, same: Same) -> bool {
    let lines = same.before..same.before + same.many;
    self
      .folded
      .iter()
      .any(|open| open.start < lines.end && lines.start < open.end)
  }
}

impl Compared {
  pub(super) fn source(wanted: Wanted) -> Self {
    let text = whole(&wanted.change.after).unwrap_or_default();
    let after = begins(text);
    let block = match left_out(&wanted.change.after) {
      Some(bytes) => Block::Note(Note::LeftOut { bytes }),
      None if text.is_empty() => Block::Note(Note::EmptyFile),
      None => Block::Same(Same {
        before: 0,
        after: 0,
        many: after.len() - 1,
      }),
    };
    Self {
      wanted,
      lines: None,
      blocks: vec![block],
      before: vec![0],
      after,
    }
  }

  pub(super) fn of(wanted: Wanted) -> Self {
    let change = wanted.change.clone();
    let (before, after) = (whole(&change.before), whole(&change.after));
    let is_left_out = left_out(&change.before).or(left_out(&change.after)).is_some();
    let mut blocks: Vec<Block> = about(&wanted, before, after).into_iter().map(Block::Note).collect();
    let mut lines = None;
    if is_left_out {
      // There is nothing to compare the other one with.
      blocks.push(Block::Same(Same {
        before: 0,
        after: 0,
        many: count(before.or(after).unwrap_or_default()),
      }));
    } else {
      let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());
      let compared = diff::compare(before, after);
      blocks.extend(line_ends(before, after, &compared.changes).map(Block::Note));
      blocks.extend(folded(&compared.changes, count(before)));
      lines = Some(compared.lines);
    }
    Self {
      lines,
      blocks,
      before: begins(before.unwrap_or_default()),
      after: begins(after.unwrap_or_default()),
      wanted,
    }
  }

  pub(super) fn is_of(&self, wanted: &Wanted) -> bool {
    self.wanted.change.path == wanted.change.path
  }

  pub(super) fn texts_by_side(&self) -> [&str; 2] {
    let change = &self.wanted.change;
    [&change.before, &change.after].map(|part| whole(part).unwrap_or_default())
  }

  pub(super) fn names_by_side(&self) -> [&str; 2] {
    let path = &*self.wanted.change.path;
    [self.wanted.moved_from.as_deref().unwrap_or(path), path]
  }

  pub(super) fn side(&self, sign: Sign) -> usize {
    let is_before = match sign {
      Sign::Removed => true,
      Sign::Added => false,
      Sign::Same => whole(&self.wanted.change.after).is_none(),
    };
    usize::from(!is_before)
  }

  /// And whether a line of them is cut.
  pub(super) fn items(&self, opened: &Opened) -> (Vec<Item>, bool) {
    let mut items = Items {
      of: self,
      opened,
      items: vec![Item::Edge("top", Space::Sm)],
      notes: 0,
      has_cut: false,
    };
    for block in &self.blocks {
      match block {
        Block::Note(about) => items.note(about.clone(), false),
        Block::Folded(same) if !opened.has(*same) => {
          items.items.push(Item::Folded(same.before..same.before + same.many));
        }
        Block::Same(same) | Block::Folded(same) => {
          for at in 0..same.many {
            items.line(Sign::Same, same.before + at, same.after + at);
          }
        }
        Block::Removed(lines) => lines.clone().for_each(|at| items.line(Sign::Removed, at, at)),
        Block::Added(lines) => lines.clone().for_each(|at| items.line(Sign::Added, at, at)),
      }
    }
    items.items.push(Item::Edge("bottom", Space::Sm));
    (items.items, items.has_cut)
  }
}

struct Items<'c> {
  of: &'c Compared,
  opened: &'c Opened,
  items: Vec<Item>,
  notes: usize,
  has_cut: bool,
}

impl Items<'_> {
  fn note(&mut self, about: Note, is_of_line: bool) {
    self.items.push(Item::Note {
      number: self.notes,
      is_of_line,
      about,
    });
    self.notes += 1;
  }

  fn line(&mut self, sign: Sign, known_by: usize, at: usize) {
    let side = self.of.side(sign);
    let (begins, text) = ([&self.of.before, &self.of.after][side], self.of.texts_by_side()[side]);
    let raw = &text[begins[at]..begins[at + 1]];
    let line = text_of(raw);
    let bytes = begins[at]..begins[at] + line.len();
    let mut cut = Line::cut(text, sign, known_by, at, bytes);
    if cut.missing == 0 {
      self.items.push(Item::Line(cut));
    } else if self.opened.lines.contains(&(sign, at)) {
      let from = begins[at];
      let parts = parts(line).into_iter().enumerate().map(|(part, bytes)| Line {
        bytes: from + bytes.start..from + bytes.end,
        part,
        missing: 0,
        ..cut.clone()
      });
      self.items.extend(parts.map(Item::Line));
    } else {
      cut.opens = self.of.wanted.is_proposed;
      self.has_cut = true;
      self.items.push(Item::Line(cut));
    }
    if line.len() == raw.len() {
      self.note(Note::NoNewlineAtEnd, true);
    }
  }
}

fn whole(part: &Option<Part<String>>) -> Option<&str> {
  match part {
    Some(Part::Whole(text)) => Some(text),
    _ => None,
  }
}

fn left_out(part: &Option<Part<String>>) -> Option<u64> {
  match part {
    Some(Part::LeftOut { bytes }) => Some(*bytes),
    _ => None,
  }
}

fn count(text: &str) -> usize {
  text.split_inclusive('\n').count()
}

/// The end of the text is the last of them.
fn begins(text: &str) -> Vec<usize> {
  let mut begins = vec![0];
  begins.extend(text.split_inclusive('\n').scan(0, |at, line| {
    *at += line.len();
    Some(*at)
  }));
  begins
}

fn folded(changes: &[diff::Change], many: usize) -> Vec<Block> {
  let mut blocks = Vec::new();
  let (mut before, mut after) = (0, 0);
  for (number, change) in changes.iter().enumerate() {
    let same = Same {
      before,
      after,
      many: change.before.start - before,
    };
    between(&mut blocks, same, number > 0, true);
    blocks.push(Block::Removed(change.before.clone()));
    blocks.push(Block::Added(change.after.clone()));
    (before, after) = (change.before.end, change.after.end);
  }
  let same = Same {
    before,
    after,
    many: many - before,
  };
  between(&mut blocks, same, !changes.is_empty(), false);
  blocks
}

fn between(blocks: &mut Vec<Block>, same: Same, comes_after: bool, comes_before: bool) {
  let near = |is_near: bool, many: usize| if is_near { many.min(AROUND) } else { 0 };
  let first = near(comes_after, same.many);
  let last = near(comes_before, same.many - first);
  let folded = same.many - first - last;
  let piece = |from: usize, many: usize| Same {
    before: same.before + from,
    after: same.after + from,
    many,
  };
  if folded == 0 {
    blocks.push(Block::Same(same));
    return;
  }
  blocks.push(Block::Same(piece(0, first)));
  blocks.push(Block::Folded(piece(first, folded)));
  blocks.push(Block::Same(piece(first + folded, last)));
}

fn about(wanted: &Wanted, before: Option<&str>, after: Option<&str>) -> Vec<Note> {
  let change = &wanted.change;
  let is_empty = |text: Option<&str>| text == Some("");
  let mut about = Vec::new();
  if let Some(from) = &wanted.moved_from {
    about.push(Note::MovedFrom(from.clone()));
  }
  match (&change.before, &change.after) {
    (None, Some(_)) => about.push(Note::New {
      is_empty: is_empty(after),
    }),
    (Some(_), None) => about.push(Note::Deleted {
      is_empty: is_empty(before),
    }),
    _ => {}
  }
  let is_there = change.before.is_some() && change.after.is_some();
  match (left_out(&change.before), left_out(&change.after)) {
    (Some(before), Some(now)) => about.push(Note::BothLeftOut { before, now }),
    (Some(bytes), None) if is_there => about.push(Note::LeftOutBefore { bytes }),
    (None, Some(bytes)) if is_there => about.push(Note::LeftOutNow { bytes }),
    (Some(bytes), None) | (None, Some(bytes)) => about.push(Note::LeftOut { bytes }),
    (None, None) => {}
  }
  if before.is_some() && before == after && wanted.moved_from.is_none() {
    about.push(Note::NothingChanged);
  }
  about
}

/// Two lines that are the same but for their ends look the same as well.
fn line_ends(before: &str, after: &str, changes: &[diff::Change]) -> Option<Note> {
  let (was, is) = (ends(before)?, ends(after)?);
  if was != is {
    return Some(Note::OtherLineEnds { was, is });
  }
  if was != Ends::Mixed {
    return None;
  }
  let (before, after): (Vec<&str>, Vec<&str>) = (
    before.split_inclusive('\n').collect(),
    after.split_inclusive('\n').collect(),
  );
  let other = |change: &diff::Change| other_ends(&before[change.before.clone()], &after[change.after.clone()]);
  let lines = changes.iter().map(other).sum();
  (lines > 0).then_some(Note::OtherLineEndsIn { lines })
}

/// The last line of a text can have no end, which is said with that line and not counted here.
fn other_ends(before: &[&str], after: &[&str]) -> usize {
  let [was, is] = [before, after].map(|lines| lines.iter().flat_map(|line| [text_of(line), "\n"]).collect::<String>());
  let blocks = folded(&diff::compare(&was, &is).changes, before.len());
  let pairs = blocks.iter().flat_map(|block| match block {
    Block::Same(same) | Block::Folded(same) => (0..same.many).map(|at| (same.before + at, same.after + at)).collect(),
    _ => Vec::new(),
  });
  pairs
    .map(|(was, is)| (before[was], after[is]))
    .filter(|(was, is)| was != is && was.ends_with('\n') && is.ends_with('\n'))
    .count()
}

fn ends(text: &str) -> Option<Ends> {
  let all = text.matches('\n').count();
  let windows = text.matches("\r\n").count();
  match (all, windows) {
    (0, _) => None,
    (_, 0) => Some(Ends::Unix),
    _ if all == windows => Some(Ends::Windows),
    _ => Some(Ends::Mixed),
  }
}
