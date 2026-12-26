use std::iter;
use std::ops::RangeInclusive;
use std::time::Instant;

use lurq::app::events::{MouseButton, ScrollPhase};
use lurq::core::Signal;
use simpleharness_ui::code::Stands;
use simpleharness_ui::output::Printed;

use super::{Drags, ENDS, goes_on, numbered, output, printed};

const LEFT: f32 = 13.0;
const BELOW_THE_LAST_LINE: f32 = 194.0;

fn middle_of_line(lines_after_it: usize) -> f32 {
  196.0 - 8.0 - (lines_after_it as f32 + 0.5) * 18.0
}

fn lines(name: &str, range: RangeInclusive<usize>) -> String {
  let lines: Vec<_> = range.map(|number| format!("{name} {number}")).collect();
  lines.join("\n")
}

fn more(range: RangeInclusive<usize>) -> String {
  lines("more", range) + "\n"
}

fn grows(shown: &Signal<Printed>, text: &str) {
  shown.update(|printed| printed.pieces.push(text.into()));
}

impl Drags {
  fn built_pages(&self) -> Vec<String> {
    let mut elements = vec![self.tree.root().unwrap()];
    iter::from_fn(|| {
      let element = elements.pop()?;
      elements.extend(element.children());
      Some(element.text_content().map(str::to_owned))
    })
    .flatten()
    .filter(|text| !text.is_empty())
    .collect()
  }

  fn renders_without_a_layout(&mut self) {
    self.tree.mouse_move(LEFT, middle_of_line(1));
  }

  fn starts_to_wheel_to_the_end(&mut self) {
    // The way there takes time, and this clock stands.
    self.tree.set_animation_clock(Some(Instant::now()));
    self.tree.wheel(LEFT, 100.0, 0.0, -100_000.0, ScrollPhase::Scroll);
  }

  fn has_built(&self, line: &str) -> bool {
    self
      .built_pages()
      .iter()
      .any(|page| page.lines().any(|built| built == line))
  }
}

#[test]
fn code_output_keeps_what_is_selected_while_it_grows() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  let selected = lines("line", 393..=398);
  assert_eq!(drags.copied().as_ref(), Some(&selected));

  grows(&shown, &more(1..=100));
  drags.passes();
  assert!(drags.has_built("more 100"), "it follows its end");
  assert_eq!(drags.copied().as_ref(), Some(&selected), "all at once");
  for number in 101..=200 {
    grows(&shown, &more(number..=number));
    drags.passes();
  }
  assert!(drags.has_built("more 200"));
  assert_eq!(drags.copied().as_ref(), Some(&selected), "line by line");
  drags.scroll(-3600.0);
  assert_eq!(drags.copied(), Some(selected), "one looks at it again");
}

#[test]
fn code_output_keeps_what_is_selected_while_it_grows_twice_before_a_layout() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  grows(&shown, &more(1..=100));
  drags.renders_without_a_layout();
  grows(&shown, &more(101..=101));
  drags.passes();
  assert!(drags.has_built("more 101"));
  assert_eq!(drags.copied(), Some(lines("line", 393..=398)));
}

#[test]
fn code_output_keeps_what_is_selected_while_the_wheel_goes_to_its_end() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.scroll(-3500.0);
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  let selected = drags.copied();
  assert!(selected.is_some());
  drags.starts_to_wheel_to_the_end();
  grows(&shown, &more(1..=100));
  drags.passes();
  assert!(drags.has_built("more 100"));
  assert_eq!(drags.copied(), selected);
}

#[test]
fn code_output_keeps_what_is_selected_while_lines_come_that_are_higher_than_expected() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  // Each of them takes two rows, for the second word has no room beside the first.
  let long = format!("{} {}\n", "a".repeat(50), "b".repeat(50));
  grows(&shown, &long.repeat(150));
  drags.passes();
  assert_eq!(drags.copied(), Some(lines("line", 393..=398)));
}

#[test]
fn code_output_grows_while_one_selects() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.press((LEFT, middle_of_line(7)));
  drags.tree.mouse_move(ENDS, middle_of_line(2));
  drags.passes();
  grows(&shown, &more(1..=100));
  drags.passes();
  assert_eq!(drags.copied(), Some(lines("line", 393..=398)), "the button is down");
  drags.release((ENDS, middle_of_line(2)));
  let through = lines("line", 393..=400) + "\n" + &lines("more", 1..=98);
  assert_eq!(drags.copied(), Some(through));

  drags.press((ENDS, BELOW_THE_LAST_LINE));
  drags.tree.mouse_move(LEFT, middle_of_line(1));
  drags.tree.mouse_up(LEFT, middle_of_line(1), MouseButton::Left);
  drags.passes();
  let selected = drags.copied();
  assert_eq!(selected, Some(lines("more", 99..=100)));
  grows(&shown, &more(101..=200));
  drags.passes();
  assert_eq!(drags.copied(), selected);
}

fn part(name: &str) -> String {
  numbered(100).replace("line", name)
}

fn nine_parts() -> Signal<Printed> {
  let parts = (1..=9).map(|number| part(&format!("part {number} line")).into());
  Signal::new(Printed {
    pieces: parts.collect(),
    is_there: true,
    ..Printed::default()
  })
}

#[test]
fn code_output_keeps_what_is_selected_while_its_beginning_is_dropped() {
  let shown = nine_parts();
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  let selected = lines("part 9 line", 93..=98);
  assert_eq!(drags.copied().as_ref(), Some(&selected));
  for name in ["a", "b", "c", "d"] {
    goes_on(&shown, &part(name));
    drags.passes();
    assert!(drags.has_built(&format!("{name} 100")));
    assert_eq!(drags.copied().as_ref(), Some(&selected), "{name}");
  }
  goes_on(&shown, &part("e"));
  drags.passes();
  let few = drags.built_pages().len();
  assert!(few < 8, "{few}");
}

#[test]
fn code_output_keeps_what_is_selected_while_one_reads_beside_it() {
  let shown = nine_parts();
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  drags.scroll(-300.0);
  for name in ["a", "b", "c", "d", "e", "f"] {
    goes_on(&shown, &part(name));
    drags.passes();
  }
  assert!(drags.has_built("part 9 line 80") && !drags.has_built("f 100"));
  assert_eq!(drags.copied(), Some(lines("part 9 line", 93..=98)));
}

#[test]
fn code_output_keeps_what_is_selected_while_its_beginning_is_dropped_twice_before_a_layout() {
  let page = |name: &str| lines(name, 1..=32) + "\n";
  let shown = Signal::new(Printed {
    pieces: (1..=30)
      .map(|number| page(&format!("page {number} line")).into())
      .collect(),
    is_there: true,
    ..Printed::default()
  });
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  drags.scroll(-300.0);
  for _ in 0..6 {
    goes_on(&shown, &page("more"));
  }
  drags.renders_without_a_layout();
  goes_on(&shown, &page("more"));
  drags.passes();
  assert_eq!(drags.copied(), Some(lines("page 30 line", 25..=30)));
}

#[test]
fn code_output_builds_little_of_much_that_comes() {
  let shown = Signal::new(printed(&numbered(400)));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, middle_of_line(7)), (ENDS, middle_of_line(2)));
  grows(&shown, &more(1..=5000));
  drags.passes();
  let few = drags.built_pages().len();
  assert!(few < 8, "{few}");
  assert!(drags.has_built("more 5000"));
  assert_eq!(drags.copied(), Some(lines("line", 393..=398)));

  drags.drag((LEFT, middle_of_line(1)), (ENDS, middle_of_line(1)));
  assert_eq!(drags.copied().as_deref(), Some("more 4999"), "a press begins anew");

  let shown = Signal::new(printed(""));
  let mut drags = Drags::over(output(&shown, Stands::InChat));
  drags.drag((LEFT, 20.0), (ENDS, 20.0));
  for _ in 0..10 {
    grows(&shown, &more(1..=100));
    drags.passes();
  }
  let few = drags.built_pages().len();
  assert!(few < 8, "nothing was there to select: {few}");
}
