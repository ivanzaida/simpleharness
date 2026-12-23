use std::time::Duration;

use simpleharness_ui::screen::Screen;

use crate::support::{handbook, turn_to};

const PREPARED: Duration = Duration::from_secs(5);
/// That of the frame `Picture Open`.
const DRAWN: (u32, u32) = (1536, 900);

#[track_caller]
fn opens(screen: &mut Screen, id: &str, number: usize, label: &str) {
  screen.click(id);
  screen.settle();
  let picture = format!("picture-over-{number}");
  assert!(screen.is_there(&picture), "{id}");
  assert_eq!(screen.label("picture-over"), label, "{id}");
  let count = label.split(" · ").next().unwrap();
  assert_eq!(screen.shows(count), !label.starts_with("1 of 1"), "{id}");
}

#[track_caller]
fn closes(screen: &mut Screen) {
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("picture-over"));
}

#[test]
fn handbook_opens_every_picture_of_its_page() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "pictures");
  for (id, number, label) in [
    ("attached-shown", 1, "1 of 3 · timetable.png"),
    ("attached-broken", 2, "2 of 3 · map.png"),
    ("attached-refused", 3, "3 of 3 · timetable.jpg"),
    ("picture-tool", 1, "1 of 1 · timetable.png"),
    ("picture-yours", 1, "1 of 4 · timetable.png"),
    ("picture-upright", 2, "2 of 4 · timetable.jpg"),
    ("over-two", 2, "2 of 2 · timetable.jpg"),
    ("over-one", 1, "1 of 1 · timetable.png"),
  ] {
    opens(&mut screen, id, number, label);
    closes(&mut screen);
    assert_eq!(screen.focus().as_deref(), Some(id));
  }
  screen.click("attached-prepared");
  assert!(
    !screen.is_there("picture-over"),
    "one that is being prepared cannot be opened"
  );
}

#[test]
fn handbook_opens_the_pictures_of_a_box_and_those_that_were_sent() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "message_box");
  let of_the_box = "message-pictures-picture-1";
  opens(&mut screen, of_the_box, 2, "2 of 2 · timetable.jpg");
  screen.key("Left");
  screen.settle();
  assert_eq!(screen.label("picture-over-1-pixels"), "1 of 2 · timetable.png");
  closes(&mut screen);
  screen.click("message-pictures-picture-0-remove");
  opens(&mut screen, of_the_box, 1, "1 of 1 · timetable.jpg");
  closes(&mut screen);

  screen.click("message-pictures-attach");
  screen.click("message-pictures-text");
  screen.key("Enter");
  screen.wait(PREPARED);
  let sent = format!("{of_the_box}-sent");
  opens(&mut screen, &sent, 1, "1 of 2 · timetable.jpg");
  screen.key("Right");
  assert_eq!(screen.label("picture-over"), "2 of 2 · timetable.jpg");
  closes(&mut screen);
}

#[test]
fn handbook_shows_an_opened_picture_as_it_is_drawn() {
  let mut screen = handbook(DRAWN);
  turn_to(&mut screen, "message_box");
  opens(&mut screen, "message-pictures-picture-1", 2, "2 of 2 · timetable.jpg");
  screen.picture("handbook-picture-open");
}
