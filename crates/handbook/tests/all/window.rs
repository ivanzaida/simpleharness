use lurq::app::events::MouseButton;
use lurq::node::WindowControl;
use simpleharness_handbook::pages::Page;
use simpleharness_ui::screen::Screen;
use simpleharness_ui::theme::Shade;
use simpleharness_ui::theme::height::TITLE_BAR;

use crate::support::{handbook, light, listed, make_light, press_light, turn_to};

#[test]
fn handbook_changes_its_look() {
  let mut screen = handbook((1200, 900));
  assert!(!screen.is_light());
  let light = light(&mut screen);
  assert!(!screen.click_drags(light));
  assert!(screen.is_light());
}

#[test]
fn handbook_scrolls_its_list() {
  let mut screen = handbook((1200, 300));
  let row = |page: &Page| format!("page-{}", page.name);
  let (first, last) = (row(listed().next().unwrap()), row(listed().last().unwrap()));
  assert!(screen.in_view(&first) && !screen.in_view(&last));
  screen.scroll(&first, 10_000.0);
  screen.settle();
  assert!(!screen.in_view(&first) && screen.in_view(&last));
}

#[test]
fn handbook_scrolls_with_the_keyboard() {
  let mut screen = handbook((1200, 600));
  let last = format!("colour-{:?}", Shade::ALL.last().unwrap());
  turn_to(&mut screen, "colours");
  assert!(!screen.in_view(&last));
  tab_to(&mut screen, "scrolls");
  screen.picture("handbook-colours-focus");
  screen.key("End");
  assert!(screen.in_view(&last));

  turn_to(&mut screen, "controls");
  assert!(!screen.in_view("lines"));
  tab_to(&mut screen, "scrolls");
  screen.key("End");
  assert!(screen.in_view("lines"));
  tab_to(&mut screen, "lines");
}

#[test]
fn handbook_leaves_the_focus_in_its_list_as_a_page_opens() {
  let mut screen = handbook((1200, 900));
  for page in listed() {
    turn_to(&mut screen, page.name);
    assert_eq!(screen.focus(), Some(format!("page-{}", page.name)));
  }
}

#[test]
fn handbook_lets_one_try_a_field_for_a_name() {
  let mut screen = handbook((1200, 900));
  for (page, field) in [("controls", "rename-beside"), ("rows", "chat-name")] {
    turn_to(&mut screen, page);
    screen.click(field);
    assert_eq!(screen.focus().as_deref(), Some(field));
    screen.key("Ctrl+A");
    screen.write("Home");
    assert_eq!(screen.value(field), "Home");
  }
  turn_to(&mut screen, "controls");
  for (key, name) in [("Enter", "Home"), ("Esc", "Work")] {
    screen.click("rename-open");
    assert_eq!(screen.focus().as_deref(), Some("rename-opened"));
    screen.write(name);
    screen.key(key);
    assert!(!screen.is_there("rename-opened"), "{key}");
    assert_eq!(screen.focus().as_deref(), Some("rename-open"), "{key}");
  }
  screen.key("Enter");
  assert_eq!(screen.value("rename-opened"), "Home");
  screen.write("Work");
  screen.click("page-controls");
  assert!(!screen.is_there("rename-opened"));
  assert_eq!(screen.focus().as_deref(), Some("page-controls"));
  screen.click("rename-open");
  assert_eq!(screen.value("rename-opened"), "Work");
}

fn tab_to(screen: &mut Screen, id: &str) {
  for _ in 0..100 {
    screen.key("Tab");
    if screen.focus().as_deref() == Some(id) {
      return;
    }
  }
  panic!("Tab does not come to {id}");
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
fn handbook_dims_its_title_bar_with_the_page() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "dialogs");
  assert_eq!(screen.ids("scrim-"), [""; 0]);
  screen.click("add-server");
  let scrims = screen.ids("scrim-");
  assert_eq!(scrims.len(), 1);
  let scrim = screen.bounds(&scrims[0]);
  assert_eq!((scrim.x, scrim.y), (0.0, 0.0));
  assert_eq!((scrim.width, scrim.height), (1200.0, TITLE_BAR));

  screen.click("server-name");
  press_light(&mut screen);
  assert!(!screen.is_light(), "what is in the title bar takes no press");
  // Were it not for the bar, which takes this press to drag the window, the field would have lost the focus.
  assert_eq!(screen.focus().as_deref(), Some("server-name"));
  for _ in 0..12 {
    screen.key("Tab");
    assert_ne!(screen.focus().as_deref(), Some("look"));
  }
  let (minimize, maximize, close) = (WindowControl::Minimize, WindowControl::Maximize, WindowControl::Close);
  for (from_the_right, button) in [(115.0, minimize), (69.0, maximize), (23.0, close)] {
    let found = screen.window_button(1200.0 - from_the_right, TITLE_BAR / 2.0);
    assert_eq!(found, Some(button));
  }

  screen.key("Esc");
  assert_eq!(screen.ids("scrim-"), [""; 0]);
  make_light(&mut screen);
}

#[test]
fn handbook_keeps_what_is_chosen_in_a_menu() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "menus");
  for (menu, was, down, chosen) in [
    ("mode-menu", "Workspace write", 2, "Autopilot"),
    ("project-menu", "ferry-times", 1, "photo-sorter"),
    ("account-menu", "Personal", 1, "Work"),
  ] {
    assert!(screen.text(menu).starts_with(was), "{menu}");
    screen.click(menu);
    for _ in 0..down {
      screen.key("Down");
    }
    screen.key("Enter");
    assert!(screen.text(menu).starts_with(chosen), "{menu}");
  }
}

#[test]
fn handbook_opens_what_is_folded() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "rows");
  assert!(screen.text("photo-sorter").contains("· 2"));
  screen.click("photo-sorter");
  assert!(!screen.text("photo-sorter").contains("· 2"));
  screen.click("photo-sorter");
  assert!(screen.text("photo-sorter").contains("· 2"));
}

#[test]
fn handbook_opens_a_menu_at_the_pointer() {
  // So high that there is room for the menu below the pointer.
  let mut screen = handbook((1200, 4000));
  turn_to(&mut screen, "rows");
  screen.right_click("chat-with-menu");
  let (row, first) = (screen.bounds("chat-with-menu"), screen.bounds("chat-rename"));
  let pointer = row.center();
  assert!((0.0..16.0).contains(&(first.x - pointer.0)), "{first:?} at {pointer:?}");
  assert!((0.0..16.0).contains(&(first.y - pointer.1)), "{first:?} at {pointer:?}");
  screen.picture("handbook-menus-at-the-pointer");
  screen.key("Esc");
  assert!(!screen.is_there("chat-rename"));
  screen.click("chat-more");
  assert!(screen.bounds("chat-rename").y > row.y + row.height / 2.0);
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
  assert!(!screen.in_view("rows::ChatRow"));
  screen.scroll("rows::badge", 10_000.0);
  screen.settle();
  assert!(screen.in_view("chat-with-menu"));
  turn_to(&mut screen, "controls");
  assert!(screen.in_view("controls::icon_button"), "a page begins at its top");
}
