pub mod played;
mod screen;
/// It names no system. For a Mac it is switched on here once `src/terminal/mac.rs` starts a shell.
#[cfg(windows)]
mod shells;

use simpleharness_link::terminal::{Letters, Row, Size, View};

const SIZE: Size = Size { columns: 80, rows: 24 };

fn text(row: &Row) -> String {
  let letters = row.pieces.iter().map(|piece| match &piece.letters {
    Letters::Each(text) | Letters::One { text, .. } => &**text,
  });
  letters.collect()
}

/// Each line in one piece, however it is wrapped.
fn lines(views: &[View]) -> Vec<String> {
  let mut lines = vec![String::new()];
  for (_, row) in views.iter().flat_map(|view| &view.rows) {
    lines.last_mut().unwrap().push_str(&text(row));
    if !row.wraps {
      lines.push(String::new());
    }
  }
  while lines.last().is_some_and(String::is_empty) {
    lines.pop();
  }
  lines
}
