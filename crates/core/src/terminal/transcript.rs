use std::collections::VecDeque;
use std::mem;

use super::screen::Screen;

/// To the beginning of the line, and nothing is left of it.
const AGAIN: &str = "\r\x1b[K";

/// What a console prints as one text, as if it had come through a pipe. It is made of what stands on the screen in the end, so a
/// console that prints its screen again does not double it. What a program draws on the second screen is not in it.
///
/// A line that another one is written over above the cursor is there a second time, as it was when it left the screen.
pub struct Transcript {
  /// The row in which the next line begins. All before it are told.
  next: u64,
  /// The last lines before that which are still on the screen, as they were told.
  on_screen: VecDeque<String>,
  /// What was told of the line at `next`, while it was not yet complete.
  begun: String,
  waits: String,
  away: Option<Place>,
}

/// Of `next`, in lines and not in rows, for those change with the width.
#[derive(Clone, Copy)]
pub struct Place {
  from_cursor: i64,
}

impl Transcript {
  pub fn from(first: u64) -> Self {
    Self {
      next: first,
      on_screen: VecDeque::new(),
      begun: String::new(),
      waits: String::new(),
      away: None,
    }
  }

  pub fn take(&mut self) -> String {
    mem::take(&mut self.waits)
  }

  /// Lines that go above the screen do not change any more.
  pub fn goes_up_to_screen(&mut self, screen: &Screen) {
    let top = screen.first_on_screen();
    if self.next < screen.first_kept() {
      self.next = screen.first_kept();
      self.on_screen.clear();
    }
    let mut row = self.next;
    let mut rows: Vec<_> = (0..self.on_screen.len())
      .map(|_| {
        row = screen.line_before(row);
        row
      })
      .collect();
    while let Some(row) = rows.pop().filter(|row| screen.line(*row).1 <= top) {
      let (Some(told), (now, _)) = (self.on_screen.pop_front(), screen.line(row)) else {
        break;
      };
      if told != now {
        self.corrects(&now);
      }
    }
    while self.next < top {
      let (text, end) = screen.line(self.next);
      if end > top {
        break;
      }
      self.completes(&text);
      self.next = end;
    }
  }

  pub fn goes_up_to_cursor(&mut self, screen: &Screen) {
    self.goes_up_to_screen(screen);
    let cursor = screen.cursor_row();
    while self.next <= cursor {
      let (text, end) = screen.line(self.next);
      if end > cursor {
        self.begins(text);
        break;
      }
      self.completes(&text);
      self.on_screen.push_back(text);
      self.next = end;
    }
  }

  pub fn goes_to_the_end(&mut self, screen: &Screen) {
    self.goes_up_to_screen(screen);
    let mut row = self.next;
    for _ in 0..self.on_screen.len() {
      row = screen.line_before(row);
    }
    for told in mem::take(&mut self.on_screen) {
      let (now, end) = screen.line(row);
      if told != now {
        self.corrects(&now);
      }
      row = end;
    }
    let last = screen.last_with_text();
    while self.next <= last {
      let (text, end) = screen.line(self.next);
      match end > last {
        true => self.begins(text),
        false => self.completes(&text),
      }
      self.next = end;
    }
  }

  pub fn place(&self, screen: &Screen) -> Place {
    let cursor = screen.line_with(screen.cursor_row());
    let (mut row, mut lines) = (self.next, 0);
    while row < cursor {
      row = screen.line(row).1;
      lines -= 1;
    }
    while row > cursor {
      row = screen.line_before(row);
      lines += 1;
    }
    Place { from_cursor: lines }
  }

  pub fn is_at(&mut self, place: Place, screen: &Screen) {
    let mut row = screen.line_with(screen.cursor_row());
    for _ in 0..-place.from_cursor {
      row = screen.line_before(row);
    }
    for _ in 0..place.from_cursor {
      row = screen.line(row).1;
    }
    self.next = row;
  }

  pub fn goes_away(&mut self, screen: &Screen) {
    self.goes_up_to_cursor(screen);
    self.away = Some(self.place(screen));
  }

  pub fn comes_back(&mut self, screen: &Screen) {
    if let Some(place) = self.away.take() {
      self.is_at(place, screen);
    }
  }

  fn begins(&mut self, text: String) {
    match text.strip_prefix(&*self.begun) {
      Some(more) => self.waits.push_str(more),
      None => {
        self.waits.push_str(AGAIN);
        self.waits.push_str(&text);
      }
    }
    self.begun = text;
  }

  fn completes(&mut self, text: &str) {
    self.begins(text.to_owned());
    self.waits.push('\n');
    self.begun.clear();
  }

  fn corrects(&mut self, now: &str) {
    if now.is_empty() {
      return;
    }
    if !self.begun.is_empty() {
      self.waits.push_str(AGAIN);
    }
    self.waits.push_str(now);
    self.waits.push('\n');
    self.waits.push_str(&self.begun);
  }
}
