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
      "passed" | "succeeded" => self.passed = self.passed.saturating_add(many),
      "failed" | "error" | "errors" => self.failed = self.failed.saturating_add(many),
      _ => {}
    }
  }
}

/// Of several runs in one output, such as those of a workspace, the numbers are added up.
pub fn tested(output: &str) -> Option<Tested> {
  let mut runs: Vec<Tested> = Vec::new();
  let (mut dotnet, mut dotnet_summaries) = (Vec::new(), Vec::new());
  let mut lines = output.lines().map(str::trim).peekable();
  while let Some(line) = lines.next() {
    if let Some(rest) = line.strip_prefix("Test summary: ") {
      dotnet_summaries.push(named(rest));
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
  runs.extend(if dotnet_summaries.is_empty() {
    dotnet
  } else {
    dotnet_summaries
  });
  let together = |one: Tested, other: Tested| Tested {
    passed: one.passed.saturating_add(other.passed),
    failed: one.failed.saturating_add(other.failed),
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
