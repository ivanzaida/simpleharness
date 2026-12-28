use lurq::components::Column;
use simpleharness_ui::helper_task::HelperTask;

use crate::support::Screen;

const WIDE: f32 = 496.0;

fn shown(from: &str, text: &str) -> Screen {
  let task = HelperTask {
    from: from.into(),
    text: text.into(),
    is_later: false,
  };
  Screen::of((520, 900), move |_| {
    Column::new().width(WIDE).id("task").child(task.clone()).into()
  })
}

#[test]
fn helper_task_is_as_large_as_drawn() {
  let mut short = shown("Claude Code", "Add tests for read_rows.");
  assert_eq!(short.text("task"), "Task from Claude Code Add tests for read_rows.");
  let one = short.bounds("task").height;
  assert!((one - 56.0).abs() <= 1.5, "{one}");
  let mut drawn = shown(
    "Claude Code",
    "Add tests for read_rows: a file that ends with a newline, one that doesn’t, and one with only a header.",
  );
  let two = drawn.bounds("task").height;
  assert!((two - 76.0).abs() <= 1.5, "{two}");
}

#[test]
fn helper_task_says_of_a_later_one_only_whom_it_is_from() {
  let later = HelperTask {
    from: "Claude Code".into(),
    text: "Skip it.".into(),
    is_later: true,
  };
  let screen = Screen::of((520, 300), move |_| {
    Column::new().width(WIDE).id("task").child(later.clone()).into()
  });
  assert_eq!(screen.text("task"), "From Claude Code Skip it.");
}

#[test]
fn helper_task_shows_a_text_of_any_length() {
  let lines: Vec<_> = (1..=200).map(|line| format!("{line}. {}", "row ".repeat(60))).collect();
  let mut long = shown("Claude Code", &format!("{}\n\n", lines.join("\n")));
  assert!(long.sticks_out_of("task").is_empty());
  assert!(long.bounds("task").height > 200.0 * 3.0 * 19.0);
  let mut one_word = shown(&"Claude".repeat(50), &"timetable".repeat(500));
  let out = one_word.sticks_out_of("task");
  assert!(out.is_empty(), "{out:#?}");
  assert!(one_word.bounds("task").height > 1000.0);
}

#[test]
fn helper_task_writes_out_what_hides() {
  let screen = shown("Claude\u{200b} Code", "Read notes\u{202e}txt.exe\r\nthen stop");
  assert_eq!(
    screen.text("task"),
    "Task from Claude\\u{200B} Code Read notes\\u{202E}txt.exe\nthen stop"
  );
}
