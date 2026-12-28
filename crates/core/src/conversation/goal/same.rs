const UNITS: [&str; 13] = [
  "ns", "us", "µs", "ms", "s", "sec", "secs", "seconds", "m", "min", "mins", "minutes", "h",
];

/// Two runs that come to the same print other times, and tests that run side by side end in another order.
pub fn without_times(printed: &str) -> String {
  let mut lines: Vec<_> = printed.lines().map(line).filter(|line| !line.is_empty()).collect();
  lines.sort_unstable();
  lines.join("\n")
}

fn line(line: &str) -> String {
  let words: Vec<_> = line.split_whitespace().collect();
  let is_of_thread = words.first() == Some(&"thread");
  let bare = |word: &str| {
    word
      .trim_matches(|letter: char| "()[]{},;:.".contains(letter))
      .to_owned()
  };
  let mut kept: Vec<&str> = Vec::new();
  for (at, word) in words.iter().enumerate() {
    let word_alone = bare(word);
    let has_unit_behind = || is_number(&word_alone) && words.get(at + 1).is_some_and(|next| is_unit(&bare(next)));
    let is_number_of_thread = is_of_thread && word.starts_with('(') && is_number(&word_alone);
    let is_address = word_alone.starts_with("0x");
    kept.push(
      match is_time(&word_alone) || is_number_of_thread || is_address || has_unit_behind() {
        true => "#",
        false => word,
      },
    );
  }
  kept.join(" ")
}

fn is_number(word: &str) -> bool {
  !word.is_empty() && word.starts_with(|letter: char| letter.is_ascii_digit()) && word.parse::<f64>().is_ok()
}

/// A single `m` or `h` behind a number that stands alone is more often a word than a unit.
fn is_unit(word: &str) -> bool {
  !matches!(word, "m" | "h") && UNITS.contains(&word)
}

fn is_time(word: &str) -> bool {
  is_clock(word) || is_length(word)
}

fn is_clock(word: &str) -> bool {
  let has_digits_around = |(before, after): (&str, &str)| {
    before.ends_with(|letter: char| letter.is_ascii_digit())
      && after.starts_with(|letter: char| letter.is_ascii_digit())
  };
  let is_of_a_time = |letter: char| letter.is_ascii_digit() || ":.,+-TZ".contains(letter);
  word.chars().all(is_of_a_time) && word.split_once(':').is_some_and(has_digits_around)
}

fn is_length(word: &str) -> bool {
  let mut rest = word;
  while !rest.is_empty() {
    let number = rest.find(|letter: char| !letter.is_ascii_digit() && letter != '.');
    let Some(number) = number.filter(|number| *number > 0) else {
      return false;
    };
    let behind = &rest[number..];
    let unit = behind
      .find(|letter: char| letter.is_ascii_digit())
      .unwrap_or(behind.len());
    if !UNITS.contains(&&behind[..unit]) {
      return false;
    }
    rest = &behind[unit..];
  }
  !word.is_empty()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn goal_sees_that_two_runs_came_to_the_same() {
    for (one, other) in [
      (
        "test a ... ok\ntest b ... FAILED\nfinished in 14.02s",
        "test b ... FAILED\ntest a ... ok\nfinished in 9.81s",
      ),
      ("Time: 3.2 seconds", "Time: 11 seconds"),
      ("took 1m30s", "took 58s"),
      ("[10:12:01] 3 failed", "[10:14:59] 3 failed"),
      ("2026-12-28T10:00:01Z error", "2026-12-28T11:00:01.5Z error"),
      ("thread 'a' (4711) panicked", "thread 'a' (815) panicked"),
      ("at 0x7ff61", "at 0x7ff72"),
      ("a\r\n", "a"),
    ] {
      assert_eq!(without_times(one), without_times(other), "{one}");
    }
  }

  #[test]
  fn goal_sees_what_two_runs_differ_in() {
    for (one, other) in [
      ("3 failed", "2 failed"),
      ("test a ... ok", "test a ... FAILED"),
      ("src/main.rs:12:5", "src/main.rs:13:5"),
      ("left: 3", "left: 4"),
      ("line 3 h", "line 4 h"),
      ("3s4x", "4s4x"),
    ] {
      assert_ne!(without_times(one), without_times(other), "{one}");
    }
  }
}
