/// A runner that has begun anew counts from 1 again, so the number alone does not tell whose output it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Which {
  pub number: u32,
  pub begun: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
  pub which: Which,
  pub can_go_to_terminal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
  pub number: u32,
  /// The answer of the runner that names a new task can come before the list that has it.
  pub awaits_its_row: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
  /// As it was listed last.
  pub task: Listed,
  pub was_chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
  NotReadYet,
  Row(Which),
  Output(Which),
  Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decided {
  pub shown: Shown,
  pub before: Option<Before>,
  /// Else another task that gets its number later would be taken for the chosen one.
  pub forgets_the_choice: bool,
}

pub fn decide(
  rows: &[Listed],
  is_read: bool,
  chosen: Option<Choice>,
  before: Option<Before>,
  has_output: impl Fn(Which) -> bool,
) -> Decided {
  let before = before.filter(|before| chosen.is_some() || !before.was_chosen);
  let number_before = before.map(|before| before.task.which.number);
  let is_lost = |choice: Choice| !choice.awaits_its_row || Some(choice.number) == number_before;
  let is_lost = is_read && chosen.is_some_and(is_lost);
  let chosen = chosen.map(|choice| choice.number);
  // By the number alone, for the runner is asked by it: whoever has it now takes the place of the one before.
  let listed = |number: Option<u32>| rows.iter().find(|row| Some(row.which.number) == number);
  let row = |row: &Listed| Decided {
    shown: Shown::Row(row.which),
    before: Some(Before {
      task: *row,
      was_chosen: chosen == Some(row.which.number),
    }),
    forgets_the_choice: is_lost && chosen != Some(row.which.number),
  };
  if let Some(stays) = listed(chosen).or_else(|| listed(number_before)) {
    return row(stays);
  }
  let gone = before.filter(|_| chosen.is_none() || chosen == number_before);
  let gone = gone.map(|before| before.task);
  let as_before = |shown| Decided {
    shown,
    before,
    forgets_the_choice: false,
  };
  if !is_read {
    return as_before(gone.map_or(Shown::NotReadYet, |gone| Shown::Output(gone.which)));
  }
  // Nothing else takes one that still runs out of the list: where the runner breaks off, it has ended before.
  let is_over = |gone: &Listed| !gone.can_go_to_terminal;
  if let Some(over) = gone.filter(|gone| is_over(gone) && has_output(gone.which)) {
    return as_before(Shown::Output(over.which));
  }
  rows.first().map_or(
    Decided {
      shown: Shown::Nothing,
      before: None,
      forgets_the_choice: is_lost,
    },
    row,
  )
}
