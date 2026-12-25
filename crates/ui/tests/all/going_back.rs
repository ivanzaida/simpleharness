use std::sync::Arc;
use std::time::Duration;

use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::Element;
use lurq::node::color::Color;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::settings::Theme;
use simpleharness_ui::going_back::GoingBack;
use simpleharness_ui::screen::now;
use simpleharness_ui::theme::{NOT_NOW, Shade};

use crate::drawn::THEMES;
use crate::support::Screen;

const MINUTE: u64 = 60_000;
const WIDTH_IN_THE_QUESTION: f32 = 432.0;
const STAYS: [(Stays, &str); 7] = [
  (Stays::ChangedSince, "changed since, stays as it is"),
  (Stays::MayHoldKeys, "may hold keys, stays as it is"),
  (Stays::TooLarge, "too large, stays as it is"),
  (Stays::OutOfReach, "out of reach, stays as it is"),
  (Stays::NotKept, "not kept, stays as it is"),
  (Stays::CannotBeWritten, "cannot be written, stays as it is"),
  (Stays::GoesWithAnother, "goes with another, stays as it is"),
];

fn returning(path: &str, what: Returns) -> Returning {
  let path = path.to_owned();
  Returning { path, what }
}

fn two() -> Vec<Returning> {
  let lines = Some(Lines { added: 1, removed: 1 });
  vec![
    returning("src/import/csv.rs", Returns::AsItWas(lines)),
    returning("tests/csv_rows.rs", Returns::IsDeleted),
  ]
}

fn says(screen: &Screen, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

fn asked(text: &str, pictures: usize, files: Option<Vec<Returning>>) -> GoingBack {
  GoingBack {
    id: "back".into(),
    text: text.into(),
    pictures,
    at_in_ms: now() - 14 * MINUTE,
    planned_by: None,
    files: files.map(Arc::from),
    puts_back: Signal::new(true),
    is_under_way: false,
  }
}

fn shown(theme: Theme, width: f32, asked: GoingBack) -> Screen {
  Screen::in_theme(theme, (width as u32 + 80, 700), move |_| {
    let asked = Element::from(asked.clone());
    Column::new().padding(40.0).width(width + 80.0).child(asked).into()
  })
}

#[track_caller]
fn painted(screen: &mut Screen, id: &str, says: &str) -> (Quad, Color) {
  let row = screen.bounds(id);
  let found = screen.painted().into_iter().find_map(|quad| match &quad.content {
    QuadContent::Text { text, style, .. } if text.contains(says) => {
      let colour = style.color;
      (row.y..row.y + row.height).contains(&quad.y).then_some((quad, colour))
    }
    _ => None,
  });
  found.unwrap_or_else(|| panic!("{id} does not say “{says}”"))
}

#[test]
fn going_back_to_before_the_message_of_an_agent_brings_nothing_back() {
  let own = GoingBack {
    planned_by: Some("Claude Code".into()),
    ..asked("Look whether the new files are there.", 0, Some(Vec::new()))
  };
  let texts = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, own).texts();
  assert!(texts.contains("Look whether the new files are there."), "{texts}");
  let says = "are gone for good. Claude Code has planned it, so nothing of it is put into the message box.";
  assert!(texts.contains(says), "{texts}");
}

#[test]
fn going_back_says_what_goes_and_what_comes_back() {
  let gone = "This message and all that came after it are gone for good.";
  for (text, pictures, begins, comes_back) in [
    (
      "Fix it.\nThen test it.",
      0,
      "Fix it. Then test it.",
      "Its text is put back into the message box.",
    ),
    (
      "  Fix it.",
      2,
      "Fix it.",
      "Its text and its pictures are put back into the message box.",
    ),
    (" ", 2, "2 pictures", "Its pictures are put back into the message box."),
  ] {
    let mut screen = shown(
      Theme::Dark,
      WIDTH_IN_THE_QUESTION,
      asked(text, pictures, Some(Vec::new())),
    );
    let texts = screen.texts();
    assert!(
      texts.contains(begins) && texts.contains("14 minutes ago"),
      "{text:?}: {texts}"
    );
    assert!(texts.contains(&format!("{gone} {comes_back}")), "{text:?}: {texts}");
    assert!(texts.contains("What a command has changed stays as it is."));
    assert!(!screen.is_there("back-files"), "there is no file to put back");
  }
}

#[test]
fn going_back_names_each_file_with_what_happens_to_it() {
  let moved = Returns::To {
    path: "src/old.rs".to_owned(),
    lines: Some(Lines { added: 3, removed: 0 }),
  };
  let mut files = two();
  files.push(returning("new.rs", moved));
  files.push(returning("docs/import.md", Returns::ComesBack));
  let mut screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, asked("Fix it.", 0, Some(files)));
  screen.hold_still();
  assert_eq!(screen.label("back-files"), "Put 4 files back as they were");
  let rows = [0, 1, 2, 3].map(|at| says(&screen, &format!("back-{at}")));
  let expected = [
    "csv.rs · src/import +1 −1",
    "csv_rows.rs · tests new, is deleted",
    "new.rs +3 moved, goes back",
    "import.md · docs deleted, comes back",
  ];
  assert_eq!(rows, expected);
  screen.hover("back-2");
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("new.rs goes back to src/old.rs"));

  let mut screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, asked("Fix it.", 0, None));
  assert!(screen.shows("Looking at the files") && !screen.is_there("back-files"));
}

#[test]
fn going_back_gives_the_reason_for_each_file_that_stays_and_does_not_count_it() {
  let staying = STAYS.map(|(why, _)| returning("src/a.rs", Returns::Stays(why)));
  let alone = asked("Fix it.", 0, Some(staying.to_vec()));
  let mut screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, alone);
  assert!(screen.shows("No file is put back") && !screen.is_there("back-files"));
  screen.click("back-more");
  for (at, (_, reason)) in STAYS.into_iter().enumerate() {
    assert_eq!(says(&screen, &format!("back-{at}")), format!("a.rs · src {reason}"));
  }

  for theme in THEMES {
    let files = [&staying[..2], &two(), &two()].concat();
    let mut screen = shown(theme, WIDTH_IN_THE_QUESTION, asked("Fix it.", 0, Some(files)));
    assert_eq!(screen.label("back-files"), "Put 4 files back as they were");
    let [soft, text] = [Shade::Soft, Shade::Text].map(|shade| shade.value(theme));
    assert_eq!(painted(&mut screen, "back-0", "a.rs").1, soft);
    assert_eq!(painted(&mut screen, "back-2", "csv.rs").1, text);
    screen.settle();
    screen.picture(&format!("going-back-many-{theme:?}"));
  }
}

#[test]
fn going_back_shows_four_files_and_the_others_on_a_press() {
  let files = |many: usize| {
    let files = (0..many).map(|at| returning(&format!("{at}.rs"), Returns::IsDeleted));
    asked("Fix it.", 0, Some(files.collect()))
  };
  let screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, files(4));
  assert!(!screen.is_there("back-more"));
  let mut screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, files(8));
  assert!(screen.is_there("back-3") && !screen.is_there("back-4"));
  assert_eq!(says(&screen, "back-more"), "Show more · 4");
  screen.click("back-more");
  screen.settle();
  assert!(screen.is_there("back-7"));
  assert_eq!(says(&screen, "back-more"), "Show less");
}

#[test]
fn going_back_dims_the_files_with_the_switch_off() {
  let asked = asked("Fix it.", 0, Some(two()));
  let puts_back = asked.puts_back.clone();
  let mut screen = shown(Theme::Dark, WIDTH_IN_THE_QUESTION, asked);
  screen.hold_still();
  assert_eq!(screen.said("back-files", "a11y_checked").as_deref(), Some("true"));
  assert_eq!(screen.seen("back-0"), 1.0);
  screen.click("back-files");
  screen.settle();
  assert!(!puts_back.get_untracked());
  assert_eq!(screen.seen("back-0"), NOT_NOW);
  screen.key("Space");
  screen.settle();
  assert!(puts_back.get_untracked(), "it works by keyboard");
}

#[test]
fn going_back_cuts_the_folder_first_then_the_name_and_never_the_reason() {
  let folder = "src/a/folder/with/a/name/that/is/longer/than/the/row";
  let long = "a_name_that_is_longer_than_the_whole_row_and_goes_on_for_a_while.rs";
  let names = ["csv.rs", "a_longer_name_of_it.rs", long];
  let stays = |name: &&str| returning(&format!("{folder}/{name}"), Returns::Stays(Stays::CannotBeWritten));
  let files: Vec<_> = names.iter().map(stays).collect();
  let reason = "cannot be written, stays as it is";
  let widths = |width: f32| {
    let mut screen = shown(Theme::Dark, width, asked(&long.repeat(20), 0, Some(files.clone())));
    let widths = [0, 1, 2].map(|at| {
      let id = format!("back-{at}");
      let (row, name) = (screen.bounds(&id), &names[at][..6]);
      let [name, reason] = [name, reason].map(|says| painted(&mut screen, &id, says).0);
      assert!(reason.x + reason.width <= row.x + row.width + 0.5, "{id} at {width}");
      assert_eq!(screen.sticks_out_of(&id), [""; 0], "{id} at {width}");
      [name.width, reason.width]
    });
    screen.settle();
    screen.picture(&format!("going-back-{width}-wide"));
    widths
  };
  let (roomy, narrow) = (widths(1200.0), widths(WIDTH_IN_THE_QUESTION));
  assert_eq!(roomy.map(|[_, reason]| reason), narrow.map(|[_, reason]| reason));
  assert_eq!(
    roomy[..2],
    narrow[..2],
    "a name is whole as long as there is a folder to cut"
  );
  assert!(narrow[2][0] < roomy[2][0], "{narrow:?}");
}
