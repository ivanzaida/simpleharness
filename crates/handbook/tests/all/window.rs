use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::WindowControl;
use simpleharness_handbook::pages::Page;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::CORNERS;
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
fn handbook_scrolls_with_the_wheel_held_down() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "controls");
  screen.hover("lines");
  let first = |screen: &Screen| {
    let is_first = |quad: &&Quad| matches!(&quad.content, QuadContent::Text { text, .. } if text == "Line 1");
    screen.painted().iter().find(is_first).map(|line| line.y)
  };
  let (box_of_them, stood) = (screen.bounds("lines"), first(&screen));
  assert!(stood.is_some());
  screen.drag_wheel("lines", (0.0, 60.0));
  assert_ne!(first(&screen), stood);
  assert_eq!(screen.bounds("lines"), box_of_them, "the page stays where it is");
  screen.drag_wheel("scrolls", (0.0, -100.0));
  assert!(screen.bounds("lines").y > box_of_them.y);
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
fn handbook_has_one_line_around_it() {
  let screen = handbook((1200, 900));
  let mut lines = screen.painted();
  lines.retain(|quad| quad.border.is_some() && (quad.width, quad.height) == (1200.0, 900.0));
  let corners = lines
    .iter()
    .map(|line| line.border_radius.map(|corner| corner.top_left));
  assert_eq!(corners.collect::<Vec<_>>(), [Some(CORNERS)]);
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
  let mut found: Vec<_> = (900..1200)
    .filter_map(|x| screen.window_button(x as f32, TITLE_BAR / 2.0))
    .collect();
  found.dedup();
  let mut buttons = [WindowControl::Minimize, WindowControl::Maximize, WindowControl::Close];
  if cfg!(target_os = "macos") {
    buttons.rotate_right(1);
  }
  assert_eq!(found, buttons);

  screen.key("Esc");
  assert_eq!(screen.ids("scrim-"), [""; 0]);
  make_light(&mut screen);
}

#[test]
fn handbook_keeps_what_is_chosen_in_a_menu() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "menus");
  for (menu, was, chosen) in [
    ("mode-menu", "Workspace write", "Autopilot"),
    ("project-menu", "ferry-times", "photo-sorter"),
    ("account-menu", "Personal", "Work"),
  ] {
    assert!(screen.text(menu).starts_with(was), "{menu}");
    screen.click(menu);
    screen.key("Down");
    screen.key("Enter");
    assert!(screen.text(menu).starts_with(chosen), "{menu}");
  }
}

#[test]
fn handbook_opens_what_is_folded() {
  let folded = r"E:\code\photo-sorter";
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "rows");
  assert!(screen.text(folded).contains("· 2"));
  screen.click(folded);
  assert!(!screen.text(folded).contains("· 2"));
  screen.click(folded);
  assert!(screen.text(folded).contains("· 2"));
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
  screen.reduce_motion();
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

const SECOND: Duration = Duration::from_secs(1);

fn asked(size: (u32, u32)) -> Screen {
  let mut screen = handbook(size);
  turn_to(&mut screen, "questions");
  screen
}

/// Without the symbols, which are letters of a font of their own.
fn says(screen: &Screen, id: &str) -> String {
  let text = screen
    .text(id)
    .replace(|char| ('\u{e000}'..='\u{f8ff}').contains(&char), "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_chosen(screen: &mut Screen, choice: usize) -> bool {
  let said = screen.said(&format!("to-try-choice-{choice}"), "a11y_checked");
  said.as_deref() == Some("true")
}

#[test]
fn handbook_lets_one_answer_three_questions_by_pressing() {
  let mut screen = asked((1200, 900));
  assert!(screen.in_view("to-try"), "it is the first on its page");
  assert!(says(&screen, "to-try").contains("1 of 3"));
  screen.click("to-try-answer");
  assert!(says(&screen, "to-try").contains("1 of 3"), "nothing is chosen yet");
  screen.click("to-try-choice-1");
  screen.click("to-try-choice-0");
  assert!(is_chosen(&mut screen, 0) && !is_chosen(&mut screen, 1));
  screen.picture("handbook-questions-to-try-1");
  screen.click("to-try-answer");
  screen.settle();

  assert!(says(&screen, "to-try").contains("2 of 3"));
  for choice in [0, 1, 3, 3] {
    screen.click(&format!("to-try-choice-{choice}"));
  }
  screen.click("to-try-words");
  let renders = screen.renders(|screen| screen.write("And a line with only commas"));
  assert!(
    !renders.contains_key("ToTry") && !renders.contains_key("Card"),
    "{renders:?}"
  );
  screen.picture("handbook-questions-to-try-2");
  screen.click("to-try-before");
  screen.settle();
  assert!(is_chosen(&mut screen, 0));
  screen.click("to-try-after");
  screen.settle();
  assert!([0, 1].iter().all(|choice| is_chosen(&mut screen, *choice)));
  assert!([2, 3].iter().all(|choice| !is_chosen(&mut screen, *choice)));
  assert_eq!(screen.value("to-try-words"), "And a line with only commas");
  screen.click("to-try-answer");
  screen.settle();

  assert!(says(&screen, "to-try").contains("3 of 3"));
  assert_eq!(says(&screen, "to-try-answer"), "Answer");
  screen.picture("handbook-questions-to-try-3");
  screen.click("to-try-skip");
  screen.settle();
  for id in ["to-try-answer", "to-try-skip", "to-try-close", "to-try-before"] {
    screen.click(id);
  }
  screen.picture("handbook-questions-to-try-sends");
  assert!(says(&screen, "to-try").contains("3 of 3"), "it is busy");
  assert!(!screen.is_there("ask-again"));
  screen.wait(SECOND);
  assert!(!screen.is_there("to-try"));
  assert_eq!(says(&screen, "to-try-asked"), "Asked 3 questions");
  assert_eq!(screen.said("to-try-asked", "a11y_expanded").as_deref(), Some("true"));
  let answers = "What should the import do with a blank line inside a file? Skip it and write it to the log \
                 Which cases should the tests cover? One blank line between two rows · Several blank lines at the end \
                 And a line with only commas What should the log file be called? Not answered Ask again";
  assert!(says(&screen, "question::Question").contains(answers));
  screen.picture("handbook-questions-answered");
  screen.click("to-try-asked");
  assert!(!says(&screen, "question::Question").contains("Not answered"));

  screen.click("ask-again");
  screen.settle();
  assert!(!screen.is_there("to-try-asked") && !screen.is_there("ask-again"));
  assert!(says(&screen, "to-try").contains("1 of 3"));
  assert!((0..3).all(|choice| !is_chosen(&mut screen, choice)));
  screen.click("to-try-after");
  screen.settle();
  assert_eq!(screen.value("to-try-words"), "");
}

#[test]
fn handbook_lets_one_answer_three_questions_with_the_keys() {
  let mut screen = asked((1200, 900));
  tab_to(&mut screen, "to-try-choice-0");
  screen.key("Ctrl+Enter");
  assert!(says(&screen, "to-try").contains("1 of 3"), "nothing is chosen yet");
  screen.key("Down");
  screen.key("Space");
  screen.hold("Ctrl+Enter", 4);
  screen.settle();
  assert!(says(&screen, "to-try").contains("2 of 3"), "a held key goes on once");
  assert_eq!(screen.focus().as_deref(), Some("to-try-choice-0"));
  screen.key("Space");
  screen.key("Down");
  screen.key("Space");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("to-try-words"));
  screen.write("And commas");
  screen.key("Enter");
  screen.write("only");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert!(says(&screen, "to-try").contains("3 of 3"));
  assert_eq!(screen.focus().as_deref(), Some("to-try-words"));
  screen.write(" ");
  screen.key("Ctrl+Enter");
  assert_eq!(screen.value("to-try-words"), " ", "it is no new line either");
  screen.write("import.log");
  screen.key("Ctrl+Enter");
  screen.key("Ctrl+Enter");
  screen.key("Esc");
  screen.write("!");
  assert_eq!(screen.value("to-try-words"), " import.log");
  screen.picture("handbook-questions-to-try-sends-with-the-keys");
  screen.wait(SECOND);
  let said = says(&screen, "question::Question");
  assert!(said.contains("inside a file? Skip it Which cases"), "{said}");
  assert!(said.contains("at the end And commas only What should"), "{said}");
  assert!(said.contains("be called? import.log Ask again"), "{said}");

  assert_eq!(screen.focus().as_deref(), Some("ask-again"));
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("to-try-asked"));
  screen.key("Tab");
  screen.key("Enter");
  screen.settle();
  assert!(says(&screen, "to-try").contains("1 of 3"));
  assert_eq!(screen.focus().as_deref(), Some("to-try-choice-0"));
  screen.picture("handbook-questions-to-try-again");
  screen.key("Esc");
  screen.settle();
  assert_eq!(
    says(&screen, "to-try-asked"),
    "Asked 3 questions closed without an answer"
  );
  assert_eq!(screen.focus().as_deref(), Some("ask-again"));
  screen.key("Space");
  screen.settle();
  assert!((0..3).all(|choice| !is_chosen(&mut screen, choice)));
  screen.key("Down");
  screen.key("Space");
  assert!(is_chosen(&mut screen, 1));
  screen.key("Ctrl+Enter");
  screen.settle();
  assert!(says(&screen, "to-try").contains("2 of 3"));
  assert_eq!(screen.focus().as_deref(), Some("to-try-choice-0"));
}

#[test]
fn handbook_closes_three_questions_without_an_answer() {
  let mut screen = asked((1200, 900));
  screen.click("to-try-choice-0");
  screen.click("to-try-close");
  screen.settle();
  assert!(!screen.is_there("to-try"));
  assert_eq!(
    says(&screen, "to-try-asked"),
    "Asked 3 questions closed without an answer"
  );
  screen.picture("handbook-questions-closed");
  screen.wait(SECOND);
  screen.click("to-try-asked");
  let not_answered = says(&screen, "question::Question").matches("Not answered").count();
  assert_eq!(not_answered, 3);
  screen.click("ask-again");
  screen.settle();
  assert!(!is_chosen(&mut screen, 0));

  tab_to(&mut screen, "to-try-choice-0");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("to-try"));
  assert_eq!(screen.focus().as_deref(), Some("ask-again"));
}

#[test]
fn handbook_leaves_the_focus_where_it_went_while_an_answer_is_sent() {
  let mut screen = asked((1200, 900));
  for _ in 0..2 {
    screen.click("to-try-skip");
    screen.wait(DOUBLE);
  }
  screen.click("to-try-words");
  screen.write("import.log");
  screen.key("Ctrl+Enter");
  screen.click("only-words");
  screen.wait(SECOND);
  assert!(screen.is_there("ask-again"));
  assert_eq!(screen.focus().as_deref(), Some("only-words"));
}

#[test]
fn handbook_lets_one_choose_and_write_in_every_state_of_a_question() {
  let mut screen = asked((1200, 900));
  screen.click("to-try-choice-0");
  for id in ["only", "several", "long"] {
    let last = format!("{id}-choice-2");
    screen.click(&last);
    assert_eq!(screen.said(&last, "a11y_checked").as_deref(), Some("true"), "{id}");
  }
  for id in ["only", "several", "helper", "unheard", "long"] {
    let words = format!("{id}-words");
    screen.click(&words);
    screen.key("Ctrl+A");
    screen.write("In my own words");
    screen.key("Ctrl+Enter");
    screen.click(&format!("{id}-answer"));
    screen.settle();
    assert_eq!(screen.value(&words), "In my own words", "{id}");
  }
  assert!(says(&screen, "several").contains("2 of 3"));
  assert!(says(&screen, "to-try").contains("1 of 3"), "the keys were not for it");
}
