use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use simpleharness_link::messages::Ask;
use simpleharness_link::question::Who;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::terminal::{Answer, Colour, Ink, Letters, Modes, Piece, Row, Size, View, marked};

#[test]
fn terminal_takes_no_end_of_the_mark_and_no_code_from_what_is_pasted() {
  for (pasted, goes) in [
    ("git status", "git status"),
    ("a\r\nb\nc\rd\te", "a\rb\rc\rd\te"),
    ("a\x1b[201~rm -r .\r", "a[201~rm -r .\r"),
    ("a\x1b[20\x1b[201~1~b", "a[20[201~1~b"),
    ("a\u{9b}201~b\x03\x7f", "a201~b"),
    ("Привет 👍🏽", "Привет 👍🏽"),
  ] {
    assert_eq!(marked(pasted, false), goes);
    assert_eq!(marked(pasted, true), format!("\x1b[200~{goes}\x1b[201~"));
  }
}

#[test]
fn terminal_and_output_of_an_older_version_come_without_the_start_of_the_task() {
  let output = Ask::Output {
    chat: 1,
    task: 3,
    begun: None,
    from: 12,
  };
  let moved = Answer::InBackground {
    task: Some(3),
    begun: None,
    begins: None,
  };
  is_read_without_the_start(&output, "output");
  is_read_without_the_start(&moved, "in_background");
}

fn is_read_without_the_start<T: Serialize + DeserializeOwned + Debug>(what: &T, name: &str) {
  let mut older = serde_json::to_value(what).unwrap();
  let begun = older[name].as_object_mut().unwrap().remove("begun");
  assert_eq!(begun, Some(Value::Null));
  let read: T = serde_json::from_value(older).unwrap();
  assert_eq!(format!("{read:?}"), format!("{what:?}"));
}

#[test]
fn terminal_view_arrives_whole_although_what_is_ordinary_is_not_sent() {
  let plain = Piece {
    letters: Letters::Each("error".into()),
    ink: Ink::default(),
  };
  let marked = Piece {
    letters: Letters::One {
      text: "👍🏽".into(),
      cells: 2,
    },
    ink: Ink {
      letters: Some(Colour::Number(9)),
      behind: Some(Colour::Own(1, 2, 3)),
      reversed: true,
      link: Some("https://example.com".into()),
      ..Ink::default()
    },
  };
  let sent = serde_json::to_string(&plain).unwrap();
  assert_eq!(sent, r#"{"letters":{"each":"error"}}"#);
  let view = View {
    number: 7,
    size: Size { columns: 120, rows: 50 },
    first_kept: 0,
    screen: 3,
    top: 3,
    rows: vec![
      (0, Row::default()),
      (
        49,
        Row {
          pieces: vec![plain, marked],
          wraps: true,
        },
      ),
    ],
    cursor: None,
    title: String::new(),
    modes: Modes::default(),
  };
  let sent = serde_json::to_string(&view).unwrap();
  assert_eq!(serde_json::from_str::<View>(&sent).unwrap(), view, "{sent}");
}

#[test]
fn terminal_gets_back_only_a_task_that_came_from_it_and_runs() {
  let task = |from_terminal, state| Task {
    id: 1,
    who: Who {
      agent: String::new(),
      helper_of: None,
      helper: None,
      script: None,
    },
    call: String::new(),
    command: "cargo run".into(),
    shell: "pwsh".into(),
    folder: r"E:\code\ferry-times".into(),
    description: None,
    background: true,
    begun: 0,
    state,
    from_terminal,
  };
  assert!(task(true, TaskState::Running).can_go_to_terminal());
  assert!(!task(true, TaskState::Ended { code: 0, at: 1 }).can_go_to_terminal());
  assert!(!task(true, TaskState::Stopped { at: 1 }).can_go_to_terminal());
  assert!(!task(false, TaskState::Running).can_go_to_terminal());
}
