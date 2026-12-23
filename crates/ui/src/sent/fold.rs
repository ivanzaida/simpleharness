pub const ROWS: usize = 12;
const ROWS_NOT_WORTH_A_BUTTON: usize = 3;
/// All of a large file would hold up the window.
const ROWS_A_PRESS: usize = 1000;
const LETTERS_IN_WIDEST_ROW: usize = 96;

pub struct Fold {
  pub shown: String,
  pub is_whole: bool,
  pub rows_after_press: usize,
  pub hidden_note: Option<String>,
}

impl Fold {
  pub fn of(text: &str, rows: usize) -> Self {
    let end = match end_of(text, rows + ROWS_NOT_WORTH_A_BUTTON) {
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
      rows_after_press: if rows < ROWS_A_PRESS {
        ROWS_A_PRESS
      } else {
        rows + ROWS_A_PRESS
      },
      hidden_note: hidden
        .lines()
        .find(|line| says_what_the_runner_left_out(line))
        .map(str::to_owned),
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
    if let Some((cut, _)) = letters.nth(left * LETTERS_IN_WIDEST_ROW)
      && !line[cut..].trim_end().is_empty()
    {
      return end + cut;
    }
    let letters = line.trim_end().chars().count();
    left -= letters.div_ceil(LETTERS_IN_WIDEST_ROW).clamp(1, left);
    end += line.len();
  }
  end
}

fn says_what_the_runner_left_out(line: &str) -> bool {
  let begins = ["[Cut here", "[This is the first ", "[This is part "];
  line.ends_with(']')
    && (begins.iter().any(|begin| line.starts_with(begin)) || line.starts_with('[') && line.contains("left out here"))
}
