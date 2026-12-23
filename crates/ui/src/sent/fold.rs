pub const ROWS: usize = 12;
/// So little more is shown at once, rather than kept behind a button.
const SPARE: usize = 3;
/// What one press brings. All of a large file would hold up the window.
const MORE: usize = 1000;
/// The letters of code in a row where a chat is as wide as it gets.
const ROW: usize = 96;

pub struct Fold {
  pub shown: String,
  pub is_whole: bool,
  pub rows_after_press: usize,
  pub hidden_note: Option<String>,
}

impl Fold {
  pub fn of(text: &str, rows: usize) -> Self {
    let end = match end_of(text, rows + SPARE) {
      end if end == text.len() => end,
      _ => end_of(text, rows),
    };
    let (shown, hidden) = text.split_at(end);
    let is_whole = hidden.is_empty();
    let ends_in_a_line = !is_whole && !shown.ends_with('\n');
    let shown = shown.strip_suffix('\n').unwrap_or(shown);
    Self {
      shown: shown.to_owned() + if ends_in_a_line { "…" } else { "" },
      is_whole,
      rows_after_press: if rows < MORE { MORE } else { rows + MORE },
      hidden_note: hidden.lines().find(|line| is_note(line)).map(str::to_owned),
    }
  }
}

fn end_of(text: &str, rows: usize) -> usize {
  let mut left = rows;
  let mut end = 0;
  for line in text.split_inclusive('\n') {
    if left == 0 {
      break;
    }
    let mut letters = line.char_indices();
    if let Some((cut, _)) = letters.nth(left * ROW)
      && !line[cut..].trim_end().is_empty()
    {
      return end + cut;
    }
    let letters = line.trim_end().chars().count();
    left -= letters.div_ceil(ROW).clamp(1, left);
    end += line.len();
  }
  end
}

/// Each way in which the runner says that it has left something out.
fn is_note(line: &str) -> bool {
  let begins = ["[Cut here", "[This is the first ", "[This is part "];
  line.ends_with(']')
    && (begins.iter().any(|begin| line.starts_with(begin)) || line.starts_with('[') && line.contains("left out here"))
}
