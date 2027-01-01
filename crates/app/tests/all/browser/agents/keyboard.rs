use simpleharness_link::turn::HelperNews;
use simpleharness_ui::browser::Opens;

use super::*;
use crate::browser::beside;
use crate::browser::keyboard::{TEXT, all_that_is_asked, all_that_is_opened, goes_into, with_a_new_chat};
use crate::support::scene::PHOTO_SORTER;

const OTHER: &str = "http://localhost:3000/";
const WAITS: &str = "waits while you use this page";
const WAITS_FOR_ANSWER: &str = "waits until you have answered the page";

const ANSWERED: (&str, PersonHas) = (WAITS_FOR_ANSWER, PersonHas::AnsweredThePage);
const LEFT: (&str, PersonHas) = (WAITS, PersonHas::LeftThePage);

fn has_the_keyboard(window: &Beside<'_>, page: &PlayedPage) {
  assert_eq!(window.screen.focus().as_deref(), Some("played-page"));
  assert!(page.is_with_the_keyboard());
}

fn waits_until(
  (window, page, number): (&mut Beside<'_>, &PlayedPage, u64),
  (says, has): (&str, PersonHas),
  is_answered: impl FnOnce(&mut Beside<'_>),
) {
  page.take_done();
  let reads = page.reads_so_far();
  let calls = [click(3), look()].map(|does| window.asks(&who("Codex"), Some((number, IMPORT)), does));
  for call in calls {
    window.waits_for_the_person(call);
  }
  // Only once they rest it is known that they have to be asked.
  for _ in 0..2 {
    window.screen.wait(REST * 100);
    for call in calls {
      window.has_no_answer(call);
    }
  }
  assert!(window.screen.shows(says), "{}", window.screen.texts());
  assert_eq!((page.take_done(), page.reads_so_far()), (vec![], reads));
  assert_eq!(calls.map(|call| window.waits_until(call)), [Some(has); 2]);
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
    waits_until((&mut window, &page, number), ANSWERED, |window| {
      assert!(page.is_asking(), "{asks:?}");
      let other = "browser-asks-other";
      let is_there = window.screen.is_there(other);
      window.screen.click(if is_there { other } else { "browser-asks-main" });
      window.screen.settle();
    });
    assert_eq!(page.asked().len(), 1, "{asks:?}: only the person has answered it");
  }
  page.has_a_file("timetable-2027.pdf");
  waits_until((&mut window, &page, number), ANSWERED, |window| {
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
    waits_until((&mut window, &page, number), LEFT, |window| {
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
      within: None,
    },
    Does::Press {
      on: None,
      keys: "Enter".into(),
      within: None,
    },
    Does::Choose {
      on: On::Number(5),
      choice: "Skerry".into(),
      within: None,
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

fn that_move_the_focus() -> [Does; 5] {
  let on = On::Number(4);
  [
    click(4),
    Does::Fill {
      on: on.clone(),
      text: "Ada".into(),
      within: None,
    },
    Does::Press {
      on: Some(on.clone()),
      keys: "a".into(),
      within: None,
    },
    Does::Press {
      on: None,
      keys: "Backspace".into(),
      within: None,
    },
    Does::Choose {
      on,
      choice: "Skerry".into(),
      within: None,
    },
  ]
}

fn scroll() -> Does {
  Does::Scroll { right: 0.0, down: 60.0 }
}

#[test]
fn browser_agent_leaves_you_the_field_in_which_you_write() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  for does in that_move_the_focus() {
    window.screen.click("played-page");
    page.is_used_by_keys(true);
    window.screen.key("s");
    window.screen.wait(REST);
    page.asked();
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), does.clone());
    window.is_told_that_it_waits_until(call, PersonHas::LeftThePage);
    assert!(window.screen.shows(WAITS) && window.screen.shows(GOES_ON));
    window.does((number, IMPORT), look()).unwrap();
    window.does((number, IMPORT), scroll()).unwrap();
    assert!(matches!(&*page.take_done(), [Act::Scroll { .. }]), "{does:?}");
    window.screen.key("k");
    window.screen.wait(REST * 100);
    window.has_no_answer(call);
    assert_eq!((page.take_done(), page.asked()), (vec![], vec!["key k".to_owned()]));

    window.screen.click(TEXT);
    window.answers(call).unwrap();
    assert!(!page.take_done().is_empty(), "{does:?}");
    assert!(page.asked().is_empty());
    assert_eq!(window.waits(call).last(), Some(&false));
    page.is_used_by_keys(false);
  }
}

#[test]
fn browser_agent_goes_on_in_the_field_into_which_it_has_led_the_focus_itself() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.screen.click("played-page");
  window.does((number, IMPORT), click(4)).unwrap();
  page.is_used_by_keys(true);
  let fill = that_move_the_focus()[1].clone();
  window.does((number, IMPORT), fill.clone()).unwrap();
  window.screen.scroll("played-page", 40.0);
  window.does((number, IMPORT), fill.clone()).unwrap();

  window.screen.key("a");
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), fill);
  window.is_told_that_it_waits_until(call, PersonHas::LeftThePage);
  window.screen.key("F6");
  window.answers(call).unwrap();
}

#[test]
fn browser_agent_does_not_act_where_a_page_has_led_you_into_a_field_while_its_cursor_glides() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.does((number, IMPORT), click(10)).unwrap();
  page.take_done();
  window.screen.click("played-page");
  window.screen.wait(REST);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(80));
  let glides = |page: &PlayedPage| page.hands().shown().cursor.get_untracked().unwrap().at == (800.0, 400.0);
  window.screen.until("it glides", |_| glides(&page));
  page.is_used_by_keys(true);
  window.is_told_that_it_waits_until(call, PersonHas::LeftThePage);
  assert_eq!(page.take_done(), []);
  window.screen.click(TEXT);
  window.answers(call).unwrap();
  assert_eq!(page.take_done(), [pressed(80)]);
}

#[test]
fn browser_page_has_the_focus_where_you_have_left_it_before_an_agent_went_on() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let goes_and_comes = |window: &mut Beside<'_>, does: Option<Does>, comes: &dyn Fn(&mut Screen<'_>)| {
    window.screen.click(TEXT);
    window.screen.settle();
    if let Some(does) = does {
      window.does((number, IMPORT), does).unwrap();
    }
    comes(&mut window.screen);
    window.screen.settle();
    has_the_keyboard(window, &page);
    page.take_what_became_of_the_focus()
  };
  let by_key: &dyn Fn(&mut Screen<'_>) = &|screen| screen.key("F6");
  window.screen.click("played-page");
  let nothing: [&str; 0] = [];
  assert_eq!(goes_and_comes(&mut window, None, by_key), nothing);
  assert_eq!(goes_and_comes(&mut window, Some(scroll()), by_key), nothing);
  assert_eq!(
    goes_and_comes(&mut window, Some(click(4)), by_key),
    ["remembered", "led back"]
  );
  assert_eq!(goes_and_comes(&mut window, None, by_key), nothing);
  let by_press: &dyn Fn(&mut Screen<'_>) = &|screen| screen.click("played-page");
  assert_eq!(goes_and_comes(&mut window, Some(click(4)), by_press), ["remembered"]);
}

#[test]
fn browser_agent_closes_no_page_in_which_you_write() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.screen.click("played-page");
  page.is_used_by_keys(true);
  window.screen.key("s");
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), Does::Close);
  window.is_told_that_it_waits_until(call, PersonHas::LeftThePage);
  window.screen.key("k");
  window.screen.wait(REST * 100);
  window.has_no_answer(call);
  assert_eq!(page.asked(), ["key s", "key k"]);
  window.screen.click(TEXT);
  assert_eq!(window.answers(call), Ok(Said::Closed));
}

#[test]
fn browser_agent_closes_no_page_whose_address_you_write() {
  type Closes<'t> = &'t dyn Fn(&mut Beside<'_>, &PlayedPage, u64) -> Option<u64>;
  let closes: [(&str, Closes<'_>); 2] = [
    ("the agent", &|window, _, number| {
      let call = window.asks(&who("Codex"), Some((number, IMPORT)), Does::Close);
      window.is_told_that_it_waits_until(call, PersonHas::LeftThePage);
      Some(call)
    }),
    ("the page by itself", &|_, page, _| {
      page.closes_by_itself();
      None
    }),
  ];
  for (name, closes) in closes {
    let stage = codex_works_with(IMPORT);
    let mut window = Beside::on(&stage);
    beside(&mut window.screen, OFFICE);
    window.screen.click(TEXT);
    window.screen.wait(REST);
    let (page, number) = window.shows(IMPORT, &who("Codex"));
    window.screen.click("browser-address");
    window.screen.write("harbour-off");
    let call = closes(&mut window, &page, number);
    window.screen.wait(REST * 100);
    window.screen.settle();
    window.screen.write("ice.example/berths");
    assert_eq!(
      window.screen.value("browser-address"),
      "harbour-office.example/berths",
      "{name}"
    );
    assert_eq!(
      (window.tabs(), window.screen.focus().as_deref()),
      (2, Some("browser-address"))
    );
    window.screen.click(TEXT);
    if let Some(call) = call {
      assert_eq!(window.answers(call), Ok(Said::Closed));
    }
    let of = window.screen.desk.pages.of(&window.chat());
    window.screen.until("it is closed", |screen| {
      screen.wait(REST);
      of.tabs().get_untracked().len() == 1
    });
    window.screen.key("b");
    assert_eq!(window.screen.value(TEXT), "b", "{name}");
  }
}

#[test]
fn browser_page_that_wants_to_close_stays_once_you_have_sent_it_elsewhere() {
  type Leads<'t> = &'t dyn Fn(&mut Screen<'_>);
  let ways: [(&str, Leads<'_>); 3] = [
    ("go http://localhost:8080/berths", &|screen| {
      screen.write("ths");
      screen.key("Enter");
    }),
    ("back", &|screen| screen.click("browser-back")),
    ("load again", &|screen| screen.click("browser-reload")),
  ];
  for (way, leads) in ways {
    let stage = codex_works_with(IMPORT);
    let mut window = Beside::on(&stage);
    beside(&mut window.screen, OFFICE);
    let office = stage.web().last();
    beside(&mut window.screen, IMPORT);
    let page = stage.web().last();
    page.can_go(true, false);
    window.screen.click("browser-address");
    window.screen.write("localhost:8080/ber");
    page.closes_by_itself();
    window.screen.wait(REST * 10);
    leads(&mut window.screen);
    let goes = way.starts_with("go");
    if !goes {
      // The button that they have pressed is one of the address.
      window.screen.click(TEXT);
    }
    for _ in 0..5 {
      window.screen.wait(REST);
      std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((page.asked(), window.tabs()), (vec![way.to_owned()], 2), "{way}");
    if goes {
      has_the_keyboard(&window, &page);
      window.screen.key("a");
      assert_eq!(page.asked(), ["key a"]);
      assert_eq!(window.screen.value("browser-address"), "localhost:8080/berths");
    }
    assert!(office.asked().is_empty());

    page.closes_by_itself();
    drop(page);
    window.screen.until("what is there now can close as well", |_| {
      stage.web().pages().len() == 1
    });
  }
}

#[test]
fn browser_agent_takes_back_what_it_asks_in_the_chat_once_something_else_has_to_be_done() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let alert = Asks::Says {
    text: "Session expired".into(),
  };
  let is_told = |window: &mut Beside<'_>, call: u64, has: Option<PersonHas>| {
    window.screen.until(&format!("the chat is told {has:?}"), |screen| {
      screen.wait(Duration::from_millis(100));
      let told = screen.stage.asked(|ask| match ask {
        Ask::PageWaits { call: own, until, .. } if *own == call => Some(*until),
        _ => None,
      });
      told.last() == Some(&has)
    });
  };
  let answered = Some(PersonHas::AnsweredThePage);
  let begins = |window: &mut Beside<'_>| {
    page.has_asked(alert.clone());
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
    is_told(window, call, answered);
    call
  };
  let has_no_question = |window: &mut Beside<'_>, call: u64| {
    window.screen.wait(REST * 100);
    window.has_no_answer(call);
    assert_eq!(
      (window.waits_until(call), window.waits(call).last()),
      (None, Some(&true))
    );
  };

  let call = begins(&mut window);
  page.is_pressed_by_the_person();
  window.screen.settle();
  assert_eq!(window.waits_until(call), answered, "a touch changes nothing about it");
  window.screen.click("browser-take-over");
  is_told(&mut window, call, None);
  window.screen.click("browser-asks-main");
  has_no_question(&mut window, call);
  window.screen.click("browser-take-over");
  window.answers(call).unwrap();

  let call = begins(&mut window);
  page.is_pressed_by_the_person();
  page.asks_no_more();
  is_told(&mut window, call, None);
  assert_eq!(window.answer(call), None, "they still use the page");
  window.answers(call).unwrap();

  let call = begins(&mut window);
  let page_of_both = Some((number, IMPORT));
  let other = window.asks(&who("Claude Code"), page_of_both, Does::Ask(WORDS.into()));
  is_told(&mut window, call, None);
  has_no_question(&mut window, call);
  stage.tells(&News::LeavePage(other));
  is_told(&mut window, call, answered);
  page.asks_no_more();
  window.answers(call).unwrap();

  window.screen.click("played-page");
  page.is_used_by_keys(true);
  window.screen.wait(REST);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(3));
  is_told(&mut window, call, Some(PersonHas::LeftThePage));
  window.screen.click("browser-take-over");
  is_told(&mut window, call, None);
  has_no_question(&mut window, call);
}

#[test]
fn browser_agent_that_waits_for_your_answer_to_a_page_says_so_wherever_you_are() {
  let stage = codex_works_with(IMPORT);
  let handle = Window::new();
  let mut screen = Screen::with(&stage, handle.handle());
  screen.open(CSV);
  let mut window = Beside::of(screen);
  let (page, number) = window.shows(IMPORT, &who("Codex"));
  window.screen.desk.side.put_away();
  window.screen.settle();
  assert!(!window.screen.is_there("browser-page"));
  let alert = Asks::Says {
    text: "Session expired".into(),
  };
  page.has_asked(alert.clone());
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
  window.waits_for_the_person(call);
  window.has_no_answer(call);
  assert_eq!(
    window.waits_until(call),
    None,
    "whoever answers at once is not asked twice"
  );
  assert!(!window.screen.is_there("browser-page"));
  let question = window.is_told_that_it_waits_until(call, PersonHas::AnsweredThePage);
  window.screen.click("title-bar-panes");
  window.screen.settle();
  assert!(window.screen.is_there("browser-page") && window.screen.shows("Session expired"));
  let texts = window.screen.texts();
  assert!(texts.contains(WAITS_FOR_ANSWER) && texts.contains(GOES_ON), "{texts}");
  assert!(
    texts.contains("Waiting") && texts.contains("for you in the browser"),
    "{texts}"
  );
  assert!(
    !window.screen.is_there("at-work"),
    "the step stands in its own place, as a question does"
  );
  window.screen.picture("browser-agent-waits-until-you-answer-the-page");

  closing::ask(&window.screen.desk);
  window.screen.settle();
  assert!(window.screen.shows("Codex is using a page in this window."));
  assert!(
    !window
      .screen
      .shows("A question waits until you open simpleharness again.")
  );
  window.screen.key("Esc");
  window.screen.settle();
  window.screen.click("browser-asks-main");
  window.answers(call).unwrap();
  stage.chat(CSV, |chat| _ = chat.add(What::Withdrawn { question }));
  window.screen.settle();
  assert!(!window.screen.shows(GOES_ON));

  window.screen.desk.places.go(Place::Chat(HEIC));
  window.screen.settle();
  page.has_asked(alert);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(3));
  window.is_told_that_it_waits_until(call, PersonHas::AnsweredThePage);
  assert_eq!(page.take_done(), []);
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
  presses_the_cross_of_the_page(&mut window.screen);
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

  presses_the_cross_of_the_page(&mut window.screen);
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
    ("the pane is closed", &|screen| screen.click("close-panes")),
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
  screen.desk.side.widen(520.0, true);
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
  let question = stage.chat(CSV, |chat| {
    let asked = AskedInPage {
      call,
      site: "http://localhost:8080".into(),
      words: GOES_ON.into(),
    };
    chat.asks(deepseek.clone(), Question::InPage(asked))
  });
  window.screen.settle();
  let texts = window.screen.texts();
  assert!(texts.contains("fares waits for you in the browser"), "{texts}");
  stage.chat(CSV, |chat| _ = chat.add(What::Withdrawn { question }));
  let user = || page.hands().shown().agent.get_untracked();
  let uses = |window: &Beside<'_>| window.screen.desk.pages.used().get_untracked().len();
  assert_eq!(uses(&window), 2);
  stage.chat(CSV, |chat| _ = chat.add(What::Ended(Ended::Done)));
  window.screen.settle();
  assert_eq!((user().as_deref(), uses(&window)), (Some("DeepSeek"), 1));
  assert!(window.screen.shows("is using this page"));
  stage.chat(CSV, |chat| {
    chat.said("And the parcels?");
    chat.begins(&scene::codex());
  });
  window.does((number, IMPORT), click(4)).unwrap();
  assert_eq!(uses(&window), 2);
  presses_the_cross_of_the_page(&mut window.screen);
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
