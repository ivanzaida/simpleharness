use std::collections::BTreeSet;

use lurq::node::CursorIcon;
use simpleharness_handbook::start::SIZE;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::{Control, Screen};

use crate::pages::as_high_as_its_page;
use crate::support::{handbook, turn_to};

/// What hears a press and has no hand: where it is, what it is, and what it shows.
const OTHERWISE: [(&str, [&str; 3], CursorIcon); 6] = [
  // Beside a picture that is open, where a press closes it.
  ("pictures", ["button", "", "open-large"], CursorIcon::Default),
  ("pictures", ["button", "\u{e10a}", "open-waits"], CursorIcon::Default),
  (
    "pictures",
    ["button", "Picture 1 of 1", "open-large-pixels"],
    CursorIcon::ZoomIn,
  ),
  // It only keeps the press from what is around it.
  ("pictures", ["button", "\u{e10a}", ""], CursorIcon::Default),
  // It cannot be chosen, which lurq says of no line of a menu.
  ("working-menu", ["menuitem", "Archive", ""], CursorIcon::Default),
  // It leads nowhere, and looks like the text around it.
  ("replies", ["link", "settings", ""], CursorIcon::Default),
];

pub fn show_what_can_be_pressed(page: &str) {
  let mut screen = handbook((SIZE.0, 600));
  turn_to(&mut screen, page);
  as_high_as_its_page(&mut screen, SIZE.0);
  let controls = screen.controls();
  for (_, what, _) in OTHERWISE.iter().filter(|(of, ..)| *of == page) {
    let is_there = controls.iter().any(|control| what_is(control) == *what);
    assert!(is_there, "{what:?} is not on {page} any more");
  }
  assert_cursors(&mut screen, page, &controls);
}

fn what_is(control: &Control) -> [&str; 3] {
  [&control.role, &control.name, &control.id]
}

fn cursor(place: &str, control: &Control) -> CursorIcon {
  let mut otherwise = OTHERWISE.iter();
  match otherwise.find(|(of, what, _)| *of == place && *what == what_is(control)) {
    Some((.., cursor)) => *cursor,
    None if control.role == "dialog" => CursorIcon::Default,
    None if control.is_field => CursorIcon::Text,
    None => CursorIcon::Pointer,
  }
}

#[track_caller]
fn assert_cursors(screen: &mut Screen, place: &str, controls: &[Control]) {
  let mut wrong = Vec::new();
  // One with nothing on it is a layer of what it lies in.
  for control in controls.iter().filter(|control| what_is(control) != ["button", "", ""]) {
    let usual = cursor(place, control);
    for pointed in screen.points_at(control) {
      let is_off = pointed.is_disabled || control.is_unavailable;
      let right = if is_off { CursorIcon::Default } else { usual };
      if pointed.cursor != right {
        let (what, shows) = (what_is(control), pointed.cursor);
        wrong.push(format!(
          "{what:?} shows {shows:?} and not {right:?}, disabled or busy: {is_off}"
        ));
      }
    }
  }
  assert!(wrong.is_empty(), "{place}: {wrong:#?}");
}

#[test]
fn handbook_shows_what_can_be_pressed_in_menus_and_dialogs() {
  for page in ["menus", "dialogs"] {
    let mut screen = handbook(SIZE);
    turn_to(&mut screen, page);
    let before = screen.controls();
    let known: BTreeSet<_> = before.iter().map(what_is).collect();
    let is_of_the_frame = |id: &str| id.starts_with("page-") || id.starts_with("look-");
    let buttons = before.iter().filter(|control| control.role == "button");
    let ids = buttons.map(|button| &button.id).filter(|id| !id.is_empty());
    for id in ids.filter(|id| !is_of_the_frame(id)) {
      screen.click(id);
      screen.settle();
      let mut opened = screen.controls();
      opened.retain(|control| !known.contains(&what_is(control)));
      assert!(!opened.is_empty(), "{id} opens nothing");
      assert_cursors(&mut screen, id, &opened);
      screen.key("Escape");
      // The next one can come where this one was, and would hear the second press of a double click.
      screen.wait(DOUBLE);
    }
  }
}

/// It lets the pointer through to what it stands in.
#[test]
fn handbook_shows_the_arrow_over_an_approval_that_takes_no_answer() {
  let mut screen = handbook(SIZE);
  turn_to(&mut screen, "approval");
  for button in ["away-deny", "away-allow", "away-offers"] {
    screen.hover(button);
    assert_eq!(screen.cursor(), CursorIcon::Default, "{button}");
  }
}
