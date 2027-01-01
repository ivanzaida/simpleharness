use std::collections::BTreeMap;
use std::mem;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::core::Signal;
use simpleharness_link::terminal::{Cursor, Look, Modes, Mouse, Row, Size, TerminalId, View};

use super::cells::{cell_at, on_whole_letters, text_in, width, word_around};
use crate::signals::set;

/// What the window has of the screen that the runner keeps. Whoever has it asks with [`Screen::look`], gives the answer to
/// [`Screen::take`] and asks again, and also at once when [`Does::Looks`](super::Does::Looks) is said.
#[derive(Clone)]
pub struct Screen(Arc<Inner>);

impl Default for Screen {
  fn default() -> Self {
    Self(Arc::new(Inner {
      lines: Signal::new(Arc::default()),
      cursor: Signal::new(None),
      kept: Mutex::default(),
    }))
  }
}

struct Inner {
  lines: Signal<Arc<[Signal<Line>]>>,
  cursor: Signal<Option<Cursor>>,
  kept: Mutex<Kept>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Line {
  pub row: Arc<Row>,
  pub selected: Range<u16>,
}

#[derive(Default)]
struct Kept {
  terminal: Option<TerminalId>,
  shown: Option<Shown>,
  /// The line that is to be in the first row. `None` follows the screen.
  wanted: Option<u64>,
  rows: Vec<Arc<Row>>,
  selection: Option<Selection>,
  /// Those that were seen since one began to select, for the runner sends only what is in view.
  seen: BTreeMap<u64, Arc<Row>>,
}

struct Shown {
  number: u64,
  asked_for: Option<u64>,
  size: Size,
  first_kept: u64,
  screen: u64,
  top: u64,
  modes: Modes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
  Letters,
  Words,
  Lines,
}

impl By {
  pub fn clicks(count: u32) -> Self {
    match count % 3 {
      1 => Self::Letters,
      2 => Self::Words,
      _ => Self::Lines,
    }
  }
}

/// Between two cells, as a caret stands.
type Place = (u64, u16);

struct Selection {
  by: By,
  from: Range<Place>,
  to: Range<Place>,
  is_going_on: bool,
  /// One has not scrolled since.
  followed: bool,
}

impl Selection {
  fn range(&self) -> Range<Place> {
    self.from.start.min(self.to.start)..self.from.end.max(self.to.end)
  }

  fn in_line(&self, line: u64, columns: u16) -> Range<u16> {
    let Range { start, end } = self.range();
    if line < start.0 || line > end.0 {
      return 0..0;
    }
    let first = if line == start.0 { start.1 } else { 0 };
    let last = if line == end.0 { end.1 } else { columns };
    first..last.max(first)
  }
}

/// Where the pointer is, in cells. `across` is from 0 to 1 within the cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct At {
  pub column: u16,
  pub row: u16,
  pub across: f32,
}

impl Screen {
  /// What to ask the runner next. Another terminal than before begins empty.
  pub fn look(&self, terminal: TerminalId) -> Look {
    let mut kept = self.kept();
    if kept.terminal != Some(terminal) {
      let was_empty = kept.terminal.is_none() && kept.shown.is_none();
      *kept = Kept {
        terminal: Some(terminal),
        ..Kept::default()
      };
      if !was_empty {
        self.show(&kept, None);
      }
    }
    let same_top = |shown: &&Shown| shown.asked_for == kept.wanted;
    Look {
      terminal,
      seen: kept.shown.as_ref().filter(same_top).map(|shown| shown.number),
      top: kept.wanted,
    }
  }

  /// An answer to what was asked before one has scrolled on is left out, for its rows are those of another place.
  pub fn take(&self, asked: &Look, view: View) {
    let mut kept = self.kept();
    let number = kept.shown.as_ref().map(|shown| shown.number);
    let is_for_this = kept.terminal == Some(asked.terminal) && kept.wanted == asked.top;
    if !is_for_this || asked.seen.is_some() && asked.seen != number {
      return;
    }
    if asked.seen.is_none() {
      kept.rows.clear();
    }
    kept.rows.resize(view.size.rows.into(), Arc::default());
    for (place, row) in view.rows {
      if let Some(kept) = kept.rows.get_mut(usize::from(place)) {
        *kept = Arc::new(row);
      }
    }
    let before = kept.shown.replace(Shown {
      number: view.number,
      asked_for: asked.top,
      size: view.size,
      first_kept: view.first_kept,
      screen: view.screen,
      top: view.top,
      modes: view.modes,
    });
    if let Some(before) = before {
      let has_other_numbers = before.size.columns != view.size.columns;
      if has_other_numbers || before.modes.fills_screen != view.modes.fills_screen {
        kept.forget_selection();
        kept.wanted = kept.wanted.and_then(|_| {
          let above = before.screen.saturating_sub(before.top);
          (above > 0).then(|| view.screen.saturating_sub(above))
        });
      }
    }
    kept.keep_seen();
    self.show(&kept, view.cursor);
  }

  pub(super) fn lines(&self) -> &Signal<Arc<[Signal<Line>]>> {
    &self.0.lines
  }

  pub(super) fn cursor(&self) -> &Signal<Option<Cursor>> {
    &self.0.cursor
  }

  pub(super) fn is(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }

  pub(super) fn modes(&self) -> Modes {
    self
      .kept()
      .shown
      .as_ref()
      .map_or_else(Modes::default, |shown| shown.modes)
  }

  /// To whom the pointer belongs: who reads what was printed before wants to select there.
  pub(super) fn mouse(&self) -> Mouse {
    let kept = self.kept();
    match (&kept.shown, kept.wanted) {
      (Some(shown), None) => shown.modes.mouse,
      _ => Mouse::None,
    }
  }

  pub(super) fn size(&self) -> Option<Size> {
    self.kept().shown.as_ref().map(|shown| shown.size)
  }

  /// Another top was asked for, and what is shown is still that of the one before.
  pub(super) fn is_waiting(&self) -> bool {
    let kept = self.kept();
    kept.shown.as_ref().is_some_and(|shown| shown.asked_for != kept.wanted)
  }

  /// Whether another top is to be asked for.
  pub(super) fn scroll(&self, lines: i64) -> bool {
    self.kept().scroll(lines)
  }

  pub(super) fn follow(&self) -> bool {
    self.kept().wanted.take().is_some()
  }

  pub(super) fn begin(&self, at: At, by: By) {
    let mut kept = self.kept();
    kept.forget_selection();
    if let Some(from) = kept.around(at, by) {
      kept.selection = Some(Selection {
        by,
        to: from.clone(),
        from,
        is_going_on: true,
        followed: kept.wanted.is_none(),
      });
      kept.keep_seen();
    }
    self.mark(&kept);
  }

  /// Whether another top is to be asked for: while one selects, the lines stand still.
  pub(super) fn select_to(&self, at: At) -> bool {
    let mut kept = self.kept();
    let Some(by) = kept.selection.as_ref().map(|selection| selection.by) else {
      return false;
    };
    let (Some(to), Some(top)) = (kept.around(at, by), kept.shown.as_ref().map(|shown| shown.top)) else {
      return false;
    };
    let Some(selection) = &mut kept.selection else {
      return false;
    };
    let moved = selection.to != to;
    selection.to = to;
    let holds = moved && kept.wanted.is_none();
    if holds {
      kept.wanted = Some(top);
    }
    self.mark(&kept);
    holds
  }

  /// Whether another top is to be asked for.
  pub(super) fn end(&self) -> bool {
    let mut kept = self.kept();
    let Some(selection) = &mut kept.selection else {
      return false;
    };
    selection.is_going_on = false;
    let (followed, range) = (selection.followed, selection.range());
    if range.is_empty() {
      kept.forget_selection();
    } else {
      kept.seen.retain(|line, _| (range.start.0..=range.end.0).contains(line));
    }
    self.mark(&kept);
    followed && kept.wanted.take().is_some()
  }

  pub(super) fn is_selecting(&self) -> bool {
    self
      .kept()
      .selection
      .as_ref()
      .is_some_and(|selection| selection.is_going_on)
  }

  pub(super) fn forget_selection(&self) {
    let mut kept = self.kept();
    if kept.selection.is_some() {
      kept.forget_selection();
      self.mark(&kept);
    }
  }

  pub(super) fn selected(&self) -> Option<String> {
    self.kept().selected().filter(|text| !text.is_empty())
  }

  fn show(&self, kept: &Kept, cursor: Option<Cursor>) {
    let lines = self.0.lines.get_untracked();
    if lines.len() != kept.rows.len() {
      let more = (lines.len()..kept.rows.len()).map(|_| Signal::new(Line::default()));
      let lines = lines.iter().take(kept.rows.len()).cloned().chain(more);
      self.0.lines.set(lines.collect());
    }
    self.mark(kept);
    set(&self.0.cursor, cursor);
  }

  fn mark(&self, kept: &Kept) {
    let lines = self.0.lines.get_untracked();
    for (place, (line, row)) in lines.iter().zip(&kept.rows).enumerate() {
      let selected = kept.selected_in(place);
      let is_same =
        |before: &Line| before.selected == selected && (Arc::ptr_eq(&before.row, row) || before.row == *row);
      if !line.with_untracked(is_same) {
        line.set(Line {
          row: row.clone(),
          selected,
        });
      }
    }
  }

  fn kept(&self) -> MutexGuard<'_, Kept> {
    self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Kept {
  fn scroll(&mut self, lines: i64) -> bool {
    let Some(shown) = &self.shown else {
      return false;
    };
    let from = self.wanted.unwrap_or(shown.screen).max(shown.first_kept);
    let mut top = from.saturating_add_signed(lines).clamp(shown.first_kept, shown.screen);
    let is_selecting = self.selection.as_ref().is_some_and(|selection| selection.is_going_on);
    if is_selecting {
      // No line may go by unseen, or it would be missing in what is copied.
      let most = u64::from(shown.size.rows).saturating_sub(1).max(1);
      top = top.clamp(shown.top.saturating_sub(most), shown.top.saturating_add(most));
    }
    if let Some(selection) = &mut self.selection {
      selection.followed = false;
    }
    let wanted = (is_selecting || top < shown.screen).then_some(top);
    mem::replace(&mut self.wanted, wanted) != wanted
  }

  fn forget_selection(&mut self) {
    self.selection = None;
    self.seen.clear();
  }

  fn keep_seen(&mut self) {
    let (Some(selection), Some(shown)) = (&self.selection, &self.shown) else {
      return;
    };
    let (range, is_going_on) = (selection.range(), selection.is_going_on);
    for (line, row) in (shown.top..).zip(&self.rows) {
      if is_going_on || (range.start.0..=range.end.0).contains(&line) {
        self.seen.insert(line, row.clone());
      }
    }
  }

  fn line(&self, line: u64) -> Option<&Arc<Row>> {
    let top = self.shown.as_ref()?.top;
    let in_view = line
      .checked_sub(top)
      .and_then(|place| self.rows.get(usize::try_from(place).ok()?));
    in_view.or_else(|| self.seen.get(&line))
  }

  fn around(&self, at: At, by: By) -> Option<Range<Place>> {
    let shown = self.shown.as_ref()?;
    let (line, columns) = (shown.top + u64::from(at.row), shown.size.columns);
    let row = self.line(line)?;
    Some(match by {
      By::Letters => {
        let column = match cell_at(row, at.column) {
          Some(cell) => {
            let across = (f32::from(at.column - cell.at) + at.across) / f32::from(cell.wide.max(1));
            if across < 0.5 { cell.at } else { cell.end() }
          }
          None => at.column + u16::from(at.across >= 0.5),
        };
        (line, column)..(line, column)
      }
      By::Words => {
        let word = word_around(row, at.column, columns);
        let (mut start, mut end) = ((line, word.start), (line, word.end));
        let is_word = cell_at(row, at.column).is_some_and(|cell| !cell.text.trim().is_empty());
        // A long path goes on in the next row.
        while is_word && start.1 == 0 {
          let Some(above) = start.0.checked_sub(1) else { break };
          let Some(row) = self.line(above).filter(|row| row.wraps) else {
            break;
          };
          let word = word_around(row, width(row).saturating_sub(1), columns);
          if !self.goes_on(above) {
            break;
          }
          start = (above, word.start);
        }
        while is_word && self.line(end.0).is_some_and(|row| row.wraps && end.1 >= width(row)) && self.goes_on(end.0) {
          let Some(row) = self.line(end.0 + 1) else { break };
          end = (end.0 + 1, word_around(row, 0, columns).end);
        }
        start..end
      }
      By::Lines => {
        let (mut first, mut last) = (line, line);
        while let Some(above) = first
          .checked_sub(1)
          .filter(|above| self.line(*above).is_some_and(|row| row.wraps))
        {
          first = above;
        }
        while self.line(last).is_some_and(|row| row.wraps) && self.line(last + 1).is_some() {
          last += 1;
        }
        (first, 0)..(last, columns)
      }
    })
  }

  /// Whether the last letter of this line and the first one of the next are of one word.
  fn goes_on(&self, line: u64) -> bool {
    let (Some(row), Some(next)) = (self.line(line), self.line(line + 1)) else {
      return false;
    };
    let (Some(last), Some(first)) = (
      width(row).checked_sub(1).and_then(|last| cell_at(row, last)),
      cell_at(next, 0),
    ) else {
      return false;
    };
    super::cells::are_of_one_word(last.text, first.text)
  }

  fn selected_in(&self, place: usize) -> Range<u16> {
    let (Some(shown), Some(selection)) = (&self.shown, &self.selection) else {
      return 0..0;
    };
    let range = selection.in_line(shown.top + place as u64, shown.size.columns);
    match range.is_empty() {
      true => 0..0,
      false => on_whole_letters(&self.rows[place], range),
    }
  }

  fn selected(&self) -> Option<String> {
    let (selection, columns) = (self.selection.as_ref()?, self.shown.as_ref()?.size.columns);
    let range = selection.range();
    let mut text = String::new();
    for line in range.start.0..=range.end.0 {
      let Some(row) = self.line(line) else { continue };
      let inside = on_whole_letters(row, selection.in_line(line, columns));
      let reaches_the_end = inside.end >= width(row);
      let part = text_in(row, inside.clone());
      let is_last = line == range.end.0;
      match row.wraps && !is_last {
        true => {
          text.push_str(&part);
          text.extend(std::iter::repeat_n(' ', self.left_out(line, row, columns).into()));
        }
        false => {
          text.push_str(if reaches_the_end {
            part.trim_end_matches(' ')
          } else {
            &part
          });
          if !is_last {
            text.push('\n');
          }
        }
      }
    }
    Some(text)
  }

  /// The blanks at the end of a row that goes on are left out by the runner, and are still of its line. One cell that is free
  /// before a letter of two is no blank.
  fn left_out(&self, line: u64, row: &Row, columns: u16) -> u16 {
    let free = columns.saturating_sub(width(row));
    let is_before_a_wide_one = || {
      self
        .line(line + 1)
        .and_then(|next| cell_at(next, 0).map(|cell| cell.wide))
        == Some(2)
    };
    if free == 1 && is_before_a_wide_one() { 0 } else { free }
  }
}

#[cfg(all(test, feature = "driven"))]
mod tests {
  use lurq::core::Effect;
  use std::sync::atomic::{AtomicUsize, Ordering};

  use super::super::Recorded;
  use super::*;

  const SIZE: Size = Size { columns: 10, rows: 4 };

  fn plays(screen: &Screen, printed: &str) {
    Recorded::new(printed, None, Modes::default()).play(screen, 1, SIZE);
  }

  fn lines(many: usize) -> String {
    let lines: Vec<String> = (0..many).map(|line| format!("line {line}")).collect();
    lines.join("\n")
  }

  fn shown(screen: &Screen) -> Vec<String> {
    let lines = screen.lines().get_untracked();
    let text = |line: &Signal<Line>| line.with_untracked(|line| text_in(&line.row, 0..SIZE.columns));
    lines.iter().map(text).collect()
  }

  fn at(column: u16, row: u16) -> At {
    At {
      column,
      row,
      across: 0.0,
    }
  }

  #[test]
  fn who_has_scrolled_up_stays_there_until_a_key_comes() {
    let screen = Screen::default();
    plays(&screen, &lines(10));
    assert!(!screen.scroll(3));
    assert!(screen.scroll(-3));
    plays(&screen, &lines(10));
    assert_eq!(shown(&screen)[0], "line 3");
    plays(&screen, &lines(20));
    assert_eq!(shown(&screen)[0], "line 3");
    assert!(screen.follow());
    plays(&screen, &lines(20));
    assert_eq!(shown(&screen)[3], "line 19");
    assert!(!screen.follow());
  }

  #[test]
  fn scrolled_to_the_end_it_follows_again() {
    let screen = Screen::default();
    plays(&screen, &lines(10));
    screen.scroll(-2);
    plays(&screen, &lines(10));
    assert!(screen.scroll(5));
    plays(&screen, &lines(10));
    plays(&screen, &lines(12));
    assert_eq!(shown(&screen)[3], "line 11");
    screen.scroll(-100);
    plays(&screen, &lines(12));
    assert_eq!(shown(&screen)[0], "line 0");
  }

  #[test]
  fn an_answer_to_an_earlier_question_is_left_out() {
    let screen = Screen::default();
    plays(&screen, &lines(10));
    let asked = screen.look(1);
    screen.scroll(-1);
    let now = screen.look(1);
    assert_eq!((now.seen, now.top), (None, Some(5)));
    let late = View {
      number: u64::MAX,
      size: SIZE,
      first_kept: 0,
      screen: 6,
      top: 6,
      rows: vec![(0, Row::default())],
      cursor: None,
      title: String::new(),
      modes: Modes::default(),
    };
    screen.take(&asked, late);
    assert_eq!(shown(&screen)[0], "line 6");
  }

  #[test]
  fn another_terminal_begins_empty() {
    let screen = Screen::default();
    plays(&screen, &lines(10));
    screen.scroll(-3);
    let look = screen.look(2);
    assert_eq!((look.seen, look.top), (None, None));
    assert!(shown(&screen).is_empty());
  }

  #[test]
  fn only_rows_that_have_changed_are_told() {
    let screen = Screen::default();
    plays(&screen, "one\ntwo\nthree");
    let told = Arc::new(AtomicUsize::new(0));
    let watching: Vec<Effect> = screen
      .lines()
      .get_untracked()
      .iter()
      .map(|line| {
        let (line, told) = (line.clone(), told.clone());
        Effect::new(move || {
          line.get();
          told.fetch_add(1, Ordering::Relaxed);
        })
      })
      .collect();
    let before = told.load(Ordering::Relaxed);
    plays(&screen, "one\n2\nthree");
    assert_eq!(told.load(Ordering::Relaxed) - before, 1);
    drop(watching);
  }

  #[test]
  fn a_line_that_only_wraps_is_copied_as_one() {
    let screen = Screen::default();
    plays(&screen, "abcdefghijklmno  \nnext");
    screen.begin(at(2, 0), By::Letters);
    screen.select_to(at(2, 2));
    screen.end();
    assert_eq!(screen.selected().as_deref(), Some("cdefghijklmno\nne"));
  }

  #[test]
  fn a_double_press_takes_a_word_and_a_third_one_the_line() {
    let screen = Screen::default();
    plays(&screen, "(src/import/csv.rs) b");
    screen.begin(at(1, 1), By::clicks(2));
    assert!(!screen.end());
    assert_eq!(screen.selected().as_deref(), Some("src/import/csv.rs"));
    screen.begin(at(1, 1), By::clicks(3));
    assert_eq!(screen.selected().as_deref(), Some("(src/import/csv.rs) b"));
    screen.begin(at(1, 1), By::clicks(1));
    screen.end();
    assert_eq!(screen.selected(), None);
  }

  #[test]
  fn what_was_scrolled_by_while_one_selects_is_copied_too() {
    let screen = Screen::default();
    plays(&screen, &lines(12));
    screen.begin(at(6, 3), By::Letters);
    assert!(screen.select_to(at(0, 0)));
    plays(&screen, &lines(12));
    for _ in 0..3 {
      assert!(screen.scroll(-2));
      assert!(screen.is_waiting());
      plays(&screen, &lines(14));
      screen.select_to(at(0, 0));
    }
    assert!(!screen.end());
    let expected: Vec<String> = (2..11).map(|line| format!("line {line}")).collect();
    assert_eq!(screen.selected(), Some(format!("{}\nline 1", expected.join("\n"))));
  }

  #[test]
  fn a_letter_of_two_cells_is_selected_as_a_whole() {
    let screen = Screen::default();
    plays(&screen, "a港の時");
    screen.begin(
      At {
        across: 0.9,
        ..at(1, 0)
      },
      By::Letters,
    );
    screen.select_to(At {
      across: 0.9,
      ..at(4, 0)
    });
    screen.end();
    assert_eq!(screen.selected().as_deref(), Some("港の"));
  }
}
