use std::borrow::Cow;
use std::collections::VecDeque;
use std::mem;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, Timeout};
use simpleharness_link::terminal::{
  Colour, Cursor, Ink, KEPT_LINES, Letters, Look, Modes, Mouse, Piece, Row, Shape, Size, View,
};

use super::transcript::Transcript;

/// Fewer than the lines that are kept, for each byte can be one: so none is gone before it was counted.
const PIECE: usize = 8 * 1024;
const REMEMBERED_VIEWS: usize = 8;
/// The console prints its screen in one piece, so a longer silence is its end.
const SILENCE: Duration = Duration::from_millis(30);
const LONGEST_WAIT: Duration = Duration::from_millis(400);
const MOST_HELD: usize = 1024 * 1024;

const SHOWS_CURSOR: &[u8] = b"\x1b[?25h";
const HIDES_CURSOR: &[u8] = b"\x1b[?25l";
const TO_THE_TOP: &[u8] = b"\x1b[H";
const LEAVES_SECOND_SCREEN: &[u8] = b"\x1b[?1049l";
const SECOND_SCREEN: &[u8] = b"\x1b[?1049";

#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<Event>>>);

impl EventListener for Heard {
  fn send_event(&self, event: Event) {
    if matches!(event, Event::PtyWrite(_) | Event::Title(_) | Event::ResetTitle) {
      self.0.lock().unwrap_or_else(PoisonError::into_inner).push(event);
    }
  }
}

/// A program can hold its screen back until it has drawn all of it, and then would have to be waited for. Here it does not.
#[derive(Default)]
struct HoldsNothingBack;

impl Timeout for HoldsNothingBack {
  fn set_timeout(&mut self, _: Duration) {}

  fn clear_timeout(&mut self) {}

  fn pending_timeout(&self) -> bool {
    false
  }
}

pub struct Passage {
  pub text: String,
  /// Whether there are lines above it.
  pub goes_on_above: bool,
}

struct Cells(Size);

impl Dimensions for Cells {
  fn total_lines(&self) -> usize {
    self.screen_lines()
  }

  fn screen_lines(&self) -> usize {
    usize::from(self.0.rows).max(1)
  }

  fn columns(&self) -> usize {
    // It cannot wrap a letter of two cells in a single one.
    usize::from(self.0.columns).max(2)
  }
}

pub struct Screen {
  term: Term<Heard>,
  parser: Processor<HoldsNothingBack>,
  heard: Heard,
  size: Size,
  title: String,
  first: u64,
  state: u64,
  /// Nothing was printed yet. The console clears the screen first, and that would leave an empty line above it.
  is_untouched: bool,
  last_view: u64,
  views: VecDeque<Arc<Seen>>,
  repaint: Option<Repaint>,
  was_resized_behind_the_second_screen: bool,
  /// The beginning of a code that can be the one to another screen.
  cut: Vec<u8>,
  transcript: Option<Transcript>,
  transcripts: u64,
}

struct Seen {
  number: u64,
  state: u64,
  asked: Option<u64>,
  view: View,
}

/// The console is about to print its whole screen again, in this size. Until all of that is there it is held back.
struct Repaint {
  size: Size,
  held: Vec<u8>,
  since: Instant,
  last: Instant,
}

impl Screen {
  pub fn new(size: Size) -> Self {
    let heard = Heard::default();
    let config = Config {
      scrolling_history: KEPT_LINES,
      ..Config::default()
    };
    Self {
      term: Term::new(config, &Cells(size), heard.clone()),
      parser: Processor::new(),
      heard,
      size,
      title: String::new(),
      first: 0,
      state: 0,
      is_untouched: true,
      last_view: 0,
      views: VecDeque::new(),
      repaint: None,
      was_resized_behind_the_second_screen: false,
      cut: Vec::new(),
      transcript: None,
      transcripts: 0,
    }
  }

  pub fn size(&self) -> Size {
    self.size
  }

  pub fn state(&self) -> u64 {
    self.state
  }

  pub fn print(&mut self, bytes: &[u8]) -> String {
    match &mut self.repaint {
      Some(repaint) => {
        repaint.held.extend_from_slice(bytes);
        repaint.last = Instant::now();
        if repaint.held.len() > MOST_HELD || end_of_repaint(&repaint.held).is_some() {
          self.take_repaint();
        }
      }
      None => self.feed(bytes),
    }
    self.answers()
  }

  /// To be called before the console is told. `prints_again` is what it says about itself.
  pub fn resize(&mut self, size: Size, prints_again: bool) {
    self.take_repaint();
    if size == self.size {
      return;
    }
    match prints_again {
      true => self.waits_for_repaint(size),
      false => self.fit(size),
    }
  }

  pub fn is_waiting(&self) -> bool {
    self.repaint.is_some()
  }

  /// For a repaint that does not come, or does not say that it is over.
  pub fn settle(&mut self) -> String {
    if let Some(repaint) = &self.repaint {
      let is_silent = !repaint.held.is_empty() && repaint.last.elapsed() >= SILENCE;
      let has_begun = beginning_of_repaint(&repaint.held).is_some();
      if is_silent && has_begun || repaint.since.elapsed() >= LONGEST_WAIT {
        self.take_repaint();
      }
    }
    self.answers()
  }

  pub fn marks_pasted(&self) -> bool {
    self.term.mode().contains(TermMode::BRACKETED_PASTE)
  }

  pub fn arrows_of_program(&self) -> bool {
    self.term.mode().contains(TermMode::APP_CURSOR)
  }

  /// Whole lines, also where the first one begins above the screen: half a secret would not be known as one.
  pub fn passage(&self, lines: Option<usize>) -> Passage {
    let end = self.last_with_text().max(self.cursor_row());
    let mut first = match lines {
      None => self.line_with(self.first_on_screen()),
      Some(_) => self.line_with(end),
    };
    for _ in 1..lines.unwrap_or(1) {
      first = self.line_before(first);
    }
    let (mut text, mut next) = (String::new(), first);
    while next <= end {
      let (line, after) = self.line(next);
      text.push_str(&line);
      text.push('\n');
      next = after;
    }
    Passage {
      text,
      goes_on_above: first > self.first,
    }
  }

  /// `None` if there is nothing newer than what was seen.
  pub fn view(&mut self, look: Look) -> Option<View> {
    let seen = self.views.iter().find(|seen| Some(seen.number) == look.seen).cloned();
    if seen
      .as_ref()
      .is_some_and(|seen| seen.state == self.state && seen.asked == look.top)
    {
      return None;
    }
    let screen = self.first + self.term.grid().history_size() as u64;
    let top = look.top.map_or(screen, |top| top.clamp(self.first, screen));
    let rows = (0..self.size.rows).map(|row| (row, self.row(self.line_of(top + u64::from(row)))));
    let mut view = View {
      number: 0,
      size: self.size,
      first_kept: self.first,
      screen,
      top,
      rows: rows.collect(),
      cursor: self.cursor(top),
      title: self.title.clone(),
      modes: modes(self.term.mode()),
    };
    let seen = seen.filter(|seen| seen.asked == look.top && seen.view.size == view.size);
    if let Some(seen) = &seen {
      view.number = seen.number;
      if view == seen.view {
        return None;
      }
    }
    self.last_view += 1;
    view.number = self.last_view;
    let number = view.number;
    self.views.push_back(Arc::new(Seen {
      number,
      state: self.state,
      asked: look.top,
      view: view.clone(),
    }));
    if self.views.len() > REMEMBERED_VIEWS {
      self.views.pop_front();
    }
    if let Some(seen) = seen {
      view
        .rows
        .retain(|(row, now)| seen.view.rows[usize::from(*row)].1 != *now);
    }
    Some(view)
  }

  /// From here on [`Screen::told`] gives to whoever has its number all that is printed, and first what stands here already.
  pub fn begins_transcript(&mut self) -> u64 {
    self.transcript = Some(Transcript::from(self.first));
    match self.has_second_screen() {
      true => {
        // The change to the second screen empties it.
        let second = self.term.grid().clone();
        self.term.swap_alt();
        self.with_transcript(Transcript::goes_away);
        self.term.swap_alt();
        *self.term.grid_mut() = second;
      }
      // At once, for the next line that is printed can be one too many for the first that is kept.
      false => self.with_transcript(Transcript::goes_up_to_screen),
    }
    self.transcripts += 1;
    self.transcripts
  }

  pub fn ends_transcript(&mut self) {
    self.transcript = None;
  }

  /// What has come since. Without `everything` it goes only to the cursor, for what is below can still be written.
  pub fn told(&mut self, transcript: u64, everything: bool) -> String {
    let transcript = self.transcript.take_if(|_| transcript == self.transcripts);
    let Some(mut transcript) = transcript else {
      return String::new();
    };
    if !self.has_second_screen() {
      match everything {
        true => transcript.goes_to_the_end(self),
        false => transcript.goes_up_to_cursor(self),
      }
    }
    let told = transcript.take();
    self.transcript = Some(transcript);
    told
  }

  fn answers(&mut self) -> String {
    let events = mem::take(&mut *self.heard.0.lock().unwrap_or_else(PoisonError::into_inner));
    let mut answers = String::new();
    for event in events {
      match event {
        Event::PtyWrite(answer) => answers.push_str(&answer),
        Event::Title(title) => self.title = title,
        Event::ResetTitle => self.title.clear(),
        _ => {}
      }
    }
    answers
  }

  fn has_second_screen(&self) -> bool {
    self.term.mode().contains(TermMode::ALT_SCREEN)
  }

  fn waits_for_repaint(&mut self, size: Size) {
    let now = Instant::now();
    self.repaint = Some(Repaint {
      size,
      held: Vec::new(),
      since: now,
      last: now,
    });
  }

  fn feed(&mut self, bytes: &[u8]) {
    let mut whole = mem::take(&mut self.cut);
    whole.extend_from_slice(bytes);
    let cut = (1..SECOND_SCREEN.len())
      .rev()
      .find(|length| whole.ends_with(&SECOND_SCREEN[..*length]));
    let cut = cut.map_or_else(|| whole_letters(&whole), |cut| whole.len() - cut);
    self.cut = whole.split_off(cut);
    let mut bytes = &*whole;
    while !bytes.is_empty() {
      // One screen counts its lines and the other has none, so nothing may go over the change between them.
      let change = match bytes.starts_with(SECOND_SCREEN) {
        true => bytes.len().min(SECOND_SCREEN.len() + 1),
        false => find(bytes, SECOND_SCREEN).unwrap_or(bytes.len()),
      };
      let clears = bytes
        .iter()
        .position(|byte| *byte == b'J')
        .filter(|_| self.is_untouched);
      let change = clears.map_or(change, |at| change.min(at + 1));
      if self.was_resized_behind_the_second_screen
        && let Some(rest) = bytes.strip_prefix(LEAVES_SECOND_SCREEN)
        && rest.starts_with(TO_THE_TOP)
      {
        self.feed_piece(LEAVES_SECOND_SCREEN);
        self.was_resized_behind_the_second_screen = false;
        self.waits_for_repaint(self.size);
        self.print_held(rest);
        return;
      }
      let piece = match change > PIECE {
        true => whole_letters(&bytes[..PIECE]),
        false => change,
      };
      let (piece, rest) = bytes.split_at(piece);
      self.feed_piece(piece);
      bytes = rest;
    }
  }

  fn print_held(&mut self, bytes: &[u8]) {
    if let Some(repaint) = &mut self.repaint {
      repaint.held.extend_from_slice(bytes);
      if end_of_repaint(&repaint.held).is_some() {
        self.take_repaint();
      }
    }
  }

  fn feed_piece(&mut self, piece: &[u8]) {
    let before = self.term.grid().history_size();
    let had_second_screen = self.has_second_screen();
    if !had_second_screen && piece.starts_with(SECOND_SCREEN) {
      self.with_transcript(Transcript::goes_away);
    }
    // With one line above in view, it says by how many more the screen has moved on, also once no more are kept.
    self.term.scroll_display(Scroll::Bottom);
    self.term.scroll_display(Scroll::Delta(1));
    let offset = self.term.grid().display_offset();
    self.parser.advance(&mut self.term, piece);
    self.state += 1;
    if self.has_second_screen() {
      return;
    }
    if had_second_screen {
      self.term.scroll_display(Scroll::Bottom);
      return self.with_transcript(Transcript::comes_back);
    }
    let (after, moved) = (self.term.grid().history_size(), self.term.grid().display_offset());
    let added = match offset {
      0 => after,
      // All that was above is gone, and nobody knows what came after that.
      _ if moved == 0 => {
        self.first += before as u64;
        after
      }
      _ => moved - offset,
    };
    if moved != 0 || offset == 0 {
      self.first += (before + added).saturating_sub(after) as u64;
    }
    self.term.scroll_display(Scroll::Bottom);
    if self.is_untouched {
      let first = Line(-(after as i32)).0;
      self.is_untouched = (first..i32::from(self.size.rows)).all(|row| self.text(Line(row)).is_empty());
      if self.is_untouched {
        self.term.grid_mut().clear_history();
      }
    }
    self.with_transcript(Transcript::goes_up_to_screen);
  }

  fn with_transcript(&mut self, goes: impl FnOnce(&mut Transcript, &Self)) {
    if let Some(mut transcript) = self.transcript.take() {
      goes(&mut transcript, self);
      self.transcript = Some(transcript);
    }
  }

  fn fit(&mut self, size: Size) {
    let has_second_screen = self.has_second_screen();
    self.was_resized_behind_the_second_screen |= has_second_screen;
    let transcript = self.transcript.as_ref().filter(|_| !has_second_screen);
    let place = transcript.map(|transcript| transcript.place(self));
    self.term.resize(Cells(size));
    self.size = size;
    self.state += 1;
    if let Some(place) = place {
      self.with_transcript(|transcript, screen| transcript.is_at(place, screen));
    }
  }

  fn take_repaint(&mut self) {
    let Some(Repaint { size, held, .. }) = self.repaint.take() else {
      return;
    };
    let begins = beginning_of_repaint(&held);
    let ends = end_of_repaint(&held).unwrap_or(held.len());
    let Some(begins) = begins else {
      self.fit(size);
      return self.feed(&held);
    };
    let Beginning { at, top, scrolled } = begins;
    self.feed(&held[..at]);
    self.fit(size);
    match self.has_second_screen() {
      true => self.feed(&held[at..ends]),
      false => {
        if held[at..].starts_with(HIDES_CURSOR) {
          self.feed(HIDES_CURSOR);
        }
        self.repaint(&held[top..ends], scrolled);
      }
    }
    self.feed(&held[ends..]);
  }

  /// The console wraps its screen anew as we do, but it knows no line above that, so the two do not begin at the same one. Here ours
  /// moves until they do. What it has printed again stands there already then, and only what differs is taken.
  fn repaint(&mut self, painted: &[u8], scrolled: i32) {
    let mut theirs = Screen::new(self.size);
    theirs.parser.advance(&mut theirs.term, painted);
    let (moved, same) = self.best_fit(&theirs, scrolled);
    self.move_by(moved);
    // The console has lost the beginning of the first line and how each was wrapped, and we have not.
    let grid = self.term.grid();
    let kept: Vec<_> = same.into_iter().map(|row| (row, grid[Line(row)].clone())).collect();
    self.parser.advance(&mut self.term, painted);
    self.state += 1;
    for (row, cells) in kept {
      self.term.grid_mut()[Line(row)] = cells;
    }
  }

  fn best_fit(&self, theirs: &Self, scrolled: i32) -> (i32, Vec<i32>) {
    let rows = i32::from(self.size.rows);
    let above = -(self.term.grid().history_size() as i32);
    let trimmed = |screen: &Self, row: i32| {
      let mut text = screen.text(Line(row));
      text.truncate(text.trim_end_matches(' ').len());
      text
    };
    let their_rows: Vec<_> = (0..rows).map(|row| trimmed(theirs, row)).collect();
    let cut = (0..rows)
      .find(|row| !theirs.wraps(Line(*row)))
      .map_or(rows, |row| row + 1);
    // Where a wide letter goes to the next row, the console leaves a blank that is no part of the line.
    let their_cut = their_rows[..cut as usize].concat().replace(' ', "");
    let by_cursor = self.term.grid().cursor.point.line.0 - theirs.term.grid().cursor.point.line.0;
    let likely = by_cursor + scrolled.min(rows);
    let first = by_cursor.saturating_sub(rows).max(above);
    let ours: Vec<_> = (first..likely + 2 * rows).map(|row| trimmed(self, row)).collect();
    let our = |row: i32| ours.get(usize::try_from(row - first).ok()?);
    let has_end = |moved: i32| {
      let line = moved + cut - 1;
      let is_end_of_line = cut < rows && line >= above && !self.wraps(Line(line));
      let ours = is_end_of_line.then(|| self.whole_line(line).replace(' ', ""));
      ours.is_some_and(|ours| !their_cut.is_empty() && ours != their_cut && ours.ends_with(&their_cut))
    };
    let same = |moved: i32| -> Vec<i32> {
      let has_end = has_end(moved);
      let is_same = |row: &i32| {
        let theirs = &their_rows[*row as usize];
        *row < cut && has_end || our(row + moved).map_or(theirs.is_empty(), |ours| ours == theirs)
      };
      (0..rows).filter(is_same).collect()
    };
    let places = (first..likely + rows).filter(|moved| *moved >= above);
    let fits = places.map(|moved| (moved, same(moved)));
    // Where nothing tells them apart, such as with empty lines, the cursor and the way the console has gone do.
    let best = fits.max_by_key(|(moved, same)| {
      let with_text = same.iter().filter(|row| !their_rows[**row as usize].is_empty());
      (with_text.count(), same.len(), -(moved - likely).abs())
    });
    let (moved, mut same) = best.unwrap_or_default();
    let has_end = has_end(moved);
    same.retain(|row| *row < cut && has_end || self.looks_like(row + moved, theirs, *row));
    (moved, same)
  }

  fn looks_like(&self, row: i32, theirs: &Self, their_row: i32) -> bool {
    let looks = |cell: &Cell| (cell.fg, cell.bg, cell.flags - SPACERS - Flags::WRAPLINE);
    match (self.cells(Line(row)), theirs.cells(Line(their_row))) {
      (Some(ours), Some(theirs)) => ours.iter().map(looks).eq(theirs.iter().map(looks)),
      _ => false,
    }
  }

  fn move_by(&mut self, lines: i32) {
    let Size { columns, rows } = self.size;
    let cells = |rows: u16| Cells(Size { columns, rows });
    let before = self.term.grid().history_size();
    let count = lines.unsigned_abs() as usize;
    if lines > 0 {
      let count = count.min(usize::from(rows));
      let grid = self.term.grid_mut();
      let template = mem::take(&mut grid.cursor.template);
      grid.scroll_up(&(Line(0)..Line(i32::from(rows))), count);
      grid.cursor.template = template;
      let line = grid.cursor.point.line - count;
      grid.cursor.point.line = line.max(Line(0));
      self.first += (before + count).saturating_sub(grid.history_size()) as u64;
    } else if lines < 0 {
      // Only a screen that grows takes lines back, and one that shrinks gives away those below the cursor first.
      let taller = rows.saturating_add(u16::try_from(count).unwrap_or(u16::MAX));
      self.term.resize(cells(taller));
      self.term.grid_mut().cursor.point.line = Line(0);
      self.term.resize(cells(rows));
    }
  }

  fn line_of(&self, number: u64) -> Line {
    let history = self.term.grid().history_size() as i64;
    Line((number as i64 - self.first as i64 - history) as i32)
  }

  fn cells(&self, line: Line) -> Option<&[Cell]> {
    let grid = self.term.grid();
    let is_there = line >= grid.topmost_line() && line <= grid.bottommost_line();
    is_there.then(|| &grid[line][..])
  }

  fn wraps(&self, line: Line) -> bool {
    let last = self.cells(line).and_then(<[Cell]>::last);
    last.is_some_and(|cell| cell.flags.contains(Flags::WRAPLINE))
  }

  fn text(&self, line: Line) -> String {
    let mut text = String::new();
    for cell in self.cells(line).unwrap_or_default() {
      if !cell.flags.intersects(SPACERS) {
        text.push(if cell.c == '\t' { ' ' } else { cell.c });
        text.extend(cell.zerowidth().unwrap_or_default());
      }
    }
    if !self.wraps(line) {
      text.truncate(text.trim_end_matches(' ').len());
    }
    text
  }

  /// That ends with this row, as far as it could have been on one screen.
  fn whole_line(&self, last: i32) -> String {
    let mut first = last;
    while last - first < i32::from(self.size.rows) * 4 && self.wraps(Line(first - 1)) {
      first -= 1;
    }
    (first..=last).map(|row| self.text(Line(row))).collect()
  }

  pub(super) fn first_kept(&self) -> u64 {
    self.first
  }

  pub(super) fn first_on_screen(&self) -> u64 {
    self.first + self.term.grid().history_size() as u64
  }

  pub(super) fn cursor_row(&self) -> u64 {
    self.first_on_screen() + self.term.grid().cursor.point.line.0.max(0) as u64
  }

  pub(super) fn last_with_text(&self) -> u64 {
    let screen = self.first_on_screen();
    let mut rows = (0..self.size.rows).rev();
    let last = rows.find(|row| !self.text(Line(i32::from(*row))).is_empty());
    screen + u64::from(last.unwrap_or(0))
  }

  pub(super) fn line_with(&self, mut row: u64) -> u64 {
    while row > self.first && self.wraps(self.line_of(row - 1)) {
      row -= 1;
    }
    row
  }

  pub(super) fn line_before(&self, row: u64) -> u64 {
    self.line_with(row.saturating_sub(1).max(self.first))
  }

  pub(super) fn line(&self, first: u64) -> (String, u64) {
    let mut after = first + 1;
    while self.wraps(self.line_of(after - 1)) {
      after += 1;
    }
    let cells = (first..after).flat_map(|row| self.cells(self.line_of(row)).unwrap_or_default());
    let cells: Vec<_> = cells
      .map(without_hidden)
      .filter(|cell| !cell.flags.intersects(SPACERS))
      .collect();
    let shown = cells
      .iter()
      .rposition(|cell| !is_empty(cell))
      .map_or(0, |last| last + 1);
    let mut line = String::new();
    let mut before = Ink::default();
    for cell in &cells[..shown] {
      let ink = Ink {
        link: None,
        ..ink(cell)
      };
      if ink != before {
        line.push_str(&code(&ink));
        before = ink;
      }
      line.push(if cell.c == '\t' { ' ' } else { cell.c });
      line.extend(cell.zerowidth().unwrap_or_default());
    }
    if before != Ink::default() {
      line.push_str(&code(&Ink::default()));
    }
    (line, after)
  }

  fn row(&self, line: Line) -> Row {
    let Some(cells) = self.cells(line) else {
      return Row::default();
    };
    let wraps = self.wraps(line);
    let shown = match wraps {
      true => cells.len(),
      false => cells
        .iter()
        .rposition(|cell| !is_empty(cell))
        .map_or(0, |last| last + 1),
    };
    let mut pieces: Vec<Piece> = Vec::new();
    for cell in &cells[..shown] {
      if cell.flags.intersects(SPACERS) {
        continue;
      }
      let ink = ink(cell);
      let marks = cell.zerowidth().unwrap_or_default();
      if cell.flags.contains(Flags::WIDE_CHAR) || !marks.is_empty() {
        pieces.push(Piece {
          letters: Letters::One {
            text: [cell.c].iter().chain(marks).collect(),
            cells: if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
          },
          ink,
        });
        continue;
      }
      let letter = if cell.c == '\t' { ' ' } else { cell.c };
      match pieces.last_mut() {
        Some(Piece {
          letters: Letters::Each(text),
          ink: before,
        }) if *before == ink => text.push(letter),
        _ => pieces.push(Piece {
          letters: Letters::Each(letter.into()),
          ink,
        }),
      }
    }
    Row { pieces, wraps }
  }

  fn cursor(&self, top: u64) -> Option<Cursor> {
    let style = self.term.cursor_style();
    let shape = match style.shape {
      CursorShape::Block | CursorShape::HollowBlock => Shape::Block,
      CursorShape::Underline => Shape::Line,
      CursorShape::Beam => Shape::Bar,
      CursorShape::Hidden => return None,
    };
    if !self.term.mode().contains(TermMode::SHOW_CURSOR) {
      return None;
    }
    let row = u16::try_from(self.cursor_row().checked_sub(top)?).ok()?;
    let Column(column) = self.term.grid().cursor.point.column;
    (row < self.size.rows).then_some(Cursor {
      row,
      column: column as u16,
      shape,
      blinks: style.blinking,
    })
  }
}

const SPACERS: Flags = Flags::WIDE_CHAR_SPACER.union(Flags::LEADING_WIDE_CHAR_SPACER);

/// Whoever reads the text takes the codes away, and with them the mark that it is not to be seen.
fn without_hidden(cell: &Cell) -> Cow<'_, Cell> {
  if !cell.flags.contains(Flags::HIDDEN) {
    return Cow::Borrowed(cell);
  }
  let wide = Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER;
  Cow::Owned(Cell {
    c: ' ',
    fg: cell.fg,
    bg: cell.bg,
    flags: cell.flags - Flags::HIDDEN - wide,
    extra: None,
  })
}

fn is_empty(cell: &Cell) -> bool {
  let shows = Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT | Flags::WIDE_CHAR | SPACERS;
  matches!(cell.c, ' ' | '\t')
    && cell.zerowidth().is_none()
    && cell.bg == Color::Named(NamedColor::Background)
    && !cell.flags.intersects(shows)
}

fn ink(cell: &Cell) -> Ink {
  let (letters, is_dim) = colour(cell.fg);
  let (behind, _) = colour(cell.bg);
  let has = |flag| cell.flags.intersects(flag);
  Ink {
    letters,
    behind,
    bold: has(Flags::BOLD),
    dim: has(Flags::DIM) || is_dim,
    italic: has(Flags::ITALIC),
    underlined: has(Flags::ALL_UNDERLINES),
    struck: has(Flags::STRIKEOUT),
    reversed: has(Flags::INVERSE),
    hidden: has(Flags::HIDDEN),
    link: cell.hyperlink().map(|link| link.uri().to_owned()),
  }
}

fn code(ink: &Ink) -> String {
  let mut code = "\x1b[0".to_owned();
  let marks = [
    (ink.bold, 1),
    (ink.dim, 2),
    (ink.italic, 3),
    (ink.underlined, 4),
    (ink.reversed, 7),
    (ink.struck, 9),
  ];
  for (_, mark) in marks.into_iter().filter(|(has, _)| *has) {
    code.push_str(&format!(";{mark}"));
  }
  for (colour, of) in [(ink.letters, 38), (ink.behind, 48)] {
    match colour {
      Some(Colour::Number(number)) => code.push_str(&format!(";{of};5;{number}")),
      Some(Colour::Own(red, green, blue)) => code.push_str(&format!(";{of};2;{red};{green};{blue}")),
      None => {}
    }
  }
  code.push('m');
  code
}

fn colour(of: Color) -> (Option<Colour>, bool) {
  let number = match of {
    Color::Spec(own) => return (Some(Colour::Own(own.r, own.g, own.b)), false),
    Color::Indexed(number) => return (Some(Colour::Number(number)), false),
    Color::Named(name) => name as usize,
  };
  let first_dim = NamedColor::DimBlack as usize;
  match number {
    ..16 => (Some(Colour::Number(number as u8)), false),
    _ if (first_dim..first_dim + 8).contains(&number) => (Some(Colour::Number((number - first_dim) as u8)), true),
    _ => (None, number == NamedColor::DimForeground as usize),
  }
}

fn modes(mode: &TermMode) -> Modes {
  let mouse = [
    (TermMode::MOUSE_MOTION, Mouse::Moves),
    (TermMode::MOUSE_DRAG, Mouse::Drags),
    (TermMode::MOUSE_REPORT_CLICK, Mouse::Presses),
  ];
  let asked = mouse.into_iter().find(|(asks, _)| mode.contains(*asks));
  let fills_screen = mode.contains(TermMode::ALT_SCREEN);
  Modes {
    arrows_of_program: mode.contains(TermMode::APP_CURSOR),
    keypad_of_program: mode.contains(TermMode::APP_KEYPAD),
    fills_screen,
    wheel_is_arrows: fills_screen && mode.contains(TermMode::ALTERNATE_SCROLL),
    mouse: asked
      .filter(|_| mode.contains(TermMode::SGR_MOUSE))
      .map_or(Mouse::None, |(_, mouse)| mouse),
  }
}

struct Beginning {
  at: usize,
  top: usize,
  scrolled: i32,
}

/// The cursor is hidden first, a size can come, and then the lines by which the screen has moved on since the new size.
fn beginning_of_repaint(held: &[u8]) -> Option<Beginning> {
  let top = find(held, TO_THE_TOP)?;
  let begins = |at: usize| {
    let mut before = &held[at..top];
    before = before.strip_prefix(HIDES_CURSOR).unwrap_or(before);
    let mut scrolled = 0;
    while let Some((first, rest)) = before.split_first() {
      before = match first {
        b'\n' => {
          scrolled += 1;
          rest
        }
        b'\r' => rest,
        _ => {
          let code = before.strip_prefix(b"\x1b[")?;
          let end = code.iter().position(|byte| !matches!(byte, b'0'..=b'9' | b';'))?;
          matches!(code[end], b't' | b'H').then_some(&code[end + 1..])?
        }
      };
    }
    Some(Beginning { at, top, scrolled })
  };
  (0..=top).filter(|at| held[*at] == b'\x1b').find_map(begins)
}

/// Only if it says so itself: without a cursor that is seen there is no mark at its end.
fn end_of_repaint(held: &[u8]) -> Option<usize> {
  let begins = beginning_of_repaint(held)?.at;
  held[begins..].starts_with(HIDES_CURSOR).then_some(())?;
  Some(begins + find(&held[begins..], SHOWS_CURSOR)? + SHOWS_CURSOR.len())
}

/// Without the letter that is cut at the end. The parser (vte 0.15) loses what comes after one that it gets in two parts.
fn whole_letters(bytes: &[u8]) -> usize {
  let last = bytes.iter().rposition(|byte| byte & 0xc0 != 0x80).unwrap_or(0);
  match std::str::from_utf8(&bytes[last..]) {
    Err(error) if error.error_len().is_none() => last,
    _ => bytes.len(),
  }
}

fn find(bytes: &[u8], sought: &[u8]) -> Option<usize> {
  bytes.windows(sought.len()).position(|part| part == sought)
}
