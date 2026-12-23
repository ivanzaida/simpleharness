use lurq::app::events::MouseButton;

use crate::support::{handbook, make_light, turn_to};

#[test]
fn handbook_changes_its_look() {
  let mut screen = handbook((1200, 900));
  assert!(!screen.is_light());
  make_light(&mut screen);
}

#[test]
fn handbook_closes_a_dialog_as_the_app_does() {
  for key in ["Esc", "Enter"] {
    let mut screen = handbook((1200, 900));
    turn_to(&mut screen, "dialogs");
    screen.click("add-server");
    screen.picture("handbook-dialogs-open");
    assert!(screen.is_there("confirm"));
    screen.click("page-rows");
    assert!(screen.is_there("confirm"), "what is behind it hears nothing");
    screen.hold(key, 5);
    assert!(!screen.is_there("confirm"), "{key}");
    screen.settle();
    assert!(
      !screen.is_there("confirm"),
      "{key} was meant for the dialog alone, however long it is held"
    );
    assert_eq!(screen.focus().as_deref(), Some("add-server"));
  }
}

#[test]
fn handbook_closes_a_menu_as_the_app_does() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "menus");
  screen.click("mode-menu");
  screen.picture("handbook-menus-open");
  screen.key("Esc");
  screen.click("chat-menu");
  assert!(screen.shows("Rename"));
  screen.hold("Esc", 5);
  assert!(!screen.shows("Rename"));
  screen.click("chat-menu");
  screen.click_at(1100.0, 850.0, MouseButton::Left, 1);
  assert!(!screen.shows("Rename"), "a press beside it closes it");
}

#[test]
fn handbook_forgets_a_page_that_one_leaves() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "rows");
  screen.scroll("page", 400.0);
  turn_to(&mut screen, "controls");
  assert!(screen.in_view("controls::icon_button"), "a page begins at its top");
}
