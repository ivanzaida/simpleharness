use simpleharness_link::chat::What;
use simpleharness_link::turn::HelperNews;
use simpleharness_ui::browser::{Opens, Question as Asks};

use super::*;
use crate::browser::beside;
use crate::browser::keyboard::{TEXT, all_that_is_asked, all_that_is_opened, goes_into, with_a_new_chat};
use crate::support::scene::PHOTO_SORTER;

const OTHER: &str = "http://localhost:3000/";
const WAITS: &str = "waits while you use this page";

fn has_the_keyboard(window: &Beside<'_>, page: &PlayedPage) {
  assert_eq!(window.screen.focus().as_deref(), Some("played-page"));
  assert!(page.is_with_the_keyboard());
}

/// Neither does nor reads anything until `is_answered`, however long that takes, and then does it.
fn waits_until(window: &mut Beside<'_>, page: &PlayedPage, number: u64, is_answered: impl FnOnce(&mut Beside<'_>)) {
  page.take_done();
  let reads = page.reads_so_far();
  let calls = [click(3), look()].map(|does| window.asks(&who("Codex"), Some((number, IMPORT)), does));
  for call in calls {
    window.waits_for_the_person(call);
  }
  window.screen.wait(REST * 100);
  for call in calls {
    window.has_no_answer(call);
  }
  assert!(window.screen.shows(WAITS), "{}", window.screen.texts());
  assert_eq!((page.take_done(), page.reads_so_far()), (vec![], reads));
  is_answered(window);
  for call in calls {
    window.answers(call).unwrap();
  }
  assert_eq!((page.take_done(), page.reads_so_far()), (vec![pressed(3)], reads + 1));
}

#[test]
fn browser_agent_waits_for_the_answer_to_what_a_page_asks_you() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  for asks in all_that_is_asked() {
    window.screen.click(TEXT);
    page.has_asked(asks.clone());
    waits_until(&mut window, &page, number, |window| {
      assert!(page.is_asking(), "{asks:?}");
      let other = "browser-asks-other";
      let is_there = window.screen.is_there(other);
      window.screen.click(if is_there { other } else { "browser-asks-main" });
      window.screen.settle();
    });
    assert_eq!(page.asked().len(), 1, "{asks:?}: only the person has answered it");
  }
  page.has_a_file("timetable-2027.pdf");
  waits_until(&mut window, &page, number, |window| {
    assert!(window.screen.shows("timetable-2027.pdf"));
    let saves = window.screen.ids("browser-save-").remove(0);
    window.screen.click(&saves);
  });
  assert_eq!(page.asked(), ["save"]);
}

#[test]
fn browser_agent_waits_until_you_have_closed_what_a_page_has_open() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  for (says, opens) in all_that_is_opened() {
    window.screen.click("played-page");
    page.has_opened(opens);
    window.screen.settle();
    waits_until(&mut window, &page, number, |window| {
      assert!(
        page.has_something_open() && window.screen.outline().contains(says),
        "{says}"
      );
      window.screen.click(TEXT);
      window.screen.settle();
    });
    assert!(!page.has_something_open());
    assert_eq!(window.screen.focus().as_deref(), Some(TEXT));
  }
}

#[test]
fn browser_agent_does_not_say_what_it_has_read_when_a_page_asks_you_meanwhile() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.says("before");
  page.pauses(true);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
  window.has_no_answer(call);
  page.has_asked(Asks::SignIn);
  page.pauses(false);
  window.waits_for_the_person(call);
  page.says("behind");
  window.has_no_answer(call);
  page.asks_no_more();
  let Ok(Said::Text { text, .. }) = window.answers(call) else {
    panic!("{:?}", window.answer(call));
  };
  assert_eq!(text, "behind");
}

#[test]
fn browser_agent_leaves_the_keyboard_in_your_message() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.click(TEXT);
  let mut written = String::new();
  let mut writes = |window: &mut Beside<'_>, letter: &str| {
    window.screen.key(letter);
    written.push_str(letter);
    window.screen.settle();
    assert_eq!(window.screen.value(TEXT), written);
    assert_eq!(window.screen.focus().as_deref(), Some(TEXT), "{letter}");
  };
  writes(&mut window, "a");
  let (page, number) = window.shows(IMPORT, &who("Codex"));
  assert!(window.screen.is_there("browser-page"));
  writes(&mut window, "b");
  for does in [
    click(3),
    look(),
    Does::Fill {
      on: On::Number(4),
      text: "Ada".into(),
    },
    Does::Press {
      on: None,
      keys: "Enter".into(),
    },
    Does::Choose {
      on: On::Number(5),
      choice: "Skerry".into(),
    },
    Does::Scroll {
      right: 0.0,
      down: 600.0,
    },
  ] {
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), does);
    writes(&mut window, "c");
    window.answers(call).unwrap();
    writes(&mut window, "d");
  }
  // Whatever comes after a press of the agent, such as a list, is not for what is written here.
  page.has_opened(Opens::List {
    choices: [].into(),
    chosen: None,
  });
  writes(&mut window, "e");
  assert!(!page.is_with_the_keyboard());
  window.asks_the_person((number, IMPORT), WORDS);
  writes(&mut window, "f");
  assert!(window.screen.is_there("browser-asks"));
  window.shows(OTHER, &who("Codex"));
  writes(&mut window, "g");
  let number = window.screen.desk.pages.used().get_untracked()[1].page;
  assert_eq!(window.does((number, OTHER), Does::Close), Ok(Said::Closed));
  writes(&mut window, "h");
  assert_eq!(page.asked(), ["choose nothing"], "the page gets no key");
}

#[test]
fn browser_agent_opens_its_page_behind_the_one_that_has_the_keyboard() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.click("open-browser");
  window.screen.settle();
  // Half an address, and then a pause to think.
  window.screen.write("harbour-off");
  window.screen.wait(REST * 10);
  window.shows(IMPORT, &who("Codex"));
  window.screen.write("ice.example");
  assert_eq!(window.screen.value("browser-address"), "harbour-office.example");
  window.screen.key("Enter");
  window.screen.settle();
  let page = stage.web().last();
  has_the_keyboard(&window, &page);

  window.screen.wait(REST * 10);
  window.shows(OTHER, &who("Codex"));
  has_the_keyboard(&window, &page);
  page.has_asked(Asks::Confirm { text: "Again?".into() });
  window.screen.settle();
  assert_eq!(window.screen.focus().as_deref(), Some("browser-asks-main"));
  window.screen.wait(REST * 10);
  window.shows("http://localhost:3001/", &who("Codex"));
  assert_eq!(window.screen.focus().as_deref(), Some("browser-asks-main"));
  assert_eq!(window.screen.value("browser-address"), "harbour-office.example");

  // A button takes no letters, so nothing would go astray.
  window.screen.key("Esc");
  window.screen.settle();
  window.screen.click("browser-reload");
  window.screen.wait(REST);
  window.shows("http://localhost:3002/", &who("Codex"));
  assert_eq!(window.screen.value("browser-address"), "localhost:3002");
}

#[test]
fn browser_agent_that_closes_the_page_with_the_keyboard_gives_it_to_the_message() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  beside(&mut window.screen, OFFICE);
  let yours = stage.web().last();
  window.screen.click(TEXT);
  window.screen.wait(REST);
  let (page, number) = window.shows(IMPORT, &who("Codex"));
  window.screen.click("played-page");
  window.screen.key("a");
  assert_eq!(page.asked(), ["key a"]);
  drop(page);
  assert_eq!(window.does((number, IMPORT), Does::Close), Ok(Said::Closed));
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "harbour-office.example/sign-in");
  assert_eq!(window.screen.focus().as_deref(), Some(TEXT));
  window.screen.key("b");
  assert_eq!(window.screen.value(TEXT), "b");
  assert!(!yours.is_with_the_keyboard() && yours.asked().is_empty());
}

#[test]
fn browser_agent_box_lies_over_that_of_the_page() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.has_asked(Asks::Confirm { text: "Again?".into() });
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
  window.waits_for_the_person(call);
  window.screen.settle();
  window.screen.picture("browser-agent-waits-for-an-answer");
  window.screen.click("close-browser");
  window.screen.settle();
  assert_eq!(window.screen.focus().as_deref(), Some("browser-keep-open"));
  window.screen.click(TEXT);
  window.screen.key("F6");
  window.screen.settle();
  assert_eq!(window.screen.focus().as_deref(), Some("browser-keep-open"));
  window.screen.key("Enter");
  window.screen.settle();
  assert!(!window.screen.is_there("browser-in-use") && page.is_asking());
  window.screen.key("F6");
  window.screen.settle();
  assert_eq!(window.screen.focus().as_deref(), Some("browser-asks-main"));
  window.has_no_answer(call);

  window.screen.click("close-browser");
  window.screen.click("browser-close-anyway");
  assert_eq!(window.answers(call), Err(WhyNot::Closed));
  window.screen.settle();
  assert!(!window.screen.is_there("browser-page") && page.asked().is_empty());
}

#[test]
fn browser_agent_has_its_row_on_the_way_out_of_the_page() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let leaves_backwards = |window: &mut Beside<'_>| {
    window.screen.click(TEXT);
    window.screen.key("F6");
    window.screen.settle();
    has_the_keyboard(window, &page);
    window.screen.key("Shift+Tab");
    window.screen.settle();
    assert!(!page.is_with_the_keyboard());
    window.screen.focus()
  };
  assert_eq!(leaves_backwards(&mut window).as_deref(), Some("browser-take-over"));
  window.screen.key("Tab");
  window.screen.settle();
  has_the_keyboard(&window, &page);
  window.asks_the_person((number, IMPORT), WORDS);
  assert_eq!(leaves_backwards(&mut window).as_deref(), Some("browser-done"));
  window.ends_the_turn();
  stage.tells(&News::LeavePage(window.last));
  window.screen.settle();
  assert_eq!(leaves_backwards(&mut window).as_deref(), Some("browser-more"));
}

#[test]
fn browser_page_that_nobody_sees_any_more_has_no_keyboard() {
  let stage = codex_works_with(IMPORT);
  type Leaves<'t> = &'t dyn Fn(&mut Screen<'_>);
  let leaves: [(&str, Leaves<'_>); 3] = [
    ("the pane is closed", &|screen| screen.click("close-browser")),
    ("another chat", &|screen| screen.desk.places.go(Place::Chat(HEIC))),
    ("another page", &|screen| {
      let chat = screen.desk.known.shown().get_untracked();
      screen.desk.pages.open(&chat, &url(OTHER));
    }),
  ];
  for (name, leaves) in leaves {
    let mut window = Beside::on(&stage);
    beside(&mut window.screen, IMPORT);
    let page = stage.web().last();
    window.screen.click("played-page");
    window.screen.settle();
    has_the_keyboard(&window, &page);
    leaves(&mut window.screen);
    window.screen.settle();
    assert!(!page.is_with_the_keyboard(), "{name}");

    let mut window = Beside::on(&stage);
    beside(&mut window.screen, IMPORT);
    window.screen.click("browser-address");
    window.screen.settle();
    let of = window.screen.desk.pages.of(&window.chat());
    assert!(of.keyboard().is_in_the_pane());
    leaves(&mut window.screen);
    window.screen.settle();
    assert!(!of.keyboard().is_in_the_pane(), "{name}: the address");
  }
}

#[test]
fn browser_agent_is_not_let_into_a_page_by_another_project() {
  let stage = codex_works_with(IMPORT);
  let mut screen = with_a_new_chat(&stage);
  beside(&mut screen, IMPORT);
  assert!(screen.shows("You and agents"));
  screen.click("browser-who");
  screen.click("browser-only-you");
  screen.settle();
  assert!(screen.shows("Only you"));
  goes_into(&mut screen, PHOTO_SORTER);
  screen.until("it is loaded anew", |_| {
    stage.web().last().whose == Whose::OfProject(PHOTO_SORTER.to_owned())
  });
  screen.settle();
  assert!(screen.shows("Only you"), "{}", screen.texts());
  assert!(!stage.web().last().hands().is_shared());
}

#[test]
fn browser_agent_keeps_a_page_in_use_with_a_helper_that_goes_on_after_the_turn() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let deepseek = helper("DeepSeek", "Codex", 1);
  stage.chat(CSV, |chat| {
    let begun = HelperNews::Begun {
      by: scene::codex(),
      name: "fares".into(),
      task: "Look at the fares.".into(),
      call: "help-1".into(),
      terms: Default::default(),
    };
    chat.helps(1, begun);
  });
  let call = window.asks(&deepseek, Some((number, IMPORT)), click(3));
  window.answers(call).unwrap();
  let user = || page.hands().shown().agent.get_untracked();
  let uses = |window: &Beside<'_>| window.screen.desk.pages.used().get_untracked().len();
  assert_eq!(uses(&window), 2);
  stage.chat(CSV, |chat| _ = chat.add(What::Ended(Ended::Done)));
  window.screen.settle();
  assert_eq!((user().as_deref(), uses(&window)), (Some("DeepSeek"), 1));
  assert!(window.screen.shows("is using this page"));
  // Codex begins again while its helper is still there.
  stage.chat(CSV, |chat| {
    chat.said("And the parcels?");
    chat.begins(&scene::codex());
  });
  window.does((number, IMPORT), click(4)).unwrap();
  assert_eq!(uses(&window), 2);
  window.screen.click("close-browser");
  window.screen.settle();
  assert!(window.screen.shows("Codex is using this page."));
  window.screen.click("browser-keep-open");
  stage.chat(CSV, |chat| _ = chat.add(What::Ended(Ended::Done)));
  window.screen.settle();
  assert_eq!((user().as_deref(), uses(&window)), (Some("DeepSeek"), 1));
  stage.chat(CSV, |chat| chat.helps(1, HelperNews::Ended(Ended::Done)));
  window.screen.settle();
  assert_eq!((user(), uses(&window)), (None, 0));
}

#[test]
fn browser_agent_hears_at_once_that_a_page_does_not_react() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let reads = page.reads_so_far();
  page.is_stuck(true);
  for does in [click(3), look()] {
    let answer = window.does((number, IMPORT), does);
    assert!(
      matches!(&answer, Err(WhyNot::Failed(why)) if why.starts_with("The page does not answer")),
      "{answer:?}"
    );
  }
  assert_eq!((page.take_done(), page.reads_so_far()), (vec![], reads));
  page.is_stuck(false);
  window.does((number, IMPORT), click(3)).unwrap();
}
