use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::node::CursorIcon;
use simpleharness_handbook::start::SIZE;
use simpleharness_ui::presses::TO_SEE_IT;
use simpleharness_ui::screen::{Control, Pointed, Screen};

use crate::pages::as_high_as_its_page;
use crate::support::{handbook, turn_to};

struct Walk<'a> {
  page: &'a str,
  screen: Screen,
  pressed: Vec<String>,
}

impl<'a> Walk<'a> {
  fn begin(page: &'a str) -> Self {
    let mut screen = handbook((SIZE.0, 600));
    turn_to(&mut screen, page);
    as_high_as_its_page(&mut screen, SIZE.0);
    Self {
      page,
      screen,
      pressed: Vec::new(),
    }
  }

  fn changes_with(&mut self, presses: &[String]) -> bool {
    if !presses.starts_with(&self.pressed) {
      *self = Self::begin(self.page);
    }
    let mut changes = presses.is_empty();
    for id in &presses[self.pressed.len()..] {
      self.screen.leave();
      // The next one can come where this one was, or this one can have pushed it away.
      self.screen.wait(TO_SEE_IT);
      let before = self.screen.outline();
      self.screen.click(id);
      self.screen.settle();
      changes = self.screen.outline() != before;
      if changes {
        self.pressed.push(id.clone());
      }
    }
    changes
  }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct What {
  role: String,
  name: String,
  id: String,
  is_unavailable: bool,
}

impl From<&Control> for What {
  fn from(control: &Control) -> Self {
    Self {
      role: control.role.clone(),
      name: control.name.clone(),
      id: control.id.clone(),
      is_unavailable: control.is_unavailable,
    }
  }
}

#[derive(Default)]
struct Way {
  presses: Vec<String>,
  known: Arc<BTreeSet<What>>,
}

struct Part {
  role: String,
  shows: String,
  id: String,
}

impl Part {
  /// A page shows a component in many states. The same button of it is `edit-late` and `edit-failed` there, or `sent-allow` and
  /// `typed-allow`.
  fn is_as_good_as(&self, other: &Self) -> bool {
    let (own, others) = (words(&self.id), words(&other.id));
    let looks_so = self.role == other.role && self.shows == other.shows;
    self.id == other.id || looks_so && (own.first() == others.first() || own.last() == others.last())
  }
}

fn words(id: &str) -> Vec<&str> {
  id.split('-').collect()
}

fn without_numbers(text: &str) -> String {
  let mut without = String::new();
  for letter in text.chars() {
    match letter.is_ascii_digit() {
      true if without.ends_with('#') => {}
      true => without.push('#'),
      false => without.push(letter),
    }
  }
  without
}

fn cursor(pressed: Option<&str>, control: &Control, picture_is_open: bool) -> CursorIcon {
  let (name, id) = (&*without_numbers(&control.name), &*without_numbers(&control.id));
  let is = |role: &str| control.role == role;
  let is_larger_than_shown = is("button") && ["open-large-pixels", "picture-over-#-pixels"].contains(&id);
  let closes_what_stands_in_it = is("dialog")
    || ["open-large", "open-waits", "picture-over-#"].contains(&id)
    || pressed == Some("search-opens") && id.is_empty();
  let of_an_open_picture = [
    "\u{e10a}",
    "\u{e06e} # of # \u{e06f} \u{e1b2}",
    "\u{e1c0} This picture can’t be shown",
  ];
  // The Windows title bar has the same close glyph as the bar over a single picture.
  let single_picture_bar = picture_is_open && name == "\u{e1b2}";
  let only_keeps_the_press_from_what_is_around_it = is("img") && id == "picture-over-#-pixels"
    || id.is_empty() && (of_an_open_picture.contains(&name) || single_picture_bar);
  // lurq says of no line of a menu that it cannot be chosen.
  let cannot_be_chosen = pressed == Some("working-menu") && name == "Archive";
  // The button in the field of a clock whose hours stand below it.
  let has_opened_already = pressed == Some("opened-time") && name == "Choose time";
  // On a Mac the system draws them, and shows the arrow over them.
  let is_a_light = id.starts_with("window-lights-");
  let leads_nowhere = is("link") && name == "settings" || has_opened_already;
  if control.is_field {
    CursorIcon::Text
  } else if is("separator") {
    CursorIcon::EwResize
  } else if is_larger_than_shown {
    CursorIcon::ZoomIn
  } else if closes_what_stands_in_it
    || only_keeps_the_press_from_what_is_around_it
    || cannot_be_chosen
    || leads_nowhere
    || is_a_light
  {
    CursorIcon::Default
  } else {
    CursorIcon::Pointer
  }
}

fn wrong_cursors(presses: &[String], control: &Control, points: &[Pointed], picture_is_open: bool) -> Vec<String> {
  let is_a_layer_of_what_it_lies_in = control.role == "button" && control.name.is_empty() && control.id.is_empty();
  if is_a_layer_of_what_it_lies_in {
    return Vec::new();
  }
  let usual = cursor(presses.last().map(String::as_str), control, picture_is_open);
  let wrong = points.iter().filter_map(|pointed| {
    let is_off = pointed.is_disabled || control.is_unavailable;
    let (shows, right) = (pointed.cursor, if is_off { CursorIcon::Default } else { usual });
    (shows != right)
      .then(|| format!("{control:?} shows {shows:?} and not {right:?}, disabled or busy: {is_off}, after {presses:?}"))
  });
  wrong.collect()
}

fn fields_that_come_with_a_press(page: &str) -> &'static [&'static str] {
  match page {
    "accounts" => &["Name of the account"],
    "agent_menu" => &["Name of the model", "Effort"],
    "dialogs" => &["Name"],
    "menus" => &["Search models"],
    _ => &[],
  }
}

pub fn show_what_can_be_pressed(page: &str) {
  let mut walk = Walk::begin(page);
  let (mut parts, mut fields, mut wrong) = (Vec::<Part>::new(), BTreeSet::new(), BTreeSet::new());
  let mut ways = vec![Way::default()];
  while let Some(way) = ways.pop() {
    if !walk.changes_with(&way.presses) {
      continue;
    }
    let mut controls = walk.screen.controls();
    let picture_is_open = walk.screen.is_there("picture-over");
    let known: Arc<BTreeSet<_>> = Arc::new(controls.iter().map(What::from).collect());
    controls.retain(|control| !way.known.contains(&What::from(control)));
    for control in controls {
      let points = walk.screen.points_at(&control);
      wrong.extend(wrong_cursors(&way.presses, &control, &points, picture_is_open));
      if control.is_field {
        fields.extend((!way.presses.is_empty()).then_some(control.name));
        continue;
      }
      let id = without_numbers(&control.id);
      let is_of_the_frame = id.starts_with("page-") || id.starts_with("look-");
      let can_be_pressed = points.iter().any(|pointed| !pointed.is_disabled);
      if id.is_empty() || is_of_the_frame || !can_be_pressed {
        continue;
      }
      let part = Part {
        role: control.role,
        shows: without_numbers(&walk.screen.text(&control.id)),
        id,
      };
      if !parts.iter().any(|pressed| pressed.is_as_good_as(&part)) {
        parts.push(part);
        ways.push(Way {
          presses: [&way.presses[..], &[control.id]].concat(),
          known: known.clone(),
        });
      }
    }
  }
  assert!(wrong.is_empty(), "{page}: {wrong:#?}");
  for field in fields_that_come_with_a_press(page) {
    assert!(fields.contains(*field), "{page}: no press brings the field {field:?}");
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
