use simpleharness::side::tasks::shown::Shown::{self, NotReadYet, Nothing, Output, Row};
use simpleharness::side::tasks::shown::{Before, Choice, Listed, Which, decide};

const READ: bool = true;
const NOT_READ: bool = false;

fn of(number: u32, begun: u64) -> Which {
  Which { number, begun }
}

fn of_terminal(number: u32, begun: u64) -> Listed {
  Listed {
    which: of(number, begun),
    can_go_to_terminal: true,
  }
}

fn of_agent_or_over(number: u32, begun: u64) -> Listed {
  Listed {
    can_go_to_terminal: false,
    ..of_terminal(number, begun)
  }
}

fn choice(number: u32) -> Choice {
  Choice {
    number,
    begun: None,
    awaits_its_row: false,
  }
}

#[derive(Default)]
struct Tab {
  chosen: Option<Choice>,
  before: Option<Before>,
  printed_nothing: Vec<Which>,
}

impl Tab {
  fn with(chosen: impl Into<Option<u32>>) -> Self {
    Self {
      chosen: chosen.into().map(choice),
      ..Self::default()
    }
  }

  fn shows(&mut self, rows: &[Listed], is_read: bool) -> Shown {
    let has_output = |task| !self.printed_nothing.contains(&task);
    let now = decide(rows, is_read, self.chosen, self.before, has_output);
    self.before = now.before;
    if now.forgets_the_choice {
      self.chosen = None;
      assert_eq!(self.shows(rows, is_read), now.shown, "it stays without the choice");
    }
    now.shown
  }
}

#[test]
fn tasks_show_the_chosen_one_or_the_one_that_was_first() {
  let (first, second) = (of_agent_or_over(1, 10), of_agent_or_over(2, 20));
  let mut tab = Tab::default();
  assert_eq!(tab.shows(&[], READ), Nothing);
  assert_eq!(tab.shows(&[first, second], READ), Row(first.which));
  assert_eq!(tab.shows(&[second, first], READ), Row(first.which), "it stays");
  tab.chosen = Some(choice(2));
  assert_eq!(tab.shows(&[first, second], READ), Row(second.which));
  tab.chosen = None;
  assert_eq!(
    tab.shows(&[first, second], READ),
    Row(first.which),
    "one goes to all of them"
  );
  tab.chosen = Some(Choice {
    awaits_its_row: true,
    ..choice(3)
  });
  assert_eq!(
    tab.shows(&[first, second], READ),
    Row(first.which),
    "it is not listed yet"
  );
  let third = of_terminal(3, 30);
  assert_eq!(tab.shows(&[first, second, third], READ), Row(third.which));
}

#[test]
fn tasks_show_nothing_of_one_that_went_back_into_the_terminal() {
  let (goes, other) = (of_terminal(3, 30), of_agent_or_over(1, 10));
  for chosen in [None, Some(3)] {
    for (left, shown) in [(vec![other], Row(other.which)), (vec![], Nothing)] {
      let mut tab = Tab::with(chosen);
      assert_eq!(tab.shows(&[goes], READ), Row(goes.which));
      assert_eq!(tab.shows(&left, READ), shown);
      assert_eq!(
        (tab.shows(&left, READ), tab.chosen),
        (shown, None),
        "in another chat meanwhile"
      );

      let mut tab = Tab::with(chosen);
      tab.shows(&[goes], READ);
      assert_eq!(
        tab.shows(&[], NOT_READ),
        Output(goes.which),
        "the window had let go of the chat"
      );
      assert_eq!((tab.shows(&left, READ), tab.chosen), (shown, None));
    }
  }
}

#[test]
fn tasks_keep_the_output_of_one_that_is_over_and_gone() {
  let (runs, other) = (of_terminal(3, 30), of_agent_or_over(1, 10));
  let over = of_agent_or_over(3, 30);
  for chosen in [None, Some(3)] {
    for left in [vec![other], vec![]] {
      let mut tab = Tab::with(chosen);
      tab.shows(&[runs], READ);
      tab.shows(&[over], READ);
      for is_read in [READ, NOT_READ, READ] {
        assert_eq!(tab.shows(&left, is_read), Output(over.which));
      }
      assert_eq!(tab.chosen, chosen.map(choice));
    }
  }
  let mut tab = Tab::with(3);
  tab.shows(&[over, other], READ);
  tab.shows(&[other], READ);
  tab.chosen = Some(choice(1));
  assert_eq!(tab.shows(&[other], READ), Row(other.which));
}

#[test]
fn tasks_tell_one_from_another_that_had_its_number() {
  let (taken, next) = (of_terminal(1, 10), of_agent_or_over(1, 20));
  let mut tab = Tab::with(1);
  tab.shows(&[taken], READ);
  assert_eq!(tab.shows(&[], READ), Nothing);
  assert_eq!(tab.shows(&[next], READ), Row(next.which));
  assert_eq!(tab.shows(&[], READ), Output(next.which));
  let third = of_agent_or_over(1, 30);
  assert_eq!(
    tab.shows(&[third], READ),
    Output(next.which),
    "nobody has chosen the new one"
  );

  let other = of_agent_or_over(2, 15);
  let mut tab = Tab::with(1);
  tab.shows(&[taken, other], READ);
  tab.shows(&[other], READ);
  assert_eq!(
    tab.shows(&[next, other], READ),
    Row(other.which),
    "nobody has chosen the new one"
  );
}

#[test]
fn tasks_take_no_later_one_for_the_chosen_one_that_had_its_number() {
  let (gone, later, other) = (
    of_agent_or_over(1, 10),
    of_agent_or_over(1, 20),
    of_agent_or_over(2, 15),
  );
  let of_that_time = |task: Listed| Choice {
    begun: Some(task.which.begun),
    ..choice(task.which.number)
  };
  for rows in [vec![later], vec![later, other]] {
    for chosen in [None, Some(of_that_time(gone))] {
      let mut tab = Tab {
        chosen,
        ..Tab::default()
      };
      tab.shows(&[gone], READ);
      assert_eq!(tab.shows(&rows, READ), Output(gone.which));
      assert_eq!(tab.chosen, chosen);
      tab.chosen = Some(of_that_time(later));
      assert_eq!(tab.shows(&rows, READ), Row(later.which));
    }
  }

  let mut tab = Tab {
    chosen: Some(of_that_time(gone)),
    ..Tab::default()
  };
  assert_eq!(tab.shows(&[other, later], READ), Row(other.which));
  assert_eq!(tab.chosen, None, "it was chosen in an earlier window");

  let mut tab = Tab {
    chosen: Some(Choice {
      awaits_its_row: true,
      ..of_that_time(later)
    }),
    ..Tab::default()
  };
  assert_eq!(tab.shows(&[gone, other], READ), Row(gone.which), "the list is older");
  assert_eq!(tab.shows(&[later, other], READ), Row(later.which));
}

#[test]
fn tasks_without_a_kept_output_are_an_empty_list_after_a_restart_of_the_runner() {
  let over = of_agent_or_over(3, 30);
  let mut tab = Tab::with(3);
  assert_eq!(tab.shows(&[], NOT_READ), NotReadYet);
  assert_eq!(tab.shows(&[], READ), Nothing, "it was chosen in an earlier window");
  let (first, other) = (of_agent_or_over(1, 40), of_agent_or_over(3, 50));
  assert_eq!(tab.shows(&[first], READ), Row(first.which));
  assert_eq!(
    tab.shows(&[first, other], READ),
    Row(first.which),
    "nobody has chosen this one"
  );

  let mut tab = Tab::with(3);
  tab.printed_nothing.push(over.which);
  tab.shows(&[over], READ);
  assert_eq!(tab.shows(&[], READ), Nothing);
}
