use std::borrow::Cow;

use simpleharness_ui::words::grouped;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tested {
  pub passed: usize,
  pub failed: usize,
}

impl Tested {
  pub fn words(self) -> String {
    match self.failed {
      0 => format!("{} passed", grouped(self.passed)),
      failed => format!("{} failed", grouped(failed)),
    }
  }

  fn add(&mut self, word: &str, many: usize) {
    match word {
      "passed" | "succeeded" => self.passed += many,
      "failed" | "error" | "errors" => self.failed += many,
      _ => {}
    }
  }
}

/// Of several runs in one output, such as those of a workspace, the numbers are added up.
pub fn tested(output: &str) -> Option<Tested> {
  let output = without_codes(output);
  let mut runs: Vec<Tested> = Vec::new();
  let (mut dotnet, mut whole_dotnet) = (Vec::new(), None);
  let mut lines = output.lines().map(str::trim).peekable();
  while let Some(line) = lines.next() {
    if let Some(rest) = line.strip_prefix("Test summary: ") {
      whole_dotnet = Some(named(rest));
    } else if line.starts_with("Total tests: ") {
      let mut run = Tested::default();
      while let Some((word, many)) = lines.peek().and_then(|line| name_and_number(line)) {
        run.add(&word, many);
        lines.next();
      }
      dotnet.push(run);
    } else if let Some((_, rest)) = line
      .split_once("! ")
      .filter(|(word, rest)| matches!(*word, "Passed" | "Failed") && rest.contains("Total:"))
    {
      dotnet.push(named(rest.trim_start_matches([' ', '-'])));
    } else {
      runs.extend(
        cargo(line)
          .or_else(|| jest(line))
          .or_else(|| vitest(line))
          .or_else(|| pytest(line)),
      );
    }
  }
  match whole_dotnet {
    Some(whole) => runs.push(whole),
    None => runs.extend(dotnet),
  }
  let together = |one: Tested, other: Tested| Tested {
    passed: one.passed + other.passed,
    failed: one.failed + other.failed,
  };
  runs.into_iter().reduce(together)
}

fn cargo(line: &str) -> Option<Tested> {
  let (_, numbers) = line.strip_prefix("test result: ")?.split_once(". ")?;
  let mut run = Tested::default();
  for (many, word) in numbers.split(';').filter_map(number_and_words) {
    run.add(word, many);
  }
  Some(run)
}

fn jest(line: &str) -> Option<Tested> {
  let numbers = line.strip_prefix("Tests:")?;
  numbers.ends_with(" total").then(|| listed(numbers, ',')).flatten()
}

fn vitest(line: &str) -> Option<Tested> {
  let (numbers, total) = line.strip_prefix("Tests ")?.rsplit_once(" (")?;
  total.strip_suffix(')')?.parse::<usize>().ok()?;
  listed(numbers, '|')
}

fn pytest(line: &str) -> Option<Tested> {
  let (numbers, time) = line.trim_matches(['=', ' ']).rsplit_once(" in ")?;
  let seconds = time.split_once('s')?.0;
  seconds.parse::<f64>().ok()?;
  let is_known = |(_, words): (usize, &str)| {
    let word = words.rsplit(' ').next().unwrap_or_default();
    let counted = [
      "passed",
      "failed",
      "error",
      "errors",
      "skipped",
      "deselected",
      "xfailed",
      "xpassed",
    ];
    counted.contains(&word) || matches!(word, "warning" | "warnings" | "rerun")
  };
  let all_known = numbers
    .split(',')
    .all(|part| number_and_words(part).is_some_and(is_known));
  all_known.then(|| listed(numbers, ',')).flatten()
}

fn listed(numbers: &str, between: char) -> Option<Tested> {
  let mut run = Tested::default();
  let mut is_run = false;
  for part in numbers.split(between) {
    let (many, word) = number_and_words(part)?;
    is_run |= matches!(word, "passed" | "failed" | "error" | "errors");
    run.add(word, many);
  }
  is_run.then_some(run)
}

fn named(numbers: &str) -> Tested {
  let mut run = Tested::default();
  for (word, many) in numbers.split(',').filter_map(name_and_number) {
    run.add(&word, many);
  }
  run
}

fn number_and_words(part: &str) -> Option<(usize, &str)> {
  let (many, words) = part.trim().split_once(' ')?;
  Some((many.parse().ok()?, words))
}

fn name_and_number(part: &str) -> Option<(String, usize)> {
  let (word, many) = part.split_once(':')?;
  let many = many.trim().parse().ok()?;
  Some((word.trim().to_ascii_lowercase(), many))
}

fn without_codes(text: &str) -> Cow<'_, str> {
  if !text.contains('\u{1b}') {
    return text.into();
  }
  let mut parts = text.split('\u{1b}');
  let mut plain = parts.next().unwrap_or_default().to_owned();
  for part in parts {
    let after = |begin: char, is_end: fn(char) -> bool| {
      let code = part.strip_prefix(begin)?;
      Some(code.split_once(is_end).map_or("", |(_, rest)| rest))
    };
    let colour = after('[', |letter| ('@'..='~').contains(&letter));
    let title = || after(']', |letter| letter == '\u{7}');
    plain.push_str(colour.or_else(title).unwrap_or(part));
  }
  plain.into()
}
