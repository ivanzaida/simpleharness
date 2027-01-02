use serde_json::from_value;

use super::script::{all_actions, done};
use super::*;

fn list(hands: &mut Hands, actions: Value) -> End {
  hands.does(Work::List(from_value(actions).unwrap()))
}

#[test]
fn computer_does_the_same_by_a_list() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  let open = json!({"do": "open", "app": "Notes"});
  let end = list(&mut hands, json!([open, {"do": "look", "picture": true}]));
  assert_eq!(
    (end.failed, end.pictures.len(), &*end.text),
    (
      false,
      1,
      &*format!("{NOTES}\n[Picture 1: \"a.txt\" of Notes, 400 x 300]")
    )
  );
  let end = list(
    &mut hands,
    json!([
      open,
      {"do": "look", "inside": 2},
      {"do": "press", "control": 3},
      {"do": "set", "control": 2, "value": "report.txt"},
      {"do": "click", "control": 3},
      {"do": "click", "point": [50, 30], "button": "right", "times": 2, "keys": "ctrl"},
      {"do": "type", "text": " and more"},
      {"do": "key", "key": "ctrl+s"},
      {"do": "scroll", "point": [50, 30], "down": 5},
      {"do": "scroll", "control": 3, "up": 2, "left": 1},
      {"do": "drag", "from": [50, 30], "to": 3},
      {"do": "waitFor", "control": "Save", "seconds": 10},
      {"do": "apps"},
      {"do": "windows"},
    ]),
  );
  assert_eq!(
    end.text,
    format!(
      "{NOTES}\nNotes\n\"a.txt\"\n\nChanged in \"a.txt\" of Notes:\n\
       With the same number as before: field \"Name\" = \"report.txt and more\"\n\n[Picture 1: \"a.txt\" of Notes, 400 x 300]"
    )
  );
  assert_eq!(done(&world), all_actions());
}

#[test]
fn computer_lists_changes_unless_asked_for_all_controls() {
  let world = MadeUp::new();
  world.window(
    &world.app("Notes"),
    "many",
    (0..20).map(|i| button(&format!("Button {i}"))),
  );
  let mut hands = Hands::new(&world);
  let open = json!({"do":"open", "app":"Notes"});
  let look = json!([open, {"do":"look"}]);
  let first = list(&mut hands, look.clone()).text;
  assert!(first.contains("Button 19"));
  assert!(list(&mut hands, look).text.contains("[controls unchanged]"));
  assert_eq!(list(&mut hands, json!([open, {"do":"look","full":true}])).text, first);
}

#[test]
fn computer_goes_on_in_the_window_that_a_list_names() {
  let (world, app) = notes();
  world.when_pressed("Save", {
    let app = app.clone();
    move |world| drop(world.window(&app, "Save as", [button("Cancel")]))
  });
  let mut hands = Hands::new(&world);
  let open = json!({"do": "open", "app": "Notes"});
  let end = list(
    &mut hands,
    json!([open, {"do": "look"}, {"do": "press", "control": 3}, {"do": "press", "control": 2}, {"do": "window"}, {"do": "look"}]),
  );
  assert!(!end.failed && end.text.contains("\"Cancel\""), "{}", end.text);
  let end = list(
    &mut hands,
    json!([open, {"do": "window", "title": "A.TXT"}, {"do": "press", "control": 2}]),
  );
  assert!(!end.failed, "{}", end.text);
  let end = list(&mut hands, json!([open, {"do": "window", "title": "Other"}]));
  assert!(
    end
      .text
      .starts_with("Failed in action 2: Notes has no window with \"Other\" in its title."),
    "{}",
    end.text
  );
}

#[test]
fn computer_takes_from_a_list_only_the_number_that_came_with_what_stands_there_now() {
  let (world, app) = notes();
  let window = world.window(&app, "b.txt", [field("Name", "Ada"), button("Delete")]);
  let mut hands = Hands::new(&world);
  let open = json!({"do": "open", "app": "Notes"});
  let wait = json!([open, {"do": "waitFor", "control": "Delete"}]);
  let ada = last_number(&list(&mut hands, wait.clone()).text, "Delete");
  world.sets(&window, "Name", "Bob");
  for looks in [json!({"do": "look"}), json!({"do": "look", "inside": ada})] {
    let end = list(&mut hands, json!([open, looks, {"do": "press", "control": ada}]));
    assert!(end.failed && end.text.contains("\"Bob\""), "{}", end.text);
  }
  assert!(world.done().is_empty());
  let end = list(&mut hands, wait);
  let bob = last_number(&end.text, "Delete");
  assert!(bob != ada && end.text.contains("\"Bob\""), "{}", end.text);
  let end = list(&mut hands, json!([open, {"do": "press", "control": bob}]));
  assert!(!end.failed, "{}", end.text);
}

#[test]
fn computer_ends_a_list_at_the_first_that_fails() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let open = json!({"do": "open", "app": "Notes"});
  let end = list(
    &mut hands,
    json!([open, {"do": "look"}, {"do": "press", "control": 3}, {"do": "press", "control": 99}, {"do": "type", "text": "a"}]),
  );
  assert!(
    end.text.starts_with(
      "Failed in action 4: There is no control 99 in what you have seen of this window. Look at all of it. \
                    Done before that: action 3 press 3.\n\n1 window"
    ),
    "{}",
    end.text
  );
  assert_eq!(world.done().len(), 1);
}

#[test]
fn computer_ends_a_list_when_it_is_stopped_during_its_last_action() {
  let (world, _) = notes();
  let actions = json!([{"do": "open", "app": "Notes"}, {"do": "look"}, {"do": "press", "control": 3}]);
  let mut hands = Hands::seeing(&world);
  let mut ends = |why| hands.is_stopped_by_save(&world, why, Work::List(from_value(actions.clone()).unwrap()));
  let end = ends(Why::Esc);
  assert!(end.failed && end.pictures.is_empty(), "{end:?}");
  assert_eq!(
    end.text,
    format!(
      "Failed: The user pressed Esc, and that ends the call. Ask them before you go on. Done before that: action 3 press \
       3.\n\n{NOTES}"
    )
  );
  // All was done, and only the time is over.
  let end = ends(Why::Late);
  assert!(
    !end.failed
      && end
        .text
        .ends_with("\n\nThere was no time left to tell all that has changed. Look before you go on."),
    "{end:?}"
  );
}

#[test]
fn computer_tells_of_a_list_what_went_out_before_it_failed() {
  let (world, _) = notes();
  world.fails_once_sent("Save", Trouble::Refused("No.".into()));
  let end = list(
    &mut Hands::new(&world),
    json!([{"do": "open", "app": "Notes"}, {"do": "look"}, {"do": "press", "control": 3}]),
  );
  assert!(
    end
      .text
      .starts_with("Failed in action 3: No. Done before that: action 3 press 3."),
    "{}",
    end.text
  );
  assert!(
    end
      .text
      .contains("\n\nNot known whether it has arrived: action 3 press 3. Look before"),
    "{}",
    end.text
  );
}

#[test]
fn computer_begins_no_list_that_has_something_wrong_in_it() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  for (action, wrong) in [
    (
      json!("press"),
      "An action is an object, such as {\"do\": \"press\", \"control\": 12}.",
    ),
    (json!({"control": 3}), "An action says in `do` what it does"),
    (
      json!({"do": "walk"}),
      "There is no `walk`. There are `apps`, `open`, `window`, `windows`, `look`,",
    ),
    (
      json!({"do": "press", "number": 3}),
      "`press` knows no `number`. It takes `control`.",
    ),
    (
      json!({"do": "press"}),
      "`press` takes the number of a control, as a look shows it, not nothing.",
    ),
    (
      json!({"do": "windows", "app": "a"}),
      "`windows` knows no `app`. It takes nothing more.",
    ),
    (
      json!({"do": "click", "control": 3, "point": [1, 1]}),
      "`click` takes only one of `control` and `point`.",
    ),
    (
      json!({"do": "click", "at": 3}),
      "`click` knows no `at`. It takes `control`, `button`, `times` and `keys`.",
    ),
    (
      json!({"do": "click", "point": [1, 1]}),
      "`click` takes the number of a control: you get no picture",
    ),
    (json!({"do": "look", "picture": true}), "You get no pictures."),
    (
      json!({"do": "open"}),
      "`open` takes `app` as the name of an app, a string, not nothing.",
    ),
  ] {
    let end = list(&mut hands, json!([{"do": "open", "app": "Notes"}, action]));
    let whole = format!("Failed in action 2: {wrong}");
    assert!(end.failed && end.text.starts_with(&whole), "{action}: {}", end.text);
  }
  assert!(hands.listening.asked.borrow().is_empty());
  let end = list(&mut hands, json!([{"do": "look"}]));
  assert!(
    end
      .text
      .starts_with("Failed in action 1: No app is open in this call yet."),
    "{}",
    end.text
  );
}
