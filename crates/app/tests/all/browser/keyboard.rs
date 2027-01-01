use std::time::Duration;

use lurq::app::events::{ImeEvent, MouseButton};
use lurq::layout::quad::Quad;
use simpleharness::place::{Pane, Place};
use simpleharness::web::{Missing, Page};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Theme;
use simpleharness_ui::browser::{Choice, Command, Fault, Opens, Picker, Picks, Question, Wish};
use simpleharness_ui::keys::BACK;

use super::{
  OFFICE, TIMES, addresses, adds_a_page, answers, beside, puts_the_pane_away, screen_on, stage, types,
  waits_for_approval,
};
use crate::support::scene::{CSV, FERRY_TIMES, HEIC, PHOTO_SORTER};
use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;
use crate::support::web::{PlayedPage, STOPS};

pub const TEXT: &str = "message-text";
pub const A_PAUSE: Duration = Duration::from_millis(500);

pub fn all_that_is_asked() -> [Question; 7] {
  let text = "Import 128 rows?";
  [
    Question::Says { text: text.into() },
    Question::Confirm { text: text.into() },
    Question::Prompt {
      text: text.into(),
      suggested: "Winter".into(),
    },
    Question::Leave,
    Question::SignIn,
    Question::Certificate {
      fault: Fault::Expired,
      to: "localhost".into(),
      by: "nobody".into(),
    },
    Question::Wishes(Wish::Location),
  ]
}

fn picker(picks: Picks, value: &str) -> Opens {
  Opens::Picker(Picker {
    picks,
    value: value.to_owned(),
    min: None,
    max: None,
    step: None,
    suggested: [].into(),
    can_be_empty: true,
  })
}

pub fn all_that_is_opened() -> [(&'static str, Opens); 5] {
  let choice = |(number, label): (usize, &str)| Choice {
    number,
    label: label.into(),
    group: None,
    can_be: true,
  };
  let command = Command::Does {
    number: 7,
    label: "Reload".into(),
    shortcut: "Ctrl R".into(),
    can_be: true,
  };
  let harbours: Vec<_> = ["Harbour", "Skerry", "Amrum"]
    .into_iter()
    .enumerate()
    .map(choice)
    .collect();
  [
    ("Reload", Opens::Menu([command].into())),
    (
      "Skerry",
      Opens::List {
        choices: harbours.into(),
        chosen: Some(1),
      },
    ),
    ("December 2026", picker(Picks::Date, "2026-12-25")),
    ("Clear", picker(Picks::Time, "13:30")),
    ("#4D6BFE", picker(Picks::Color, "#4d6bfe")),
  ]
}

fn sent(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Say { message, .. } => Some(message.text.clone()),
    _ => None,
  })
}

fn writes(screen: &mut Screen<'_>, text: &str) {
  for letter in text.chars() {
    match letter {
      ' ' => screen.key("Space"),
      letter => screen.key(&letter.to_string()),
    }
  }
}

#[test]
fn browser_keyboard_stays_in_the_message_whatever_a_page_asks() {
  for asks in all_that_is_asked() {
    let stage = stage();
    let mut screen = screen_on(&stage);
    beside(&mut screen, TIMES);
    let page = stage.web().last();
    screen.click(TEXT);
    writes(&mut screen, "read the ");
    page.has_asked(asks.clone());
    writes(&mut screen, "next ");
    screen.settle();
    assert!(screen.is_there("browser-asks"), "{asks:?}");
    screen.wait(A_PAUSE * 3);
    writes(&mut screen, "file");
    screen.settle();
    assert_eq!(screen.value(TEXT), "read the next file", "{asks:?}");
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{asks:?}");
    screen.key("Enter");
    screen.until("it is sent", |_| !sent(&stage).is_empty());
    assert_eq!(sent(&stage), ["read the next file"]);
    assert!(page.is_asking() && page.asked().is_empty(), "{asks:?}");
  }
}

#[test]
fn browser_keyboard_stays_in_what_is_open_in_the_chat() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click(TEXT);
  screen.key("/");
  screen.settle();
  assert!(screen.is_there("message-commands"));
  page.has_asked(Question::Prompt {
    text: "Name".into(),
    suggested: "".into(),
  });
  screen.settle();
  writes(&mut screen, "sea");
  screen.settle();
  assert!(screen.is_there("message-commands"), "the menu is still open");
  assert_eq!(screen.value(TEXT), "/sea");
  screen.key("Ctrl+A");
  screen.key("Delete");

  screen.compose(ImeEvent::Preedit {
    text: "ni".to_owned(),
    cursor: Some((2, 2)),
  });
  page.has_asked(Question::SignIn);
  screen.settle();
  screen.compose(ImeEvent::Commit("\u{4f60}".to_owned()));
  screen.settle();
  assert_eq!(screen.value(TEXT), "\u{4f60}");

  waits_for_approval(&stage, &mut screen);
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 1, "the question of the page is not in the way");

  screen.key("Ctrl+A");
  screen.key("Delete");
  let is_pencil = |id: &String| id.ends_with("-edit");
  let pencil = screen.ids("under-").into_iter().rfind(is_pencil).unwrap();
  screen.click(&pencil);
  screen.wait(A_PAUSE);
  assert!(screen.is_there("message-editing"));
  let before = screen.value(TEXT);
  page.has_asked(Question::Confirm { text: "Again?".into() });
  writes(&mut screen, " and");
  screen.settle();
  assert_eq!(screen.value(TEXT), format!("{before} and"));
  assert!(screen.is_there("message-editing") && screen.is_there("browser-asks"));
  assert!(page.asked().is_empty());
}

#[test]
fn browser_keyboard_goes_from_the_page_into_its_box_in_a_pause() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  let confirms = || Question::Confirm {
    text: "Import 128 rows?".into(),
  };
  screen.click("played-page");
  page.has_asked(confirms());
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-main"), "nobody writes");
  assert!(!page.is_with_the_keyboard());
  screen.key("Enter");
  screen.settle();
  assert_eq!(page.asked(), ["answer yes"]);
  assert_eq!(screen.focus().as_deref(), Some("played-page"), "it goes back");
  assert!(page.is_with_the_keyboard());

  screen.wait(A_PAUSE);
  screen.key("a");
  page.has_asked(confirms());
  for key in ["b", "Space", "Enter"] {
    screen.wait(A_PAUSE / 2);
    screen.key(key);
  }
  assert_eq!(
    page.asked(),
    ["key a", "key b", "key  ", "key Enter"],
    "it was meant for the page"
  );
  screen.wait(A_PAUSE);
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-main"));
  screen.key("Esc");
  screen.settle();
  assert_eq!(page.asked(), ["answer no"]);

  screen.wait(A_PAUSE);
  screen.hold_key("Enter");
  page.has_asked(confirms());
  screen.wait(A_PAUSE * 4);
  screen.hold("Enter", 3);
  assert_eq!(screen.focus().as_deref(), Some("played-page"), "it is held");
  assert!(page.is_asking());
  screen.wait(A_PAUSE);
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-main"));
  page.asked();
  screen.hold("Enter", 4);
  screen.settle();
  assert_eq!(
    page.asked(),
    ["answer yes"],
    "the rest of a key that is held is for nobody"
  );

  screen.wait(A_PAUSE);
  screen.let_go_of("Process");
  page.asked();
  page.has_asked(Question::SignIn);
  screen.wait(A_PAUSE * 4);
  assert_eq!(
    screen.focus().as_deref(),
    Some("played-page"),
    "a word of an input method is not done yet"
  );
}

#[test]
fn browser_keyboard_tab_leaves_the_page_even_before_a_pause_in_typing() {
  for (key, expected) in [("Tab", "browser-asks-name"), ("Shift+Tab", "browser-more")] {
    let stage = stage();
    let mut screen = screen_on(&stage);
    beside(&mut screen, TIMES);
    let page = stage.web().last();
    screen.click("played-page");
    screen.key("a");
    page.has_asked(Question::SignIn);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("played-page"));
    screen.key(key);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(expected));
    screen.key("b");
    screen.wait(A_PAUSE);
    assert_eq!(page.asked(), ["key a"]);
    assert!(!page.is_with_the_keyboard() && page.is_asking());
  }
}

#[test]
fn browser_keyboard_skips_the_page_behind_a_sign_in() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click(TEXT);
  page.has_asked(Question::SignIn);
  screen.settle();
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-name"));
  screen.key("Shift+Tab");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-more"));
  screen.key("x");
  screen.key("Tab");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-name"));
  screen.key("k");
  assert_eq!(screen.value("browser-asks-name"), "k");
  assert!(page.is_asking() && !page.is_with_the_keyboard() && page.asked().is_empty());
}

#[test]
fn browser_keyboard_skips_a_page_that_cannot_answer() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  for (stuck, button) in [(true, "browser-stop-script"), (false, "browser-load-again")] {
    screen.click("played-page");
    screen.settle();
    assert!(page.is_with_the_keyboard());
    page.asked();
    if stuck {
      page.is_stuck(true);
    } else {
      page.is_missing(Missing::NoAnswer);
    }
    screen.settle();
    screen.key("x");
    screen.key("Tab");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(button));
    screen.key("Shift+Tab");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-more"));
    assert!(!page.is_with_the_keyboard() && page.asked().is_empty());
    page.has_come();
    screen.settle();
  }
}

#[test]
fn browser_keyboard_answers_what_a_page_asks() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click("played-page");
  let [says, confirms, prompts, leaves, signs_in, certificate, wishes] = all_that_is_asked();
  for (asks, keys, answer) in [
    (says.clone(), vec!["Esc"], "answer yes"),
    (says, vec!["Enter"], "answer yes"),
    (confirms.clone(), vec!["Shift+Tab", "Enter"], "answer no"),
    (confirms, vec!["Esc"], "answer no"),
    (prompts.clone(), vec!["End", "4", "Enter"], "answer text Winter4"),
    (prompts, vec!["Esc"], "answer no"),
    (leaves.clone(), vec!["Enter"], "answer no"),
    (leaves, vec!["Shift+Tab", "Space"], "answer yes"),
    (signs_in, vec!["k", "Tab", "f", "Enter"], "answer sign in k f"),
    (certificate, vec!["Enter"], "answer no"),
    (wishes.clone(), vec!["Enter"], "answer no"),
    (
      wishes,
      vec!["Shift+Tab", "Shift+Tab", "Space", "Tab", "Enter"],
      "answer yes, for good",
    ),
  ] {
    screen.wait(A_PAUSE);
    page.has_asked(asks.clone());
    screen.settle();
    for key in &keys {
      screen.key(key);
      screen.settle();
    }
    assert_eq!(page.asked(), [answer], "{asks:?} {keys:?}");
    assert!(!screen.is_there("browser-asks"));
  }

  screen.click(TEXT);
  page.has_asked(Question::Confirm { text: "Again?".into() });
  screen.settle();
  let at = screen.bounds("browser-asks");
  screen.click_at(at.x + 20.0, at.y + 20.0, MouseButton::Left, 1);
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert_eq!(
    page.asked(),
    ["answer yes"],
    "a press into the box leads the keyboard there"
  );
}

#[test]
fn browser_keyboard_goes_with_one_press_from_all_that_a_page_has_open() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  let mut written = String::new();
  let presses = |screen: &mut Screen<'_>, letter: &str, when: &str, written: &mut String| {
    screen.click(TEXT);
    screen.key("End");
    screen.key(letter);
    screen.settle();
    written.push_str(letter);
    assert_eq!(screen.value(TEXT), *written, "{when}");
    assert!(!page.is_with_the_keyboard(), "{when}");
  };
  let into_the_page = |screen: &mut Screen<'_>| {
    screen.click("played-page");
    screen.settle();
    page.asked();
    screen.key("p");
    assert_eq!(page.asked(), ["key p"]);
  };
  for (says, opens) in all_that_is_opened() {
    into_the_page(&mut screen);
    page.has_opened(opens);
    screen.settle();
    if !screen.outline().contains(says) {
      panic!("{says}: {:?} {}", screen.ids("browser-"), page.has_something_open());
    }
    assert!(page.is_with_the_keyboard(), "the page keeps it");
    assert!(!screen.hears_a_key_on_the_page(), "{says}");
    presses(&mut screen, "a", says, &mut written);
    assert!(!page.has_something_open(), "{says}");
    assert!(!screen.outline().contains(says), "{says}");
    assert_eq!(page.asked().len(), 1, "{says}");
  }
  for asks in all_that_is_asked() {
    into_the_page(&mut screen);
    screen.wait(A_PAUSE);
    page.has_asked(asks.clone());
    screen.settle();
    presses(&mut screen, "b", &format!("{asks:?}"), &mut written);
    assert!(page.is_asking(), "it is still there");
    page.answers(
      page.asks().get_untracked().unwrap().number,
      simpleharness_ui::browser::Given::No,
      false,
    );
    screen.settle();
  }
  into_the_page(&mut screen);
  page.fills_all();
  presses(&mut screen, "c", "it fills the pane", &mut written);
  into_the_page(&mut screen);
  page.is_stuck(true);
  screen.settle();
  assert!(screen.shows("The page does not react"));
  presses(&mut screen, "d", "it does not react", &mut written);

  page.is_stuck(false);
  screen.settle();
  for button in [MouseButton::Right, MouseButton::Middle] {
    for place in [TEXT, "browser-address", "sidebar-search"] {
      for opens in [None, Some(all_that_is_opened()[1].1.clone())] {
        let is_open = opens.is_some();
        screen.wait(A_PAUSE);
        into_the_page(&mut screen);
        opens.into_iter().for_each(|opens| page.has_opened(opens));
        screen.settle();
        let (x, y) = screen.bounds(place).center();
        screen.click_at(x, y, button, 1);
        screen.settle();
        page.asked();
        screen.key("End");
        screen.key("e");
        screen.settle();
        let (heard, field) = (page.asked(), screen.focus());
        let what = format!("{button:?} on {place}, a list is open: {is_open}, {field:?}: {heard:?}");
        assert!(heard.is_empty(), "{what}");
        let field = field.expect(&what);
        assert_eq!(field, if place == "browser-address" { place } else { TEXT }, "{what}");
        assert!(screen.value(&field).ends_with('e'), "{what}");
        if field == TEXT {
          written.push('e');
        }
      }
    }
  }
}

#[test]
fn browser_keyboard_gives_a_page_the_color_as_one_goes_on_elsewhere() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  fn presses(screen: &mut Screen<'_>, button: MouseButton) {
    let (x, y) = screen.bounds(TEXT).center();
    screen.click_at(x, y, button, 1);
  }
  type Goes = fn(&mut Screen<'_>);
  let goes: [(&str, Goes); 7] = [
    ("the message", |screen| screen.click(TEXT)),
    ("the address", |screen| screen.click("browser-address")),
    ("a finger", |screen| screen.tap_with_finger(TEXT)),
    ("the right button", |screen| presses(screen, MouseButton::Right)),
    ("the wheel", |screen| presses(screen, MouseButton::Middle)),
    ("the page", |screen| {
      let at = screen.bounds("played-page");
      screen.click_at(at.x + at.width - 8.0, at.y + 8.0, MouseButton::Left, 1);
    }),
    ("another chat", |screen| screen.open(HEIC)),
  ];
  let opens = |screen: &mut Screen<'_>| {
    screen.wait(A_PAUSE);
    screen.click("played-page");
    screen.settle();
    page.asked();
    page.has_opened(picker(Picks::Color, "#4d6bfe"));
    screen.settle();
  };
  for (name, goes) in goes {
    opens(&mut screen);
    screen.click("browser-picker-color-area");
    goes(&mut screen);
    screen.settle();
    let asked = page.asked();
    let is_another = |asked: &String| asked.starts_with("choose Value(\"#") && !asked.contains("4d6bfe");
    assert!(asked.len() == 1 && asked.iter().all(is_another), "{name}: {asked:?}");
    assert!(!page.has_something_open(), "{name}");
  }
  screen.open(CSV);
  screen.settle();
  opens(&mut screen);
  screen.click("browser-picker-color-hex");
  screen.key("Ctrl+A");
  screen.write("ff8800");
  screen.click(TEXT);
  screen.key("a");
  screen.settle();
  assert_eq!(page.asked(), ["choose Value(\"#ff8800\")"], "typed, and no Enter");
  assert_eq!(screen.value(TEXT), "a");
}

#[test]
fn browser_keyboard_goes_with_one_tap_of_a_finger() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click(TEXT);
  let mut written = String::new();
  for opens in [None, Some(all_that_is_opened()[1].1.clone())] {
    screen.tap_with_finger("played-page");
    screen.settle();
    page.asked();
    screen.key("p");
    assert_eq!(page.asked(), ["key p"]);
    opens.into_iter().for_each(|opens| page.has_opened(opens));
    screen.settle();
    screen.tap_with_finger(TEXT);
    screen.key("End");
    screen.key("a");
    screen.settle();
    written.push('a');
    assert_eq!(screen.value(TEXT), written);
    assert!(!page.is_with_the_keyboard() && !page.has_something_open());
  }
}

#[test]
fn browser_keyboard_is_not_taken_by_what_a_page_opens_later() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click("played-page");
  screen.settle();
  screen.click(TEXT);
  for (says, opens) in all_that_is_opened() {
    writes(&mut screen, "ab");
    page.has_opened(opens);
    writes(&mut screen, "cd");
    screen.settle();
    assert!(!screen.outline().contains(says), "{says}");
    screen.until("it is closed", |_| !page.has_something_open());
  }
  assert_eq!(screen.value(TEXT), "abcd".repeat(5));
  assert!(page.asked().iter().all(|asked| asked == "choose nothing"));
}

#[test]
fn browser_keyboard_allows_no_approval_from_the_pane() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  let page = stage.web().last();
  waits_for_approval(&stage, &mut screen);
  let tab = screen.ids("tab-page-").pop().unwrap();
  for place in ["browser-address", "browser-reload", "played-page", &tab] {
    screen.click(place);
    screen.settle();
    screen.key("Ctrl+Enter");
    screen.settle();
    assert_eq!(answers(&stage), 0, "{place}");
  }
  screen.click("browser-address");
  screen.settle();
  for _ in 0..2 {
    screen.key("Esc");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-address"));
    screen.key("Ctrl+Enter");
    screen.settle();
    assert_eq!(answers(&stage), 0, "there was nothing to give up");
  }
  page.can_go(true, false);
  type Goes = fn(&PlayedPage);
  let goes: [(&str, Goes); 3] = [
    ("browser-back", |page| page.can_go(false, false)),
    ("browser-reload", |page| page.is_loading(true)),
    ("browser-stop", |page| page.is_loading(false)),
  ];
  for (button, goes) in goes {
    screen.settle();
    screen.wait(A_PAUSE);
    screen.click(button);
    goes(&page);
    screen.settle();
    screen.key("Ctrl+Enter");
    screen.settle();
    assert_eq!(answers(&stage), 0, "{button} is gone: {:?}", screen.focus());
  }
  page.is_missing(Missing::NoAnswer);
  screen.settle();
  screen.click("browser-load-again");
  page.has_come();
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 0, "the page has come: {:?}", screen.focus());
  page.has_a_file("timetable-2027.pdf");
  screen.settle();
  let not_now = screen.ids("browser-not-saved-").remove(0);
  screen.click(&not_now);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 0, "the file is gone: {:?}", screen.focus());
  let cross = screen.ids("close-page-").remove(0);
  screen.click(&cross);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 0, "the tab is gone: {:?}", screen.focus());
  screen.click("played-page");
  screen.wait(A_PAUSE);
  page.has_asked(Question::Prompt {
    text: "Press Ctrl+Enter to go on".into(),
    suggested: "".into(),
  });
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-answer"));
  for key in ["Ctrl+Enter", "Ctrl+K", "Ctrl+,", BACK] {
    screen.key(key);
    screen.settle();
  }
  assert_eq!(answers(&stage), 0);
  assert!(!screen.is_there("search-chats") && screen.is_there("browser-asks"));
  assert!(!screen.hears_a_key_on_the_page());
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("approval-allow"), "the key was for the page alone");
  screen.key("F6");
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), 1);

  waits_for_approval(&stage, &mut screen);
  screen.click("played-page");
  screen.settle();
  let approval = screen.bounds("approval-allow");
  screen.click_at(approval.x, approval.y - 12.0, MouseButton::Left, 1);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(
    answers(&stage),
    2,
    "one has pressed beside the question: {:?}",
    screen.focus()
  );
}

#[test]
fn browser_keyboard_is_where_it_was_when_one_comes_back_to_a_tab() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  adds_a_page(&mut screen);
  screen.settle();
  types(&mut screen, "localhost:3000/wide?month=1");
  let wide = stage.web().last();
  assert!(wide.is_with_the_keyboard(), "one types where one has gone");
  let tabs = screen.ids("tab-page-");
  for _ in 0..3 {
    screen.click(&tabs[0]);
    screen.settle();
    assert_ne!(screen.focus().as_deref(), Some("browser-address"));
    screen.wait(A_PAUSE);
    screen.click(&tabs[1]);
    screen.settle();
    assert!(wide.is_with_the_keyboard());
    assert_ne!(screen.focus().as_deref(), Some("browser-address"), "it had left it");
    screen.wait(A_PAUSE);
  }

  screen.click("browser-address");
  screen.settle();
  for _ in 0..2 {
    screen.click(&tabs[0]);
    screen.settle();
    screen.wait(A_PAUSE);
    screen.click(&tabs[1]);
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-address"));
    screen.key("Ctrl+C");
    assert_eq!(
      screen.copied().as_deref(),
      Some("http://localhost:3000/wide?month=1"),
      "all of it is marked"
    );
    screen.wait(A_PAUSE);
  }

  screen.open(HEIC);
  screen.open(CSV);
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TEXT), "another chat is no other tab");
}

fn text_cursors(screen: &mut Screen<'_>) -> usize {
  let fields: Vec<_> = [TEXT, "browser-address"].map(|id| screen.bounds(id)).into();
  let is_in = |x: f32, y: f32| {
    fields
      .iter()
      .any(|field| x >= field.x - 2.0 && x <= field.x + field.width && y >= field.y && y <= field.y + field.height)
  };
  // They blink.
  let seen = (0..12).map(|turn| {
    screen.resize(1536, 900 + turn % 2);
    let painted = screen.painted();
    let is_one = |quad: &&Quad| quad.width <= 2.0 && (10.0..30.0).contains(&quad.height) && is_in(quad.x, quad.y);
    painted.iter().filter(is_one).count()
  });
  seen.max().unwrap_or_default()
}

#[test]
fn browser_keyboard_has_one_text_cursor() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.key("Ctrl+N");
  screen.settle();
  screen.click("message-text");
  screen.settle();
  let chat = screen.desk.known.shown().get_untracked();
  screen.desk.pages.show(&chat);
  screen.desk.side.open(Pane::Browser);
  screen.settle();
  assert_eq!(text_cursors(&mut screen), 1);
  for address in ["localhost:3000", "harbour-office.example", "localhost:3000/a"] {
    screen.click("browser-address");
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 1, "{address}");
    screen.key("Ctrl+A");
    screen.write(address);
    screen.key("Enter");
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 0, "it is in the page: {address}");
    screen.click(TEXT);
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 1, "{address}");
  }
  for address in ["harbour-office.example/a", "localhost:3000/b"] {
    screen.wait(Duration::from_secs(1));
    adds_a_page(&mut screen);
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 1, "a new page: {address}");
    screen.write(address);
    screen.key("Enter");
    screen.settle();
    stage.web().last().is_called("Example Domain");
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 0, "{address}");
    screen.click(TEXT);
    screen.settle();
    assert_eq!(text_cursors(&mut screen), 1, "{address}");
  }
  let first = screen.ids("tab-page-").remove(0);
  screen.click(&first);
  screen.settle();
  screen.click(TEXT);
  screen.settle();
  assert_eq!(text_cursors(&mut screen), 1);
}

#[test]
fn browser_keyboard_goes_through_the_page_with_tab_and_out_of_it() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click("browser-address");
  let mut stops = Vec::new();
  while !page.is_with_the_keyboard() {
    screen.key("Tab");
    screen.settle();
    stops.extend(screen.focus());
    assert!(stops.len() < 5, "{stops:?}");
  }
  assert_eq!(page.stop_of_tab(), 1);
  for stop in 2..=STOPS {
    screen.key("Tab");
    screen.settle();
    assert_eq!(page.stop_of_tab(), stop);
  }
  screen.key("Tab");
  screen.settle();
  assert!(!page.is_with_the_keyboard());
  let after = screen.focus().expect("the focus is somewhere");
  assert!(!after.starts_with("browser-"), "it goes on behind the pane: {after}");
  screen.key("Shift+Tab");
  screen.settle();
  assert!(page.is_with_the_keyboard(), "{:?}", screen.focus());
  assert_eq!(page.stop_of_tab(), STOPS, "from behind it comes to the last");
  for _ in 0..STOPS {
    screen.key("Shift+Tab");
    screen.settle();
  }
  assert!(!page.is_with_the_keyboard());
  assert_eq!(
    screen.focus().as_deref(),
    Some("browser-more"),
    "it stands before the page"
  );
  screen.key("Tab");
  screen.settle();
  assert!(page.is_with_the_keyboard());
  assert!(page.asked().is_empty(), "the page hears no key that lurq acts on");
}

#[test]
fn browser_keyboard_goes_round_with_f6() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  screen.click(TEXT);
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TEXT), "there is no page");
  screen.click("open-browser");
  screen.settle();
  screen.click(TEXT);
  screen.key("F6");
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("browser-address"),
    "it goes nowhere yet"
  );

  types(&mut screen, "localhost:8080");
  let page = stage.web().last();
  screen.click(TEXT);
  for _ in 0..2 {
    screen.key("F6");
    screen.settle();
    assert!(page.is_with_the_keyboard());
    screen.key("F6");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-address"));
    screen.key("F6");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
  }
  page.has_asked(Question::Confirm { text: "Again?".into() });
  screen.settle();
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-main"));
  screen.click(TEXT);
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-main"), "once more");
  screen.key("F6");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));

  screen.hover("browser-address");
  screen.click(TEXT);
  screen.hover("browser-address");
  screen.wait(Duration::from_secs(1));
  assert!(
    screen.shows("F6 leads from the message box to the page"),
    "{}",
    screen.texts()
  );
}

#[test]
fn browser_keyboard_is_in_the_page_that_a_link_has_opened() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let times = stage.web().last();
  screen.click("played-page");
  screen.settle();
  assert!(stage.web().opens_a_window(&times, "http://localhost:8080/fares"));
  screen.settle();
  let fares = stage.web().last();
  assert!(fares.is_with_the_keyboard() && !times.is_with_the_keyboard());
  screen.key("a");
  assert_eq!(fares.asked(), ["key a"]);
  assert!(times.asked().is_empty());
  fares.closes_by_itself();
  drop(fares);
  screen.until("it is gone", |screen| screen.ids("tab-page-").len() == 1);
  screen.settle();
  assert!(times.is_with_the_keyboard(), "it goes back to the one that opened it");

  screen.click(TEXT);
  assert!(stage.web().opens_a_window(&times, "http://localhost:8080/parcels"));
  writes(&mut screen, "ab");
  screen.settle();
  assert!(screen.shows("The page http://localhost:8080/parcels"));
  assert_eq!(screen.value(TEXT), "ab");
  assert!(!stage.web().last().is_with_the_keyboard());
}

#[test]
fn browser_keeps_what_a_page_asks_until_somebody_sees_it() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  beside(&mut screen, OFFICE);
  let (times, office) = (stage.web().pages().remove(0), stage.web().last());
  for page in [&times, &office] {
    page.has_asked(Question::Confirm {
      text: page.address().get_untracked().into(),
    });
  }
  screen.settle();
  assert!(screen.shows(OFFICE) && !screen.shows(&format!("{TIMES} ")));
  let first = screen.ids("tab-page-").remove(0);
  screen.click(&first);
  screen.settle();
  assert_eq!(screen.text("browser-asks-text"), TIMES);
  puts_the_pane_away(&mut screen);
  screen.open(HEIC);
  screen.open(CSV);
  screen.settle();
  assert!(times.is_asking() && office.is_asking());
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.click("browser");
  screen.settle();
  screen.click("browser-asks-main");
  screen.settle();
  assert_eq!(times.asked(), ["answer yes"]);

  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  drop((times, office));
  screen.until("they go with their chat", |_| stage.web().pages().is_empty());
}

#[test]
fn browser_offers_to_save_a_file_above_the_page() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click(TEXT);
  for (button, answer) in [("browser-save-", "save"), ("browser-not-saved-", "do not save")] {
    writes(&mut screen, "ab");
    page.has_a_file("timetable-2027.pdf");
    writes(&mut screen, "cd");
    screen.settle();
    assert!(screen.shows("timetable-2027.pdf") && screen.shows("2.1 MB from localhost:8080"));
    assert!(!screen.is_there("browser-asks"), "the page goes on");
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    screen.wait(A_PAUSE);
    let button = screen.ids(button).remove(0);
    screen.click(&button);
    screen.settle();
    assert_eq!(page.asked(), [answer]);
    assert!(!screen.shows("timetable-2027.pdf"));
    screen.click(TEXT);
  }
  assert_eq!(screen.value(TEXT), "abcdabcd");
}

pub fn goes_into(screen: &mut Screen<'_>, folder: &str) {
  screen.wait(Duration::from_secs(1));
  screen.click("under-box-project");
  screen.click(&format!("choose-project-{folder}"));
  screen.settle();
}

pub fn with_a_new_chat(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.side.widen(520.0, true);
  screen.desk.places.go(Place::NewChat {
    project: Some(FERRY_TIMES.to_owned()),
  });
  screen.settle();
  screen
}

#[test]
fn browser_keyboard_skips_the_buttons_behind_the_project_decision() {
  for (button, action) in [("browser-stop-script", "stop"), ("browser-load-again", "load again")] {
    let stage = stage();
    let mut screen = with_a_new_chat(&stage);
    beside(&mut screen, TIMES);
    let page = stage.web().last();
    page.is_written_in(true);
    if action == "stop" {
      page.is_stuck(true);
    } else {
      page.is_missing(Missing::Other);
    }
    goes_into(&mut screen, PHOTO_SORTER);
    screen.awaits_id("browser-left-behind");
    assert!(screen.is_there(button));
    screen.click(TEXT);
    for (key, expected) in [
      ("F6", "browser-keep-left-behind"),
      ("Shift+Tab", "browser-close-left-behind"),
      ("Shift+Tab", "browser-more"),
      ("Tab", "browser-close-left-behind"),
      ("Tab", "browser-keep-left-behind"),
    ] {
      screen.key(key);
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some(expected), "{key} with {button}");
    }
    screen.key("Enter");
    screen.settle();
    assert!(!screen.is_there("browser-left-behind"));
    assert!(page.asked().is_empty());
    screen.key("Tab");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some(button));
    screen.key("Enter");
    screen.settle();
    assert_eq!(page.asked(), [action]);
  }
}

#[test]
fn browser_keyboard_leaves_stop_when_a_prompt_covers_it() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  screen.click("played-page");
  page.is_stuck(true);
  screen.settle();
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("browser-stop-script"));
  page.has_asked(Question::SignIn);
  screen.settle();
  screen.key("Enter");
  screen.wait(A_PAUSE);
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-name"));
  screen.key("Shift+Tab");
  assert_eq!(screen.focus().as_deref(), Some("browser-more"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("browser-asks-name"));
  assert!(page.asked().is_empty());
}

#[test]
fn browser_keyboard_waits_between_a_prompt_and_the_project_decision() {
  for expected in ["browser-keep-left-behind", "browser-close-left-behind", TEXT] {
    let stage = stage();
    let mut screen = with_a_new_chat(&stage);
    beside(&mut screen, TIMES);
    let page = stage.web().last();
    page.is_written_in(true);
    goes_into(&mut screen, PHOTO_SORTER);
    screen.awaits_id("browser-left-behind");
    screen.click(TEXT);
    page.has_asked(Question::Prompt {
      text: "Which timetable?".into(),
      suggested: "Winter".into(),
    });
    screen.settle();
    screen.key("F6");
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-asks-answer"));
    screen.key("Esc");
    screen.settle();
    assert_eq!(page.asked(), ["answer no"]);
    assert!(screen.is_there("browser-left-behind"));
    assert_ne!(screen.focus().as_deref(), Some("browser-keep-left-behind"));
    assert!(!page.is_with_the_keyboard());
    match expected {
      TEXT => {
        screen.click(TEXT);
        screen.key("m");
        assert_eq!(screen.value(TEXT), "m");
      }
      "browser-close-left-behind" => {
        screen.key("Tab");
        assert_eq!(screen.focus().as_deref(), Some(expected), "immediately after Tab");
      }
      _ => screen.key("Enter"),
    }
    screen.wait(A_PAUSE);
    assert_eq!(screen.focus().as_deref(), Some(expected));
    assert!(screen.is_there("browser-left-behind"));
    assert!(page.asked().is_empty());
  }
}

#[test]
fn browser_keyboard_goes_into_the_box_of_a_page_that_is_left_behind() {
  let stage = stage();
  let mut screen = with_a_new_chat(&stage);
  beside(&mut screen, OFFICE);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  page.is_written_in(true);
  let tabs = screen.ids("tab-page-");
  type Leads<'t> = &'t dyn Fn(&mut Screen<'_>);
  let leads: [(&str, Leads<'_>); 2] = [
    ("F6", &|screen| screen.key("F6")),
    ("a tab", &|screen| {
      screen.click(&tabs[0]);
      screen.settle();
      screen.wait(A_PAUSE);
      screen.click(&tabs[1]);
    }),
  ];
  for (name, leads) in leads {
    for key in ["Esc", "Enter"] {
      goes_into(&mut screen, PHOTO_SORTER);
      screen.awaits_id("browser-left-behind");
      screen.click(TEXT);
      leads(&mut screen);
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some("browser-keep-left-behind"), "{name}");
      assert!(!page.is_with_the_keyboard(), "{name}");
      screen.key("a");
      screen.settle();
      assert_eq!(page.asked(), [""; 0], "{name}");
      assert!(screen.is_there("browser-left-behind"), "{name}");
      screen.key(key);
      screen.settle();
      assert!(!screen.is_there("browser-left-behind"), "{name} {key}");
      assert_eq!(
        screen.focus().as_deref(),
        Some("played-page"),
        "{name} {key}: it goes back"
      );
      assert!(page.is_with_the_keyboard());
      goes_into(&mut screen, FERRY_TIMES);
    }
  }
}

#[test]
fn browser_asks_first_when_something_was_pasted_into_a_page() {
  let stage = stage();
  let mut screen = with_a_new_chat(&stage);
  beside(&mut screen, TIMES);
  let page = stage.web().last();
  for keys in ["Ctrl+V", "Ctrl+Shift+V", "Shift+Insert", "Ctrl+X", "Delete", "a"] {
    page.is_written_in(false);
    screen.click("played-page");
    screen.settle();
    screen.key(keys);
    goes_into(&mut screen, PHOTO_SORTER);
    screen.until(&format!("it asks after {keys}"), |screen| {
      screen.is_there("browser-left-behind")
    });
    goes_into(&mut screen, FERRY_TIMES);
    screen.until("it is where it belongs", |screen| {
      !screen.is_there("browser-left-behind")
    });
  }
  page.is_written_in(false);
  screen.click("played-page");
  for keys in ["Ctrl+C", "Ctrl+A", "Down", "Esc"] {
    screen.key(keys);
  }
  drop(page);
  goes_into(&mut screen, PHOTO_SORTER);
  screen.until("it is loaded anew", |_| {
    stage.web().last().whose == simpleharness::web::rules::Whose::OfProject(PHOTO_SORTER.to_owned())
  });
}

#[test]
fn browser_goes_with_a_new_chat_into_another_project() {
  let stage = stage();
  let mut screen = with_a_new_chat(&stage);
  beside(&mut screen, OFFICE);
  beside(&mut screen, TIMES);
  goes_into(&mut screen, PHOTO_SORTER);
  screen.until("it is loaded anew", |_| {
    stage.web().last().whose == simpleharness::web::rules::Whose::OfProject(PHOTO_SORTER.to_owned())
  });
  screen.settle();
  assert_eq!(
    addresses(&stage),
    [OFFICE, TIMES],
    "your own page has nothing to do with it"
  );
  assert_eq!(screen.ids("tab-page-").len(), 2);

  let page = stage.web().last();
  page.is_written_in(true);
  goes_into(&mut screen, FERRY_TIMES);
  screen.awaits("This page still belongs to photo-sorter.");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.click("browser-keep-left-behind");
  screen.settle();
  assert!(!screen.is_there("browser-left-behind"));
  assert!(std::sync::Arc::ptr_eq(&page, &stage.web().last()), "nothing is lost");
  goes_into(&mut screen, PHOTO_SORTER);
  assert!(!screen.is_there("browser-left-behind"), "it is where it belongs");
  goes_into(&mut screen, FERRY_TIMES);
  screen.awaits_id("browser-left-behind");
  goes_into(&mut screen, PHOTO_SORTER);
  screen.until("nothing is asked any more", |screen| {
    !screen.is_there("browser-left-behind")
  });
  goes_into(&mut screen, FERRY_TIMES);
  screen.awaits_id("browser-left-behind");
  drop(page);
  screen.click("browser-close-left-behind");
  screen.settle();
  assert_eq!(addresses(&stage), [OFFICE]);
}

#[test]
fn browser_tells_the_pages_the_theme_of_the_app() {
  let stage = stage();
  let mut screen = screen_on(&stage);
  assert_eq!(stage.web().theme(), Some(Theme::Dark));
  light(&stage);
  screen.until("they are told", |_| stage.web().theme() == Some(Theme::Light));
}
