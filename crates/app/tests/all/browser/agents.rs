mod keyboard;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::ClipboardContent;
use lurq::core::ElementRef;
use serde_json::json;
use simpleharness::closing;
use simpleharness::known::OpenChat;
use simpleharness::place::{Pane, Place};
use simpleharness::web::agent::hands::{REST, Shared};
use simpleharness::web::rules::Whose;
use simpleharness::web::{Act, Leaves, Missing, NotDone, Page, Spot};
use simpleharness_link::approval::{Approval, Decision, FileChange, Need, Part};
use simpleharness_link::chat::{ChatId, Message, Now, Question, Reply, What};
use simpleharness_link::messages::{Ask, News, TakenOut, With};
use simpleharness_link::pages::{
  AllowedPage, Does, Happened, On, PageAnswer, PageNow, PersonHas, Refused, Said, Shot, WhyNot, Within,
};
use simpleharness_link::question::{AskedInPage, Who};
use simpleharness_link::turn::{Ended, ToolCall};
use simpleharness_ui::browser::{At, Question as Asks};
use simpleharness_ui::marks;
use simpleharness_ui::presses::DOUBLE;
use url::Url;

use super::{adds_a_page, presses_beside_the_controls_of, presses_the_cross_of_the_page, puts_the_pane_away};
use crate::support::conversation::{helper, who};
use crate::support::scene::{self, CSV, HEIC, csv_server_runs};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::web::PlayedPage;
use crate::support::window::Window;

const IMPORT: &str = "http://localhost:8080/import";
const OFFICE: &str = "https://harbour-office.example/sign-in";
const WORDS: &str = "Please sign in to the harbour office. Then I can look up your berths.";
const GOES_ON: &str = "Codex goes on once you have done that.";
const PATIENCE: Duration = Duration::from_secs(40);
const LONGER_THAN_A_GLIDE: Duration = Duration::from_millis(500);

fn url(address: &str) -> Url {
  Url::parse(address).unwrap()
}

fn click(number: u64) -> Does {
  Does::Click {
    on: On::Number(number),
    twice: false,
    within: None,
  }
}

fn look() -> Does {
  Does::Look { of: None }
}

fn pressed(number: u64) -> Act {
  let far = number as f32;
  Act::Press {
    spot: Spot {
      number,
      at: (10.0 * far, 5.0 * far),
      is_pressed_before: false,
    },
    twice: false,
  }
}

fn codex_works_with(address: &str) -> Stage {
  let mut chat = csv_server_runs();
  chat.said("Import harbour.csv yourself. Does the blank line still stop it?");
  chat.begins(&scene::codex());
  let code = format!("const shown = await browser.show(\"{address}\");\nshow(await shown.look());");
  chat.calls("b1", "browser", json!({ "code": code }));
  chat.ends_at(scene::now() - 3_000);
  Stage::with(scene::world_with(chat))
}

pub struct Beside<'s> {
  pub screen: Screen<'s>,
  last: u64,
}

impl<'s> Beside<'s> {
  fn on(stage: &'s Stage) -> Self {
    let mut screen = Screen::on(stage);
    screen.desk.side.widen(520.0, true);
    screen.open(CSV);
    screen.settle();
    Self::of(screen)
  }

  pub fn of(screen: Screen<'s>) -> Self {
    Self { screen, last: 100 }
  }

  pub fn chat(&self) -> OpenChat {
    self.screen.desk.known.shown().get_untracked()
  }

  pub fn tabs(&self) -> usize {
    self.screen.desk.pages.of(&self.chat()).tabs().get_untracked().len()
  }

  fn with_a_page_of_codex(stage: &'s Stage, address: &str) -> (Self, Arc<PlayedPage>, u64) {
    let mut own = Self::on(stage);
    let (page, number) = own.shows(address, &who("Codex"));
    (own, page, number)
  }

  #[track_caller]
  fn goes_by_tab_to(&mut self, id: &str) {
    let mut ways = Vec::new();
    while self.screen.focus().as_deref() != Some(id) {
      assert!(ways.len() < 200, "Tab does not come to `{id}`: {ways:?}");
      self.screen.key("Tab");
      ways.push(self.screen.focus());
    }
  }

  pub fn asks(&mut self, by: &Who, page: Option<(u64, &str)>, does: Does) -> u64 {
    self.asks_in(CSV, by, page, does)
  }

  fn asks_in(&mut self, chat: ChatId, by: &Who, page: Option<(u64, &str)>, does: Does) -> u64 {
    let turn = self
      .screen
      .stage
      .world(|world| world.chat(chat).and_then(|chat| chat.turn_of(by)));
    self.asks_in_turn(turn, chat, by, page, does)
  }

  fn asks_in_turn(&mut self, turn: Option<u64>, chat: ChatId, by: &Who, page: Option<(u64, &str)>, does: Does) -> u64 {
    self.last += 1;
    let page = page.map(|(number, address)| AllowedPage {
      number,
      site: url(address).origin().ascii_serialization(),
    });
    self.screen.stage.tells(&News::InPage {
      call: self.last,
      chat,
      who: by.clone(),
      turn,
      page,
      does,
    });
    self.last
  }

  pub fn answer(&self, call: u64) -> Option<PageAnswer> {
    let answers = self.screen.stage.asked(|ask| match ask {
      Ask::PageSays { call: own, answer } if *own == call => Some(answer.clone()),
      _ => None,
    });
    assert!(answers.len() < 2, "it is answered once: {answers:?}");
    answers.into_iter().next()
  }

  #[track_caller]
  pub fn answers(&mut self, call: u64) -> PageAnswer {
    self.screen.until_within(PATIENCE, "the call is answered", |screen| {
      // What glides and what waits a moment goes by this clock.
      screen.wait(Duration::from_millis(20));
      let is_it = |ask: &Ask| matches!(ask, Ask::PageSays { call: own, .. } if *own == call);
      screen.stage.asked(|ask| is_it(ask).then_some(())).len() == 1
    });
    self.answer(call).unwrap()
  }

  /// Whatever it could still do in between it has done by now.
  fn has_no_answer(&mut self, call: u64) {
    self.screen.settle();
    std::thread::sleep(Duration::from_millis(50));
    self.screen.settle();
    assert_eq!(self.answer(call), None);
  }

  pub fn waits(&self, call: u64) -> Vec<bool> {
    self.screen.stage.asked(|ask| match ask {
      Ask::PageWaits {
        call: own, for_person, ..
      } if *own == call => Some(*for_person),
      _ => None,
    })
  }

  pub fn waits_until(&self, call: u64) -> Option<PersonHas> {
    let waits = self.screen.stage.asked(|ask| match ask {
      Ask::PageWaits { call: own, until, .. } if *own == call => Some(*until),
      _ => None,
    });
    waits.last().copied().flatten()
  }

  #[track_caller]
  fn is_told_that_it_waits_until(&mut self, call: u64, has: PersonHas) -> u64 {
    self.screen.until("the chat is told", |screen| {
      screen.wait(Duration::from_millis(100));
      let is_it =
        |ask: &Ask| matches!(ask, Ask::PageWaits { call: own, until, .. } if *own == call && *until == Some(has));
      screen.stage.asked(|ask| is_it(ask).then_some(())).len() == 1
    });
    let asked = AskedInPage {
      call,
      site: "http://localhost:8080".into(),
      words: GOES_ON.into(),
    };
    let stage = self.screen.stage;
    let question = stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::InPage(asked)));
    self.screen.settle();
    question
  }

  #[track_caller]
  pub fn waits_for_the_person(&mut self, call: u64) {
    self.screen.until("it waits for the person", |screen| {
      let waits = screen.stage.asked(|ask| match ask {
        Ask::PageWaits {
          call: own, for_person, ..
        } if *own == call => Some(*for_person),
        _ => None,
      });
      waits.last() == Some(&true)
    });
  }

  #[track_caller]
  fn shows(&mut self, address: &str, by: &Who) -> (Arc<PlayedPage>, u64) {
    let call = self.asks(by, None, Does::Show(url(address)));
    let Ok(Said::Done(now)) = self.answers(call) else {
      panic!("{:?}", self.answer(call));
    };
    assert_eq!(now.address, url(address));
    self.screen.settle();
    (self.screen.stage.web().last(), now.number)
  }

  #[track_caller]
  fn does(&mut self, page: (u64, &str), does: Does) -> PageAnswer {
    let call = self.asks(&who("Codex"), Some(page), does);
    self.answers(call)
  }

  fn ends_the_turn(&mut self) {
    self.screen.stage.chat(CSV, |chat| chat.ends(Ended::Done));
    self.screen.settle();
  }

  fn asks_the_person(&mut self, page: (u64, &str), words: &str) -> (u64, u64) {
    let call = self.asks(&who("Codex"), Some(page), Does::Ask(words.to_owned()));
    self.waits_for_the_person(call);
    let question = self.screen.stage.chat(CSV, |chat| {
      let asked = AskedInPage {
        call,
        site: url(page.1).origin().ascii_serialization(),
        words: words.to_owned(),
      };
      chat.asks(who("Codex"), Question::InPage(asked))
    });
    self.screen.settle();
    (call, question)
  }
}

fn done(answer: PageAnswer) -> PageNow {
  match answer {
    Ok(Said::Done(now)) => now,
    other => panic!("{other:?}"),
  }
}

#[test]
fn browser_agent_opens_a_page_beside_the_chat_that_is_drawn_as_the_drawing_says() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.is_called("Ferry times");
  window.does((number, IMPORT), click(30)).unwrap();
  assert_eq!(page.take_done(), [pressed(30)]);
  window.screen.wait(LONGER_THAN_A_GLIDE);
  let screen = &mut window.screen;
  assert!(screen.shows("Codex") && screen.shows("is using this page"));
  assert!(screen.shows("You and agents"));
  assert!(screen.shows("localhost:8080/import 3 s"), "{}", screen.texts());
  assert_eq!(
    screen.focus().as_deref(),
    Some("message-text"),
    "nobody takes the focus"
  );
  screen.picture("browser-agent-at-work");
}

#[test]
fn browser_agent_pages_of_a_chat_share_their_sign_ins() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  assert!(matches!(page.whose, Whose::OfChat(_)));
  let (another, _) = window.shows("http://localhost:3000/", &helper("DeepSeek", "Codex", 1));
  assert_eq!(
    another.whose, page.whose,
    "a helper has the sign-ins of the chat as well"
  );
  super::beside(&mut window.screen, "http://localhost:5000/");
  assert_eq!(
    stage.web().last().whose,
    page.whose,
    "and so has a server that you open"
  );
}

#[test]
fn browser_agent_step_for_a_computer_script_opens_the_script_even_if_it_mentions_the_browser() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.resize(740, 900);
  window.screen.settle();
  window.shows(IMPORT, &who("Codex"));
  let code = r#"show("browser.show(")"#;
  stage.chat(CSV, |chat| {
    chat.gives("b1", "It is open.");
    chat.calls("c", "computer", json!({ "code": code }));
    chat.program("c", "Paint", simpleharness_link::tools::Became::Used);
  });
  window.screen.settle();
  window.screen.wait(Duration::from_millis(500));
  window.screen.awaits("Paint");
  window.screen.click("at-work");
  window.screen.settle();
  let script = window.screen.ids("step-").into_iter();
  let script = script.filter(|id| window.screen.text(id).contains("Paint")).last();
  let script = script.expect("it is in the list");
  // A second press so soon is not heard.
  window.screen.wait(Duration::from_secs(1));
  window.screen.click(&script);
  window.screen.settle();
  assert!(window.screen.shows("browser.show("), "{}", window.screen.texts());
  assert!(!window.screen.is_there("browser-page"));
}

#[test]
fn browser_agent_step_with_a_hidden_page_leads_to_no_page_beside_the_chat() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let leads = "localhost:8080/import 3 s";
  assert!(window.screen.shows(leads));
  stage.chat(CSV, |chat| {
    chat.gives("b1", "It is open.");
    let code = "await page.goto(\"http://localhost:3000/fares\");";
    chat.calls("b2", "browser", json!({ "code": code }));
  });
  window.screen.settle();
  // Until then the line still tells of the one before.
  window.screen.wait(Duration::from_millis(500));
  window.screen.settle();
  let texts = window.screen.texts();
  assert!(texts.contains("localhost:3000") && !texts.contains(leads), "{texts}");
}

#[test]
fn browser_agent_moves_its_cursor_there_before_it_presses() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let cursor = |page: &PlayedPage| {
    page
      .hands()
      .shown()
      .cursor
      .get_untracked()
      .map(|cursor| (cursor.does, cursor.at))
  };
  let first = window.asks(&who("Codex"), Some((number, IMPORT)), click(10));
  window.screen.until("it is there", |_| cursor(&page).is_some());
  assert_eq!(cursor(&page), Some((marks::Does::Moves, (100.0, 50.0))));
  assert_eq!(page.take_done(), []);
  window.answers(first).unwrap();
  assert_eq!(cursor(&page), Some((marks::Does::Presses(1), (100.0, 50.0))));
  assert_eq!(page.take_done(), [pressed(10)]);

  let next = window.asks(&who("Codex"), Some((number, IMPORT)), click(40));
  window.screen.until("it sets out", |_| {
    cursor(&page) == Some((marks::Does::Moves, (400.0, 200.0)))
  });
  window.screen.wait(Duration::from_millis(60));
  window.has_no_answer(next);
  assert_eq!(page.take_done(), [], "it glides still");
  window.answers(next).unwrap();
  assert_eq!(cursor(&page), Some((marks::Does::Presses(2), (400.0, 200.0))));

  let fills = Does::Fill {
    on: On::Number(12),
    text: "Ada".into(),
    within: None,
  };
  window.does((number, IMPORT), fills).unwrap();
  let writes = Act::Write {
    number: 12,
    text: "Ada".into(),
  };
  assert_eq!(page.take_done()[2..], [writes]);
  assert_eq!(cursor(&page).unwrap().0, marks::Does::Types);
  let scrolls = Does::Scroll {
    right: 0.0,
    down: 600.0,
  };
  window.does((number, IMPORT), scrolls).unwrap();
  assert_eq!(cursor(&page).unwrap().0, marks::Does::Scrolls);

  page.take_done();
  window.screen.reduce_motion();
  window.screen.settle();
  let at_once = window.asks(&who("Codex"), Some((number, IMPORT)), click(1));
  window.screen.until("it is pressed at once", |screen| {
    let is_it = |ask: &Ask| matches!(ask, Ask::PageSays { call, .. } if *call == at_once);
    !screen.stage.asked(|ask| is_it(ask).then_some(())).is_empty()
  });
}

#[test]
fn browser_agent_starts_anew_when_the_person_presses_while_the_cursor_glides() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.does((number, IMPORT), click(10)).unwrap();
  page.take_done();
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(80));
  let glides = |page: &PlayedPage| page.hands().shown().cursor.get_untracked().unwrap().does == marks::Does::Moves;
  window.screen.until("it glides", |_| glides(&page));
  window.screen.click("played-page");
  window.waits_for_the_person(call);
  window.screen.wait(LONGER_THAN_A_GLIDE);
  window.has_no_answer(call);
  assert_eq!(page.take_done(), []);
  assert!(window.screen.shows("waits while you use this page"));
  assert_eq!(page.hands().shown().at.get_untracked(), At::Waits);
  assert_eq!(
    page.hands().shown().cursor.get_untracked().unwrap().does,
    marks::Does::Waits
  );
  window.answers(call).unwrap();
  assert_eq!(page.take_done(), [pressed(80)], "it is pressed once");
  assert_eq!(window.waits(call), [true, false]);
  window.screen.settle();
  assert!(window.screen.shows("is using this page"));
}

#[test]
fn browser_agent_waits_for_every_touch_of_the_person_to_be_over() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.says("berths");
  type Touch = fn(&mut Screen<'_>);
  let touches: [Touch; 4] = [
    |screen| screen.click("played-page"),
    |screen| screen.key("a"),
    |screen| screen.scroll("played-page", 40.0),
    |screen| screen.click("browser-reload"),
  ];
  for (at, touch) in touches.into_iter().enumerate() {
    touch(&mut window.screen);
    let reads = page.reads_so_far();
    let calls = [look(), click(3)].map(|does| window.asks(&who("Codex"), Some((number, IMPORT)), does));
    window.waits_for_the_person(calls[0]);
    window.screen.wait(REST - Duration::from_millis(10));
    window.has_no_answer(calls[0]);
    window.has_no_answer(calls[1]);
    assert_eq!(
      (page.reads_so_far(), page.take_done()),
      (reads, Vec::new()),
      "touch {at}"
    );
    for call in calls {
      window.answers(call).unwrap();
    }
    assert_eq!(page.take_done().len(), 1);
  }
}

#[test]
fn browser_agent_throws_away_what_it_has_read_while_the_person_came_in() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.says("before");
  page.pauses(true);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
  window.screen.settle();
  std::thread::sleep(Duration::from_millis(50));
  page.is_pressed_by_the_person();
  page.says("after");
  page.pauses(false);
  window.waits_for_the_person(call);
  let Ok(Said::Text { text, .. }) = window.answers(call) else {
    panic!("{:?}", window.answer(call));
  };
  assert_eq!(text, "after");
}

#[test]
fn browser_agent_does_not_know_what_became_of_a_press_into_which_the_person_came() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.says("berths");
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(10));
  let is_pressing = |page: &PlayedPage| {
    let cursor = page.hands().shown().cursor.get_untracked();
    cursor.is_some_and(|cursor| matches!(cursor.does, marks::Does::Presses(_)))
  };
  page.pauses(true);
  window.screen.until("it presses", |screen| {
    screen.wait(Duration::from_millis(20));
    is_pressing(&page)
  });
  // The press is with the browser already, and is refused there.
  page.is_pressed_by_the_person();
  page.pauses(false);
  window.waits_for_the_person(call);
  assert_eq!(page.take_done(), []);
  window.answers(call).unwrap();
  assert_eq!(page.take_done(), [pressed(10)]);
}

#[test]
fn browser_agent_is_out_until_the_page_is_given_back() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.says("berths");
  window.screen.click("browser-take-over");
  window.screen.settle();
  assert!(window.screen.shows("is out of this page") && window.screen.shows("Give back"));
  assert_eq!(page.hands().shown().at.get_untracked(), At::Out);
  let calls = [look(), click(3), Does::Picture(Shot::InSight)]
    .map(|does| window.asks(&who("Codex"), Some((number, IMPORT)), does));
  calls.iter().for_each(|call| window.waits_for_the_person(*call));
  window.screen.wait(Duration::from_secs(600));
  calls.iter().for_each(|call| window.has_no_answer(*call));
  assert_eq!((page.reads_so_far(), page.take_done()), (0, Vec::new()));
  let says = window.screen.text("at-work");
  assert!(says.contains("Waiting for the page"), "{says}");
  assert!(!says.contains(" min"), "it does not count what you take: {says}");

  let listed = window.asks(&who("Codex"), None, Does::List);
  let Ok(Said::Pages(pages)) = window.answers(listed) else {
    panic!("{:?}", window.answer(listed));
  };
  page.is_called("Ferry times");
  let [only] = &*pages else { panic!("{pages:?}") };
  assert_eq!((only.number, &only.address, &*only.title), (number, &url(IMPORT), ""));

  window.screen.click("browser-take-over");
  for call in calls {
    window.answers(call).unwrap();
  }
  assert_eq!(page.take_done(), [pressed(3)]);
  window.screen.settle();
  assert!(window.screen.shows("is using this page"));

  window.screen.click("browser-take-over");
  for now in [Now::Waiting, Now::Working] {
    // With whatever happens in the chat this goes on.
    window.screen.stage.chat(CSV, |chat| {
      chat.listed.changed += 1000;
      scene::stands(chat, now, None);
    });
    window.screen.settle();
    assert!(window.screen.shows("is out of this page"), "the turn is the same");
  }
  window.ends_the_turn();
  assert!(!window.screen.is_there("browser-agent"));
  assert_eq!(
    page.hands().shown().at.get_untracked(),
    At::Works,
    "the next turn finds it free"
  );
}

#[test]
fn browser_agent_does_nothing_more_of_a_fill_that_is_taken_over_in_the_middle() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let fill = Does::Fill {
    on: On::Number(12),
    text: "Ada".into(),
    within: None,
  };
  page.pauses(true);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), fill);
  window.screen.until("it is about to press on the field", |screen| {
    screen.wait(Duration::from_millis(20));
    let cursor = page.hands().shown().cursor.get_untracked();
    cursor.is_some_and(|cursor| cursor.does == marks::Does::Types)
  });
  window.screen.click("browser-take-over");
  page.pauses(false);
  window.waits_for_the_person(call);
  window.has_no_answer(call);
  assert_eq!(page.take_done(), [], "not a letter");
  window.screen.click("browser-take-over");
  window.answers(call).unwrap();
  assert_eq!(page.take_done().len(), 2);
}

#[test]
fn browser_agent_asks_the_person_in_the_page() {
  for reply in ["browser-done", "browser-not-now"] {
    let stage = codex_works_with(OFFICE);
    let (mut window, first, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
    first.is_called("Ferry times");
    let (page, number) = window.shows(OFFICE, &who("Codex"));
    page.is_called("Harbour office");
    page.says("berths");
    let (call, question) = window.asks_the_person((number, OFFICE), WORDS);
    let screen = &mut window.screen;
    assert!(screen.is_there("browser-asks") && !screen.is_there("browser-agent"));
    assert!(screen.shows(
      "harbour-office.example. Codex sees this page once you are done. The sign-in is kept for \
       all such pages of this chat, until you delete the chat."
    ));
    assert!(screen.shows("Waiting") && screen.shows("for you in the browser"));
    assert!(screen.shows("Codex waits for you in the browser"), "{}", screen.texts());
    assert_eq!(screen.texts().matches(WORDS).count(), 2, "in the page and in the chat");
    assert_eq!(page.hands().shown().cursor.get_untracked(), None);
    screen.picture("browser-agent-asks-you");

    // A password that is typed meanwhile, at whatever site: nothing reads there.
    let read = window.asks(&who("Codex"), Some((number, OFFICE)), look());
    window.waits_for_the_person(read);
    window.screen.wait(Duration::from_secs(60));
    window.has_no_answer(read);
    assert_eq!(page.reads_so_far(), 0);

    window.screen.click(reply);
    let answer = |ask: &Ask| match ask {
      Ask::Answer { question, reply, .. } => Some((*question, reply.clone())),
      _ => None,
    };
    window
      .screen
      .until("it is answered", |screen| !screen.stage.asked(answer).is_empty());
    let is_done = reply == "browser-done";
    assert_eq!(stage.asked(answer), [(question, Reply::InPage { done: is_done })]);
    stage.tells(&News::LeavePage(call));
    window
      .screen
      .until("the question goes", |screen| !screen.is_there("browser-asks"));
    window.answers(read).unwrap();
    assert_eq!(window.answer(call), None, "nobody waits for that any more");
    window.screen.settle();
    assert_eq!(window.screen.focus().as_deref(), Some("message-text"));
  }
}

#[test]
fn browser_agent_lets_what_it_asks_be_copied() {
  let stage = codex_works_with(OFFICE);
  let (mut window, _, number) = Beside::with_a_page_of_codex(&stage, OFFICE);
  window.asks_the_person((number, OFFICE), WORDS);
  let screen = &mut window.screen;
  let copies = |screen: &mut Screen<'_>, from: (f32, f32), to: (f32, f32)| {
    screen.paste(ClipboardContent::text("nothing yet"));
    screen.drag(from, to);
    screen.key("Ctrl+C");
    screen.copied().expect("the clipboard has a text")
  };
  let below = screen.ids("step-").into_iter().find(|id| id.ends_with("-asks"));
  let below = below.expect("the words stand below the step");
  for id in [&*below, "browser-asks-words"] {
    let all = screen.bounds(id);
    let (from, end) = (
      (all.x + 1.0, all.y + 8.0),
      (all.x + all.width - 1.0, all.y + all.height - 1.0),
    );
    assert_eq!(copies(screen, from, end), WORDS, "{id}");
    let part = copies(screen, from, (all.x + 120.0, from.1));
    assert!(
      part.len() > 3 && part.len() < WORDS.len() && WORDS.starts_with(&part),
      "{id}: {part:?}"
    );
  }

  let reply = screen.ids("reply-").pop().expect("there is a reply above");
  let (above, words) = (screen.bounds(&reply), screen.bounds(&below));
  let end = (words.x + words.width - 1.0, words.y + words.height - 1.0);
  let copied = copies(screen, (above.x + 1.0, above.y + 10.0), end);
  assert!(
    copied.starts_with("The server is running") && copied.ends_with(WORDS),
    "{copied:?}"
  );

  screen.desk.side.put_away();
  screen.settle();
  assert!(!screen.is_there("browser-page"));
  screen.click(below.trim_end_matches("-asks"));
  screen.settle();
  assert!(screen.is_there("browser-page"));
}

#[test]
fn browser_agent_can_be_answered_with_the_keyboard_alone() {
  let stage = codex_works_with(OFFICE);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, OFFICE);
  for is_out in [true, false] {
    window.goes_by_tab_to("browser-take-over");
    window.screen.wait(DOUBLE);
    window.screen.key("Enter");
    assert_eq!(page.hands().is_taken_over(), is_out);
  }
  let (_, question) = window.asks_the_person((number, OFFICE), WORDS);
  window.goes_by_tab_to("browser-done");
  window.screen.key("Enter");
  let answer = |ask: &Ask| match ask {
    Ask::Answer { question, reply, .. } => Some((*question, reply.clone())),
    _ => None,
  };
  window
    .screen
    .until("it is answered", |screen| !screen.stage.asked(answer).is_empty());
  assert_eq!(stage.asked(answer), [(question, Reply::InPage { done: true })]);
}

#[test]
fn browser_agent_asks_at_the_site_where_the_page_is() {
  let stage = codex_works_with(OFFICE);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, OFFICE);
  page.goes_by_itself_to("https://login.example/?state=1");
  let call = window.asks(&who("Codex"), Some((number, OFFICE)), Does::Ask(WORDS.into()));
  let elsewhere = WhyNot::Elsewhere {
    address: url("https://login.example/?state=1"),
    by_way_of: Vec::new(),
    left: None,
  };
  assert_eq!(window.answers(call), Err(elsewhere));
  let (call, _) = window.asks_the_person((number, "https://login.example"), WORDS);
  page.goes_by_itself_to(OFFICE);
  window.has_no_answer(call);
}

#[test]
fn browser_agent_does_nothing_at_another_site_than_the_allowed_one() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let other = "http://localhost:9000/admin";
  for address in ["https://login.example/", other] {
    page.goes_by_itself_to(address);
  }
  page.is_called("Admin");
  let elsewhere = |by_way_of: &[&str]| WhyNot::Elsewhere {
    address: url(other),
    by_way_of: by_way_of.iter().map(|site| (*site).to_owned()).collect(),
    left: None,
  };
  assert_eq!(
    window.does((number, IMPORT), click(3)),
    Err(elsewhere(&["https://login.example"])),
    "over the web to another server of this computer"
  );
  assert_eq!(window.does((number, IMPORT), look()), Err(elsewhere(&[])));
  assert_eq!(page.take_done(), []);

  let now = done(window.does((number, other), click(3)));
  assert_eq!((&*now.title, &*now.by_way_of), ("Admin", &[][..]));
  window.screen.click("played-page");
  page.is_led_by_the_person_to("https://far.example/");
  page.is_led_by_the_person_to(IMPORT);
  let is_at_the_import = |by_way_of: &[&str]| WhyNot::Elsewhere {
    address: url(IMPORT),
    by_way_of: by_way_of.iter().map(|site| (*site).to_owned()).collect(),
    left: None,
  };
  assert_eq!(
    window.does((number, other), look()),
    Err(is_at_the_import(&[])),
    "a link that they have pressed"
  );

  page.goes_by_itself_to(other);
  window.does((number, other), look()).unwrap();
  window.screen.click("played-page");
  page.goes_by_itself_to("https://far.example/");
  page.goes_by_itself_to(IMPORT);
  assert_eq!(
    window.does((number, other), look()),
    Err(is_at_the_import(&["https://far.example"])),
    "a press that leads nowhere"
  );

  let gone = window.asks(&who("Codex"), Some((number, IMPORT)), click(4));
  page.finds_nothing(Some(NotDone::Never("a secret of the other page".into())));
  page.goes_by_itself_to(other);
  let answer = window.answers(gone);
  assert!(!format!("{answer:?}").contains("secret"), "{answer:?}");
}

#[test]
fn browser_agent_is_told_of_the_way_also_if_the_person_has_touched_the_page_since() {
  const OTHER: &str = "http://localhost:9000/admin";
  let goes_over_a_site_of_the_web = |page: &PlayedPage| {
    for address in ["https://login.example/", OTHER] {
      page.goes_by_itself_to(address);
    }
  };
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  goes_over_a_site_of_the_web(&page);
  window.screen.scroll("played-page", 40.0);
  let elsewhere = WhyNot::Elsewhere {
    address: url(OTHER),
    by_way_of: vec!["https://login.example".into()],
    left: None,
  };
  assert_eq!(window.does((number, IMPORT), look()), Err(elsewhere.clone()));

  // It goes to the first one while the person has it, and on from there only later.
  page.goes_by_itself_to(IMPORT);
  window.does((number, IMPORT), look()).unwrap();
  window.screen.scroll("played-page", 40.0);
  page.goes_by_itself_to("https://login.example/");
  window.screen.wait(REST);
  window
    .screen
    .until("the person has let go of it", |_| !page.hands().is_in_hand());
  page.goes_by_itself_to(OTHER);
  assert_eq!(window.does((number, IMPORT), look()), Err(elsewhere));

  page.goes_by_itself_to(IMPORT);
  window.does((number, IMPORT), look()).unwrap();
  goes_over_a_site_of_the_web(&page);
  window.screen.click("played-page");
  let listed = window.asks(&who("Codex"), None, Does::List);
  let Ok(Said::Pages(pages)) = window.answers(listed) else {
    panic!("{:?}", window.answer(listed));
  };
  assert!(page.hands().is_in_hand());
  assert_eq!(pages[0].by_way_of, ["https://login.example"]);
}

#[test]
fn browser_agent_is_told_what_was_refused_also_if_the_person_came_into_the_page_since() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  let asks = |page: &PlayedPage, words: &str| page.hands().refuses(Refused::Dialog(words.into()));
  let said = |words: &str| Happened {
    site: "http://localhost:8080".into(),
    what: Refused::Dialog(words.into()),
  };
  stage.web().new_pages_stir(true);
  let shows = window.asks(&who("Codex"), None, Does::Show(url(IMPORT)));
  window.screen.until("it is opened", |screen| {
    let pages = screen.stage.web().pages();
    pages.first().is_some_and(|page| page.hands().is_acting())
  });
  let page = stage.web().last();
  asks(&page, "Welcome!");
  page.stirs(false);
  let now = done(window.answers(shows));
  assert_eq!(now.happened, [said("Welcome!")]);

  page.stirs(true);
  let call = window.asks(&who("Codex"), Some((now.number, IMPORT)), click(3));
  window.screen.until("it is pressed", |screen| {
    screen.wait(Duration::from_millis(20));
    !page.take_done().is_empty()
  });
  asks(&page, "Import 128 rows?");
  window.screen.scroll("played-page", 40.0);
  page.stirs(false);
  assert_eq!(done(window.answers(call)).happened, [said("Import 128 rows?")]);

  // Of one that was given up nobody hears, and the next one does not tell of it.
  page.stirs(true);
  let call = window.asks(&who("Codex"), Some((now.number, IMPORT)), click(4));
  window.screen.until("it is pressed as well", |screen| {
    screen.wait(Duration::from_millis(20));
    !page.take_done().is_empty()
  });
  asks(&page, "Delete them?");
  stage.tells(&News::LeavePage(call));
  window.screen.until("it is given up", |_| !page.hands().is_acting());
  page.stirs(false);
  assert_eq!(done(window.does((now.number, IMPORT), click(5))).happened, []);
}

#[test]
fn browser_agent_says_why_nothing_was_done() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let failed = |answer: PageAnswer| match answer {
    Err(WhyNot::Failed(why)) => why,
    other => panic!("{other:?}"),
  };
  page.finds_nothing(Some(NotDone::NotYet("It is covered.".into())));
  let began = stage.clock.passed();
  assert_eq!(failed(window.does((number, IMPORT), click(3))), "It is covered.");
  assert!(
    stage.clock.passed() - began >= Duration::from_secs(5),
    "it was tried for a while"
  );
  page.finds_nothing(None);
  page.is_missing(Missing::NoAnswer);
  let why = failed(window.does((number, IMPORT), look()));
  assert!(why.starts_with("http://localhost:8080 does not answer"), "{why}");
  page.has_come();
  for (does, within) in [
    (
      Does::WaitForText {
        text: "Saved".into(),
        is_there: true,
        within: 2_000,
      },
      2,
    ),
    (
      Does::WaitForAddress {
        other_than: Some(url(IMPORT)),
        within: 3_000,
      },
      3,
    ),
  ] {
    let began = stage.clock.passed();
    assert_eq!(window.does((number, IMPORT), does), Err(WhyNot::TooLate));
    let passed = stage.clock.passed() - began;
    let within = Duration::from_secs(within);
    assert!(
      (within..within + Duration::from_secs(1)).contains(&passed),
      "{passed:?}"
    );
  }
  let waits = window.asks(
    &who("Codex"),
    Some((number, IMPORT)),
    Does::WaitForText {
      text: "Saved".into(),
      is_there: true,
      within: 2_000,
    },
  );
  window.screen.click("browser-take-over");
  window.screen.wait(Duration::from_secs(1));
  window.waits_for_the_person(waits);
  window.screen.wait(Duration::from_secs(100));
  window.has_no_answer(waits);
  page.says("Saved");
  window.screen.click("browser-take-over");
  done(window.answers(waits));

  assert_eq!(window.does((number + 1000, IMPORT), look()), Err(WhyNot::Closed));
}

#[test]
fn browser_agent_tries_for_as_long_as_the_script_wants() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let all = |within: u64| {
    let within = Some(Within::new(within));
    let on = || On::Number(3);
    [
      Does::Click {
        on: on(),
        twice: false,
        within,
      },
      Does::Fill {
        on: on(),
        text: "Ada".into(),
        within,
      },
      Does::Press {
        on: Some(on()),
        keys: "Enter".into(),
        within,
      },
      Does::Choose {
        on: on(),
        choice: "Blue".into(),
        within,
      },
    ]
  };
  let covered = || Some(NotDone::NotYet("It is covered.".into()));
  let is_covered = Err(WhyNot::Failed("It is covered.".into()));
  page.finds_nothing(covered());
  for within in [1_000, 15_000] {
    for does in all(within) {
      let began = stage.clock.passed();
      assert_eq!(window.does((number, IMPORT), does.clone()), is_covered);
      let passed = stage.clock.passed() - began;
      let within = Duration::from_millis(within);
      assert!(
        (within..within + Duration::from_secs(1)).contains(&passed),
        "{does:?}: {passed:?}"
      );
    }
  }

  for does in all(15_000) {
    page.finds_nothing(covered());
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), does.clone());
    window.screen.wait(Duration::from_secs(10));
    window.has_no_answer(call);
    window.screen.click("browser-take-over");
    window.screen.wait(Duration::from_secs(1));
    window.waits_for_the_person(call);
    window.screen.wait(Duration::from_secs(100));
    window.has_no_answer(call);
    window.screen.click("browser-take-over");
    window.screen.wait(Duration::from_secs(1));
    window.has_no_answer(call);
    page.finds_nothing(None);
    done(window.answers(call));
  }
}

#[test]
fn browser_agent_has_only_the_time_that_is_left_after_a_change_of_the_site() {
  const OTHER: &str = "http://localhost:9000/admin";
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let left_of = |answer: PageAnswer| match answer {
    Err(WhyNot::Elsewhere { left, .. }) => u64::from(left.unwrap()),
    other => panic!("{other:?}"),
  };
  let within = |left: u64| Does::Click {
    on: On::Number(3),
    twice: false,
    within: Some(Within { left, runs: true }),
  };
  let covered = || Some(NotDone::NotYet("It is covered.".into()));
  page.finds_nothing(covered());
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(3));
  window.has_no_answer(call);
  window.screen.wait(Duration::from_secs(1));
  window.has_no_answer(call);
  window.screen.click("browser-take-over");
  window.screen.wait(Duration::from_secs(1));
  window.waits_for_the_person(call);
  window.screen.wait(Duration::from_secs(100));
  window.screen.click("browser-take-over");
  window.screen.wait(Duration::from_secs(1));
  window.has_no_answer(call);
  page.goes_by_itself_to(OTHER);
  let left = left_of(window.answers(call));
  assert!((1..=3_500).contains(&left), "{left}");

  let began = stage.clock.passed();
  let is_covered = Err(WhyNot::Failed("It is covered.".into()));
  assert_eq!(window.does((number, OTHER), within(left)), is_covered);
  let passed = stage.clock.passed() - began;
  assert!(passed < Duration::from_millis(left + 1_000), "{passed:?}");

  let call = window.asks(&who("Codex"), Some((number, OTHER)), within(2_000));
  window.has_no_answer(call);
  window.screen.wait(Duration::from_secs(1));
  page.finds_nothing(None);
  done(window.answers(call));
  assert_eq!(page.take_done(), [pressed(3)]);

  let waits = Does::WaitForText {
    text: "Saved".into(),
    is_there: true,
    within: 5_000,
  };
  let call = window.asks(&who("Codex"), Some((number, OTHER)), waits);
  window.has_no_answer(call);
  window.screen.wait(Duration::from_secs(4));
  page.goes_by_itself_to(IMPORT);
  let left = left_of(window.answers(call));
  assert!((1..=1_000).contains(&left), "{left}");
}

#[test]
fn browser_agent_does_nothing_that_came_too_late_behind_another_agent() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let runs = Does::Click {
    on: On::Number(3),
    twice: false,
    within: Some(Within {
      left: 2_000,
      runs: true,
    }),
  };
  let covered = "It is covered.";
  for (does, why) in [(click(3), WhyNot::Failed(covered.into())), (runs, WhyNot::TooLate)] {
    let has_failed_before = why != WhyNot::TooLate;
    let begins = |window: &mut Beside<'_>| {
      let call = window.asks(&who("Codex"), Some((number, IMPORT)), does.clone());
      window.has_no_answer(call);
      call
    };
    let mut late = None;
    if has_failed_before {
      page.finds_nothing(Some(NotDone::NotYet(covered.into())));
      late = Some(begins(&mut window));
      page.finds_nothing(None);
    }
    page.pauses(true);
    let other = window.asks(
      &helper("Codex", "Codex", 1),
      Some((number, IMPORT)),
      Does::Press {
        on: None,
        keys: "a".into(),
        within: None,
      },
    );
    window.has_no_answer(other);
    let late = late.unwrap_or_else(|| begins(&mut window));
    window.screen.wait(Duration::from_secs(6));
    window.has_no_answer(late);
    page.pauses(false);
    done(window.answers(other));
    assert_eq!(window.answers(late), Err(why));
    let key = Act::Key {
      on: None,
      keys: "a".into(),
    };
    assert_eq!(page.take_done(), [key]);
  }
}

#[test]
fn browser_agent_gives_up_what_nobody_waits_for() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.does((number, IMPORT), click(10)).unwrap();
  page.take_done();
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(80));
  let glides = |page: &PlayedPage| page.hands().shown().cursor.get_untracked().unwrap().does == marks::Does::Moves;
  window.screen.until("it glides", |_| glides(&page));
  stage.tells(&News::LeavePage(call));
  window.screen.settle();
  std::thread::sleep(Duration::from_millis(50));
  window.screen.wait(Duration::from_secs(2));
  window.has_no_answer(call);
  assert_eq!(page.take_done(), []);

  stage.web().last();
  let opens = window.asks(&who("Codex"), None, Does::Show(url("http://localhost:3000/")));
  stage.tells(&News::LeavePage(opens));
  window.screen.settle();
  window.screen.until("what was given up is gone", |screen| {
    screen.wait(Duration::from_millis(20));
    screen.stage.web().pages().len() <= 2
  });
}

#[test]
fn browser_agent_opens_no_page_where_none_can_be_shown() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  stage.web().is_removed(true);
  let calls = [Does::Show(url(IMPORT)), Does::List].map(|does| window.asks(&who("Codex"), None, does));
  for call in calls {
    assert_eq!(window.answers(call), Err(WhyNot::NoPages));
  }
  stage.web().is_removed(false);
  stage.web().cannot_start(true);
  let call = window.asks(&who("Codex"), None, Does::Show(url(IMPORT)));
  assert!(matches!(window.answers(call), Err(WhyNot::Failed(_))));
  assert_eq!(stage.web().pages().len(), 0);
  assert!(!window.screen.is_there("browser-page"));
}

#[test]
fn browser_agent_is_offered_no_page_where_none_lets_it_in() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  stage.web().keeps_agents_out();
  let calls = [Does::Show(url(IMPORT)), Does::List].map(|does| window.asks(&who("Codex"), None, does));
  for call in calls {
    assert_eq!(window.answers(call), Err(WhyNot::NoPages));
  }
  window.screen.click("open-browser");
  window.screen.settle();
  super::types(&mut window.screen, "harbour-office.example/berths");
  assert!(window.screen.is_there("browser-page"));
  assert!(!window.screen.is_there("browser-who") && !window.screen.shows("Only you"));
}

#[test]
fn browser_agent_is_not_told_of_a_page_that_is_only_yours() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.click("open-browser");
  window.screen.settle();
  super::types(&mut window.screen, "harbour-office.example/berths");
  let page = stage.web().last();
  assert_eq!(page.whose, Whose::Yours);
  assert!(window.screen.shows("Only you"));
  let list = |window: &mut Beside<'_>| {
    let call = window.asks(&who("Codex"), None, Does::List);
    match window.answers(call) {
      Ok(Said::Pages(pages)) => pages,
      other => panic!("{other:?}"),
    }
  };
  assert_eq!(list(&mut window), []);

  window.screen.click("browser-who");
  window.screen.click("browser-you-and-agents");
  window.screen.settle();
  assert!(window.screen.shows("You and agents"));
  let [listed] = &*list(&mut window) else { panic!() };
  let number = listed.number;
  assert!(listed.let_in);
  assert_eq!(listed.address, url("https://harbour-office.example/berths"));
  let at = "https://harbour-office.example/berths";
  assert_eq!(window.does((number, at), Does::Close), Err(WhyNot::OnlyTheyClose));
  let now = done(window.does((number, at), click(3)));
  assert!(now.let_in);

  page.goes_by_itself_to("https://harbour-office.example/berths?month=1");
  assert!(page.hands().is_shared());
  let call = window.asks(&who("Codex"), Some((number, at)), look());
  window.answers(call).unwrap();
  // Between the person's Enter in the address and the first word of the browser.
  page.is_on_its_way_to("https://pay.example/");
  assert_eq!(list(&mut window), []);
  assert_eq!(
    window.does((number, at), Does::Ask("Is it that one?".into())),
    Err(WhyNot::OnlyTheirs)
  );
  page.goes_by_itself_to("https://pay.example/");
  window.screen.settle();
  assert!(window.screen.shows("Only you") && !window.screen.is_there("browser-agent"));
  assert_eq!(window.does((number, at), look()), Err(WhyNot::OnlyTheirs));
  assert_eq!(list(&mut window), []);
}

#[test]
fn browser_agent_leaves_a_page_only_for_its_own_site_and_when_nobody_uses_it() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let goes_to = |address: &str| Does::GoTo {
    address: address.into(),
    within: None,
  };
  for (address, whole) in [
    ("/fares?day=1", "http://localhost:8080/fares?day=1"),
    ("#rows", "http://localhost:8080/import#rows"),
    ("http://localhost:8080", "http://localhost:8080/"),
  ] {
    done(window.does((number, IMPORT), goes_to(address)));
    assert_eq!(page.take_done(), [Act::Leave(Leaves::To(url(whole)))]);
  }
  for other in ["http://localhost:9000/", "https://localhost:8080/", "//far.example/"] {
    let answer = window.does((number, IMPORT), goes_to(other));
    assert!(
      matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("`browser.show`")),
      "{other}: {answer:?}"
    );
  }
  assert_eq!(page.take_done(), []);

  for (does, leaves) in [
    (Does::GoBack { within: None }, Leaves::Back),
    (Does::GoForward { within: None }, Leaves::Forward),
  ] {
    page.is_pressed_by_the_person();
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), does);
    window.waits_for_the_person(call);
    assert_eq!(page.take_done(), []);
    window.screen.wait(REST);
    done(window.answers(call));
    assert_eq!(page.take_done(), [Act::Leave(leaves)]);
  }

  page.is_missing(Missing::NoAnswer);
  done(window.does((number, IMPORT), Does::GoBack { within: None }));
  assert_eq!(page.take_done(), [Act::Leave(Leaves::Back)]);
  page.is_missing(Missing::NoBrowser);
  let answer = window.does((number, IMPORT), Does::GoBack { within: None });
  assert!(matches!(answer, Err(WhyNot::Failed(_))), "{answer:?}");
  assert_eq!(page.take_done(), []);
}

#[test]
fn browser_agent_waits_for_a_page_that_takes_long_to_come() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let goes = Does::GoTo {
    address: "/fares".into(),
    within: Some(Within::new(3_000)),
  };
  page.is_loading(true);
  let began = stage.clock.passed();
  let answer = window.does((number, IMPORT), goes.clone());
  assert!(
    matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("has not come yet")),
    "{answer:?}"
  );
  assert!(stage.clock.passed() - began >= Duration::from_secs(3));
  assert_eq!(page.take_done().len(), 1, "it is not sent there a second time");

  // Its time goes on also while the page has not come to rest once.
  page.stirs(true);
  let began = stage.clock.passed();
  let answer = window.does((number, IMPORT), goes.clone());
  assert!(
    matches!(&answer, Err(WhyNot::Failed(why)) if why.contains("has not come yet")),
    "{answer:?}"
  );
  let passed = stage.clock.passed() - began;
  assert!(
    (Duration::from_secs(3)..Duration::from_secs(5)).contains(&passed),
    "{passed:?}"
  );
  page.stirs(false);
  page.take_done();

  let call = window.asks(&who("Codex"), Some((number, IMPORT)), goes);
  window.screen.until("it is sent there", |screen| {
    screen.wait(Duration::from_millis(20));
    page.take_done().len() == 1
  });
  window.has_no_answer(call);
  page.goes_by_itself_to("http://localhost:8080/fares");
  page.is_loading(false);
  assert_eq!(done(window.answers(call)).address, url("http://localhost:8080/fares"));
}

#[test]
fn browser_agent_leads_no_page_of_yours_away_by_what_comes_after_the_call() {
  let own = "http://localhost:8080";
  for ends in ["takes over", "keeps it", "is given up"] {
    let stage = codex_works_with(IMPORT);
    let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
    page.hands().shares(Shared::OnlyAt(own.into()));
    page.is_loading(true);
    let goes = Does::GoTo {
      address: "/sign-in".into(),
      within: None,
    };
    let call = window.asks(&who("Codex"), Some((number, IMPORT)), goes);
    window.screen.until("it is sent there", |screen| {
      screen.wait(Duration::from_millis(20));
      !page.take_done().is_empty()
    });
    match ends {
      "takes over" => page.hands().takes_over(true),
      "keeps it" => page.hands().shares(Shared::Not),
      _ => {
        stage.tells(&News::LeavePage(call));
        window.screen.until("it is given up", |_| !page.hands().is_acting());
      }
    }
    page.goes_by_itself_to("http://localhost:8080/sign-in/2");
    page.goes_by_itself_to(OFFICE);
    let at = page.address().get_untracked();
    assert_eq!(at, "http://localhost:8080/sign-in/2", "{ends}");
    assert_eq!(page.hands().is_shared(), ends != "keeps it", "{ends}");
    // Now it is the person who goes there.
    page.goes_by_itself_to(OFFICE);
    assert_eq!(page.address().get_untracked(), OFFICE, "{ends}");
    assert!(!page.hands().is_shared(), "{ends}");
  }
}

#[test]
fn browser_agent_is_put_out_by_the_switch_in_the_middle_of_an_act() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  page.pauses(true);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), click(3));
  window.screen.settle();
  window.screen.click("browser-who");
  window.screen.click("browser-only-you");
  assert_eq!(window.answers(call), Err(WhyNot::OnlyTheirs));
  page.pauses(false);
  std::thread::sleep(Duration::from_millis(50));
  window.screen.settle();
  assert_eq!(page.take_done(), []);
  assert!(!window.screen.is_there("browser-agent"));

  window.screen.click("browser-who");
  window.screen.click("browser-you-and-agents");
  window.does((number, IMPORT), click(3)).unwrap();
  assert_eq!(window.does((number, IMPORT), Does::Close), Ok(Said::Closed));
  window.screen.settle();
  assert_eq!(stage.web().pages().len(), 1, "only this test holds it");
  assert!(!window.screen.is_there("browser-page"));
}

#[test]
fn browser_agent_opens_pages_without_taking_yours_from_you() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.click("open-browser");
  super::types(&mut window.screen, "harbour-office.example");
  window.screen.click("played-page");
  window.screen.key("a");
  let focus = window.screen.focus();
  window.screen.wait(REST);
  let (page, _) = window.shows(IMPORT, &who("Codex"));
  page.is_called("Ferry times");
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "harbour-office.example");
  assert_eq!(window.screen.focus(), focus);
  let tabs = window.screen.ids("tab-page-");
  assert_eq!(tabs.len(), 2);
  assert_eq!(tabs.iter().filter(|tab| dot(&mut window, tab).is_some()).count(), 1);
  window.screen.click("message-text");
  window.screen.wait(REST);
  window.screen.desk.side.open(Pane::Changes { file: None });
  window.shows("http://localhost:3000/", &who("Codex"));
  assert_eq!(window.screen.value("browser-address"), "localhost:3000");
}

#[test]
fn browser_agent_that_asks_comes_to_the_front_once_nobody_is_busy_in_another_page() {
  let stage = codex_works_with(OFFICE);
  let (mut window, _, number) = Beside::with_a_page_of_codex(&stage, OFFICE);
  window.shows(IMPORT, &who("Codex"));
  assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
  window.screen.click("played-page");
  window.asks_the_person((number, OFFICE), WORDS);
  window.screen.wait(REST * 2);
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
  window.screen.click("message-text");
  window.screen.until("the one that asks is in front", |screen| {
    screen.wait(Duration::from_millis(100));
    screen.is_there("browser-asks")
  });
  assert_eq!(window.screen.value("browser-address"), "harbour-office.example/sign-in");
}

#[test]
fn browser_agent_works_on_in_a_page_that_nobody_looks_at() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  puts_the_pane_away(&mut window.screen);
  assert!(!window.screen.is_there("browser-page"), "nothing is asked");
  assert!(page.hands().shown().agent.get_untracked().is_some());
  window.does((number, IMPORT), click(3)).unwrap();
  assert_eq!(page.take_done().len(), 1);

  window.screen.desk.places.go(Place::Chat(HEIC));
  window.screen.settle();
  window.does((number, IMPORT), click(4)).unwrap();
  let (other, _) = window.shows("http://localhost:3000/", &who("Codex"));
  assert!(
    !window.screen.is_there("browser-page"),
    "nothing opens beside another chat"
  );
  window.screen.open(CSV);
  window.screen.settle();
  assert!(!window.screen.is_there("browser-page"), "it stays put away");
  assert_eq!(dot(&mut window, "title-bar-panes").as_deref(), Some("New"));
  window.screen.click("title-bar-panes");
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "localhost:3000");
  drop(other);
}

#[test]
fn browser_agent_does_not_lay_a_page_over_the_chat_in_a_narrow_window() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.resize(740, 900);
  window.screen.settle();
  window.shows(IMPORT, &who("Codex"));
  assert!(!window.screen.is_there("browser-page"));
  assert_eq!(dot(&mut window, "title-bar-panes").as_deref(), Some("New"));
  window.screen.picture("browser-page-waits-behind");
  window.screen.click("title-bar-panes");
  window.screen.settle();
  assert_eq!(window.screen.ids("tab-page-").len(), 1, "its tab waits behind");
  assert_eq!(dot(&mut window, "title-bar-panes"), None);
  window.screen.desk.side.put_away();
  window.screen.settle();
  assert!(
    window.screen.shows("localhost:8080/import"),
    "{}",
    window.screen.texts()
  );
  assert!(window.screen.text("at-work").contains("localhost:8080/import"));
  window.screen.click("at-work");
  window.screen.settle();
  assert!(window.screen.is_there("browser-page"));

  window.screen.resize(1180, 760);
  window.screen.settle();
  let page = stage.web().last();
  page.is_called("Harbour and Skerry Island");
  page.is_pressed_by_the_person();
  window.screen.settle();
  window.screen.picture("browser-narrow-agent-waits");
}

fn wants_to_edit(window: &mut Beside<'_>, call: &str) -> u64 {
  let text = |text: &str| Some(Part::Whole(text.to_owned()));
  let approval = Approval {
    call: ToolCall {
      id: call.to_owned(),
      tool: "edit_file".to_owned(),
      arguments: json!({ "path": "src/a.rs" }),
    },
    needs: vec![Need::Change {
      path: "src/a.rs".to_owned(),
      outside: false,
      special: None,
    }],
    changes: vec![FileChange {
      path: "src/a.rs".to_owned(),
      before: text("a"),
      after: text("b"),
    }],
    offers: Vec::new(),
  };
  let asks = Question::Approval(approval);
  let question = window.screen.stage.chat(CSV, |chat| chat.asks(who("Codex"), asks));
  window.screen.awaits_id("approval");
  window.screen.settle();
  question
}

fn allows(window: &mut Beside<'_>, question: u64) {
  let allow = Reply::Decision(Decision::Allow { offer: None });
  window.screen.stage.chat(CSV, |chat| chat.answered(question, allow));
  window.screen.settle();
}

fn dot(window: &mut Beside<'_>, id: &str) -> Option<String> {
  window.screen.dot(id)
}

#[test]
fn browser_agent_page_comes_to_the_front_once_nobody_has_to_decide() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  let question = wants_to_edit(&mut window, "e1");
  assert!(window.screen.is_there("close-proposed"));
  window.shows(IMPORT, &who("Codex"));
  assert!(window.screen.desk.side.shows(&Pane::Proposed { question }));
  let page = window.screen.ids("tab-page-").remove(0);
  assert_eq!(dot(&mut window, &page).as_deref(), Some("New"));
  allows(&mut window, question);
  assert!(window.screen.is_there("browser-page") && !window.screen.is_there("proposed-file-0"));
  assert_eq!(dot(&mut window, &page), None);

  let question = wants_to_edit(&mut window, "e2");
  assert!(window.screen.is_there("browser-page"), "a change comes once in a turn");
  assert_eq!(dot(&mut window, "tab-proposed").as_deref(), Some("Needs you"));
  window.screen.click("approval-link-0");
  window.screen.settle();
  assert!(window.screen.desk.side.shows(&Pane::Proposed { question }));
  assert_eq!(dot(&mut window, "tab-proposed"), None);

  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  let question = wants_to_edit(&mut window, "e1");
  allows(&mut window, question);
  assert!(window.screen.is_there("close-proposed"));
  window.shows(IMPORT, &who("Codex"));
  assert!(window.screen.is_there("browser-page"), "nobody has to decide about it");

  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.desk.side.bring_back();
  super::waits_for_approval(&stage, &mut window.screen);
  window.shows(IMPORT, &who("Codex"));
  let opened = window.screen.desk.side.opened().get_untracked();
  assert!(opened.is_open && opened.shown().is_none(), "it stays empty");
  assert!(!window.screen.is_there("browser-page"));
  let page = window.screen.ids("tab-page-").remove(0);
  assert_eq!(dot(&mut window, &page).as_deref(), Some("New"));
  let question = window.chat().asked.with_untracked(|asked| asked[0].number);
  allows(&mut window, question);
  assert!(window.screen.is_there("browser-page"));
  assert_eq!(dot(&mut window, &page), None);
}

#[test]
fn browser_agent_page_that_goes_with_the_empty_pane_allows_nothing_by_a_key_at_its_tab() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.desk.side.bring_back();
  super::waits_for_approval(&stage, &mut window.screen);
  let (page, _) = window.shows(IMPORT, &who("Codex"));
  let is_at_its_tab = |window: &Beside<'_>| window.screen.focus().is_some_and(|at| at.starts_with("tab-page-"));
  for _ in 0..60 {
    if !is_at_its_tab(&window) {
      window.screen.key("Tab");
    }
  }
  assert!(is_at_its_tab(&window), "{:?}", window.screen.focus());
  window.screen.wait(Duration::from_secs(1));
  window.screen.hold_key("Control");
  page.closes_by_itself();
  drop(page);
  window
    .screen
    .until("it has closed itself", |_| stage.web().pages().is_empty());
  window.screen.settle();
  assert!(!window.screen.desk.side.opened().get_untracked().is_open);
  window.screen.wait(Duration::from_secs(1));
  window.screen.key("Ctrl+Enter");
  window.screen.settle();
  let answers = stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(()));
  assert!(answers.is_empty(), "{:?}", window.screen.focus());
}

#[test]
fn browser_agent_change_waits_behind_the_empty_pane_over_the_chat() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.resize(740, 900);
  window.screen.settle();
  window.screen.desk.side.bring_back();
  window.screen.settle();
  let question = wants_to_edit(&mut window, "e1");
  assert!(!window.screen.desk.side.shows(&Pane::Proposed { question }));
  assert_eq!(dot(&mut window, "tab-proposed").as_deref(), Some("Needs you"));
  window.screen.click("tab-proposed");
  window.screen.settle();
  assert!(window.screen.desk.side.shows(&Pane::Proposed { question }));
}

#[test]
fn browser_agent_lets_a_change_wait_behind_the_page_in_which_one_writes() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.screen.click("played-page");
  window.screen.key("a");
  let focus = window.screen.focus();
  let question = wants_to_edit(&mut window, "e1");
  assert!(window.screen.is_there("browser-page"));
  assert_eq!(window.screen.focus(), focus);
  assert_eq!(dot(&mut window, "tab-proposed").as_deref(), Some("Needs you"));
  window.screen.picture("browser-change-waits-behind");
  window.screen.click("tab-proposed");
  window.screen.settle();
  assert!(window.screen.desk.side.shows(&Pane::Proposed { question }));
  assert_eq!(dot(&mut window, "tab-proposed"), None);
}

#[test]
fn browser_agent_change_that_comes_before_a_page_is_not_allowed_by_a_key_for_it() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.screen.click("browser-reload");
  window.screen.wait(Duration::from_secs(1));
  window.screen.hold_key("Control");
  let question = wants_to_edit(&mut window, "e1");
  assert!(window.screen.desk.side.shows(&Pane::Proposed { question }));
  window.screen.wait(Duration::from_secs(1));
  let answers = || stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(())).len();
  window.screen.key("Ctrl+Enter");
  window.screen.let_go_of("Control");
  window.screen.settle();
  assert_eq!(answers(), 0);
  window.screen.wait(Duration::from_secs(1));
  window.screen.key("Ctrl+Enter");
  window.screen.settle();
  assert_eq!(answers(), 1, "one has seen it meanwhile");
}

#[test]
fn browser_agent_page_that_was_brought_back_stays_in_front_of_a_change() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.resize(740, 900);
  window.screen.settle();
  window.shows(IMPORT, &who("Codex"));
  assert!(!window.screen.is_there("browser-page"));
  window.screen.click("title-bar-panes");
  window.screen.settle();
  window.screen.click("played-page");
  window.screen.key("a");
  let focus = window.screen.focus();
  wants_to_edit(&mut window, "e1");
  assert!(window.screen.is_there("browser-page"));
  assert_eq!(window.screen.focus(), focus);
  assert_eq!(dot(&mut window, "tab-proposed").as_deref(), Some("Needs you"));
}

#[test]
fn browser_agent_page_of_another_chat_is_in_front_as_one_comes_there_if_it_has_room() {
  for (width, has_room) in [(1536, true), (740, false)] {
    let stage = codex_works_with(IMPORT);
    let mut window = Beside::on(&stage);
    window.screen.desk.side.open(Pane::Changes { file: None });
    window.screen.desk.side.put_away();
    window.screen.resize(width, 900);
    window.screen.desk.places.go(Place::Chat(HEIC));
    window.screen.settle();
    window.shows(IMPORT, &who("Codex"));
    assert!(!window.screen.is_there("browser-page"));
    assert_eq!(dot(&mut window, "title-bar-panes"), None, "it is not of this chat");
    window.screen.open(CSV);
    window.screen.settle();
    assert_eq!(window.screen.is_there("browser-page"), has_room);
    let waits = dot(&mut window, "title-bar-panes");
    assert_eq!(waits.as_deref(), (!has_room).then_some("New"));
  }
}

#[test]
fn browser_agent_page_is_reached_from_its_own_row_while_a_list_of_steps_is_open() {
  let stage = codex_works_with(IMPORT);
  let mut window = Beside::on(&stage);
  window.screen.resize(740, 900);
  window.screen.settle();
  window.shows(IMPORT, &who("Codex"));
  stage.chat(CSV, |chat| {
    chat.calls("s", "search", json!({ "pattern": "harbour" }));
  });
  window.screen.settle();
  window.screen.wait(Duration::from_millis(500));
  window.screen.awaits("2 steps");
  window.screen.click("at-work");
  window.screen.settle();
  stage.chat(CSV, |chat| chat.gives("s", "a.rs:1: harbour"));
  window.screen.settle();
  window.screen.wait(Duration::from_secs(1));
  window.screen.settle();
  assert!(window.screen.shows("2 steps"));
  let expanded = |window: &mut Beside| window.screen.said("at-work", "a11y_expanded");
  assert_eq!(expanded(&mut window).as_deref(), Some("true"));
  let listed = window.screen.ids("step-");
  let row = listed
    .iter()
    .find(|id| window.screen.text(id).contains("localhost:8080/import"));
  let row = row.expect("the script of the browser is in the list").clone();

  window.screen.click(&row);
  window.screen.settle();
  assert!(window.screen.is_there("browser-page"));
  window.screen.desk.side.put_away();
  window.screen.settle();

  window.screen.click("at-work");
  window.screen.settle();
  assert!(!window.screen.is_there(&row), "{}", window.screen.texts());
  assert!(!window.screen.is_there("browser-page"));

  window.screen.click("at-work");
  window.screen.settle();
  window.screen.wait(Duration::from_secs(1));
  window.screen.click(&row);
  window.screen.settle();
  assert!(window.screen.is_there("browser-page"));
}

#[test]
fn browser_agent_shares_a_page_with_a_helper() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let deepseek = helper("DeepSeek", "Codex", 1);
  page.pauses(true);
  let first = window.asks(&who("Codex"), Some((number, IMPORT)), click(3));
  window.screen.until("the first one is at it", |screen| {
    screen.wait(Duration::from_millis(20));
    let cursor = page.hands().shown().cursor.get_untracked();
    cursor.is_some_and(|cursor| matches!(cursor.does, marks::Does::Presses(_)))
  });
  let second = window.asks(&deepseek, Some((number, IMPORT)), click(4));
  window.screen.wait(Duration::from_secs(1));
  window.has_no_answer(second);
  assert!(window.waits(second).is_empty(), "it does not wait for the person");
  page.pauses(false);
  window.answers(first).unwrap();
  window.answers(second).unwrap();
  assert_eq!(page.take_done(), [pressed(3), pressed(4)]);
  assert_eq!(
    page.hands().shown().agent.get_untracked().as_deref(),
    Some("DeepSeek"),
    "the one that did something last"
  );
  let used = window.screen.desk.pages.used().get_untracked();
  assert_eq!(used.len(), 2);
}

#[test]
fn browser_agent_asks_only_after_the_other_one_in_the_same_page() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let deepseek = helper("DeepSeek", "Codex", 1);
  let (first, _) = window.asks_the_person((number, IMPORT), WORDS);
  let other = "Which port is it?";
  let second = window.asks(&deepseek, Some((number, IMPORT)), Does::Ask(other.into()));
  window.has_no_answer(second);
  let changes = page.hands().changes();
  window.screen.wait(Duration::from_secs(300));
  window.has_no_answer(second);
  assert!(
    !changes.has_changed().unwrap(),
    "it waits and does not look all the time"
  );
  assert!(
    window.waits(second).is_empty(),
    "or the chat would ask what the page does not show"
  );
  assert!(window.screen.shows(WORDS) && !window.screen.shows(other));

  stage.tells(&News::LeavePage(first));
  window.waits_for_the_person(second);
  window.screen.settle();
  assert_eq!(window.waits(second), [true]);
  assert!(
    window.screen.text("browser-asks").contains(other),
    "{}",
    window.screen.texts()
  );
}

#[test]
fn browser_agent_that_uses_a_page_is_asked_about_before_it_closes() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.does((number, IMPORT), click(30)).unwrap();
  page.take_done();
  window.screen.wait(LONGER_THAN_A_GLIDE);
  presses_the_cross_of_the_page(&mut window.screen);
  let screen = &mut window.screen;
  assert!(screen.shows("Codex is using this page."));
  assert_eq!(screen.focus().as_deref(), Some("browser-keep-open"));
  screen.picture("browser-close-while-in-use");
  window.does((number, IMPORT), click(3)).unwrap();
  assert_eq!(
    (page.take_done(), window.waits(window.last)),
    (vec![pressed(3)], vec![])
  );
  window.goes_by_tab_to("browser-close-anyway");
  window.goes_by_tab_to("browser-keep-open");
  window.screen.key("Escape");
  window.screen.settle();
  assert!(!window.screen.is_there("browser-in-use") && window.screen.is_there("browser-page"));
  assert_eq!(window.screen.focus().as_deref(), Some("message-text"));

  let call = window.asks(
    &who("Codex"),
    Some((number, IMPORT)),
    Does::Ask("Is that right?".into()),
  );
  window.waits_for_the_person(call);
  presses_the_cross_of_the_page(&mut window.screen);
  window.screen.click("browser-close-anyway");
  assert_eq!(window.answers(call), Err(WhyNot::Closed));
  window.screen.settle();
  assert!(!window.screen.is_there("browser-page"));
  drop(page);
  assert_eq!(stage.web().pages().len(), 0);
  assert_eq!(window.does((number, IMPORT), look()), Err(WhyNot::Closed));
}

#[test]
fn browser_agent_question_before_closing_keeps_tab_and_goes_with_esc_from_all_of_the_pane() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let cross = window.screen.ids("tab-page-")[0].replacen("tab-", "close-", 1);
  let focus = |window: &Beside<'_>| window.screen.focus();
  presses_the_cross_of_the_page(&mut window.screen);
  for key in ["Tab", "Shift+Tab"] {
    for to in [
      "browser-close-anyway",
      "browser-keep-open",
      "browser-close-anyway",
      "browser-keep-open",
    ] {
      window.screen.key(key);
      window.screen.settle();
      assert_eq!(focus(&window).as_deref(), Some(to), "{key}");
    }
  }

  window.screen.click("message-text");
  window.screen.key("Esc");
  window.screen.settle();
  assert!(window.screen.is_there("browser-in-use"), "that is none for the pane");

  for from in [&*cross, "browser-address", "browser-take-over"] {
    if !window.screen.is_there("browser-in-use") {
      presses_the_cross_of_the_page(&mut window.screen);
    }
    window.screen.begins_to_write_in(from);
    window.screen.settle();
    assert_eq!(focus(&window).as_deref(), Some(from));
    window.screen.key("Esc");
    window.screen.settle();
    assert!(!window.screen.is_there("browser-in-use"), "{from}");
    assert!(window.screen.is_there("browser-page"), "{from}");
    assert_eq!(focus(&window).as_deref(), Some(from));
  }

  presses_the_cross_of_the_page(&mut window.screen);
  presses_the_cross_of_the_page(&mut window.screen);
  window.screen.key("Esc");
  window.screen.settle();
  assert!(!window.screen.is_there("browser-in-use") && window.screen.is_there("browser-page"));
}

#[test]
fn browser_agent_question_before_closing_keeps_the_keys_after_a_press_beside_every_control() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let screen = &mut window.screen;
  presses_the_cross_of_the_page(screen);
  for beside in ["browser-agent", "browser-address-row", "tabs-of-panes"] {
    for before in ["browser-keep-open", "message-text"] {
      for key in ["Tab", "Shift+Tab"] {
        screen.begins_to_write_in(before);
        presses_beside_the_controls_of(screen, beside);
        screen.key(key);
        screen.settle();
        assert_eq!(
          screen.focus().as_deref(),
          Some("browser-close-anyway"),
          "{key} after {beside}, from {before}"
        );
      }
      screen.begins_to_write_in(before);
      presses_beside_the_controls_of(screen, beside);
      screen.key("Esc");
      screen.settle();
      assert!(!screen.is_there("browser-in-use"), "{beside}, from {before}");
      assert!(screen.is_there("browser-page"), "{beside}, from {before}");
      presses_the_cross_of_the_page(screen);
    }
  }

  screen.click("browser-address");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));

  screen.click("message-text");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.key("Esc");
  screen.settle();
  assert!(screen.is_there("browser-in-use"), "that is none for the pane");
}

#[test]
fn browser_agent_box_goes_with_the_turn_and_closes_nothing_then() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  presses_the_cross_of_the_page(&mut window.screen);
  assert!(window.screen.is_there("browser-in-use"));
  // The turn ends as somebody is about to press the button.
  window.ends_the_turn();
  assert!(!window.screen.is_there("browser-in-use"));
  let chat = window.screen.desk.known.shown().get_untracked();
  window.screen.desk.pages.closes_anyway(&chat);
  window.screen.settle();
  assert!(window.screen.is_there("browser-page"));
  assert_eq!(window.screen.focus().as_deref(), Some("message-text"));
  drop(page);
  presses_the_cross_of_the_page(&mut window.screen);
  assert!(
    stage.web().pages().is_empty() && !window.screen.is_there("browser-page"),
    "nobody uses it, so nothing is asked"
  );
}

#[test]
fn browser_agent_box_stays_over_its_page_when_an_agent_opens_another_one() {
  const FARES: &str = "http://localhost:3000/";
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  presses_the_cross_of_the_page(&mut window.screen);
  window.screen.click("message-text");
  let (_, other) = window.shows(FARES, &who("Codex"));
  let is_over_its_page = |window: &mut Beside<'_>| {
    window.screen.settle();
    assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
    assert!(window.screen.is_there("browser-in-use"));
    assert_eq!(window.screen.focus().as_deref(), Some("message-text"));
  };
  is_over_its_page(&mut window);
  assert_eq!(window.tabs(), 2);
  window.asks_the_person((other, FARES), WORDS);
  window.screen.wait(REST * 3);
  is_over_its_page(&mut window);

  window.screen.click("browser-keep-open");
  window.screen.until("the one that asks is in front", |screen| {
    screen.wait(Duration::from_millis(100));
    screen.is_there("browser-asks")
  });
  assert_eq!(window.screen.value("browser-address"), "localhost:3000");
  assert!(!window.screen.is_there("browser-in-use"));
}

#[test]
fn browser_agent_page_comes_to_the_front_after_the_question_about_closing() {
  const FARES: &str = "http://localhost:3000/";
  const WAY_BACK: &str = "the way back";
  type Does = fn(&mut Beside<'_>);
  // Not every tab fits, so some are chosen without a press on them.
  let the_empty_page: Does = |window| {
    let chat = window.chat();
    let pages = window.screen.desk.pages.of(&chat).tabs().get_untracked();
    let empty = pages.iter().find(|tab| tab.page.is_none()).unwrap().number;
    window.screen.desk.pages.bring_to_front(&chat, empty);
  };
  let puts_away_and_brings_back: Does = |window| {
    puts_the_pane_away(&mut window.screen);
    window.screen.wait(REST * 2);
    window.ends_the_turn();
    window.screen.desk.side.bring_back();
  };
  let goes_to_another_chat_and_back: Does = |window| {
    window.screen.desk.places.go(Place::Chat(HEIC));
    window.screen.settle();
    window.screen.wait(REST * 2);
    window.screen.open(CSV);
  };
  let the_change_to_be_allowed: Does = |window| {
    let question = wants_to_edit(window, "e2");
    window.screen.desk.side.goes_to(Pane::Proposed { question });
    window.screen.settle();
    allows(window, question);
  };
  let a_file_in_the_chat: Does = |window| {
    window.screen.desk.side.open(Pane::File {
      path: "src/a.rs".to_owned(),
    });
  };
  let goes_the_way_back: Does = |window| {
    let side = window.screen.desk.side.clone();
    side.leaves(&side.led().get_untracked().unwrap());
  };
  let ways: [(&str, Does, bool); 10] = [
    ("keep open", |window| window.screen.click("browser-keep-open"), false),
    (
      "close anyway",
      |window| window.screen.click("browser-close-anyway"),
      false,
    ),
    ("the turn ends", |window| window.ends_the_turn(), false),
    ("put away", puts_away_and_brings_back, false),
    ("another chat", goes_to_another_chat_and_back, false),
    ("another page", the_empty_page, true),
    ("Changes", |window| window.screen.click("tab-changes"), true),
    ("a file", a_file_in_the_chat, true),
    ("the change", the_change_to_be_allowed, true),
    (WAY_BACK, goes_the_way_back, true),
  ];
  for (way, does, turns_away) in ways {
    let stage = codex_works_with(IMPORT);
    let mut window = Beside::on(&stage);
    window.screen.desk.side.widen(700.0, true);
    window.screen.desk.side.open(Pane::Changes { file: None });
    window.screen.settle();
    // A change comes to the front by itself only once in a turn.
    let question = wants_to_edit(&mut window, "e1");
    allows(&mut window, question);
    window.screen.desk.side.close(&Pane::Proposed { question });
    let (_, used) = window.shows(IMPORT, &who("Codex"));
    adds_a_page(&mut window.screen);
    let asked = window.screen.ids("tab-page-").remove(0);
    window.screen.click(&asked);
    window.screen.settle();
    if way == WAY_BACK {
      window.screen.click("tab-changes");
      let side = window.screen.desk.side.clone();
      side.lead_into(Pane::Browser, &ElementRef::new());
      window.screen.settle();
    }
    presses_the_cross_of_the_page(&mut window.screen);
    window.shows(FARES, &who("Codex"));
    assert_eq!(window.screen.value("browser-address"), "localhost:8080/import", "{way}");
    window.screen.wait(REST * 2);
    does(&mut window);
    window.screen.settle();
    let chosen = window.screen.desk.side.opened().get_untracked().shown().cloned();
    window.screen.wait(Duration::from_millis(200));
    window.screen.settle();
    if !turns_away {
      assert_eq!(window.screen.value("browser-address"), "localhost:3000", "{way}");
      continue;
    }
    let stays = |window: &mut Beside<'_>, when: &str| {
      let shown = window.screen.desk.side.opened().get_untracked().shown().cloned();
      assert_eq!(shown, chosen, "{way}, {when}");
      if chosen == Some(Pane::Browser) {
        assert_eq!(window.screen.value("browser-address"), "", "{way}, {when}");
      }
      let chat = window.chat();
      assert!(window.screen.desk.pages.has_a_new_one_in(&chat), "{way}, {when}");
    };
    stays(&mut window, "at once");
    window.does((used, IMPORT), click(3)).unwrap();
    window.screen.wait(REST * 2);
    window.screen.settle();
    stays(&mut window, "after the next act");
    window.ends_the_turn();
    window.screen.wait(REST * 2);
    window.screen.settle();
    stays(&mut window, "after the turn");
  }
}

#[test]
fn browser_agent_box_goes_when_the_person_turns_to_another_page() {
  type Turns = fn(&mut Beside<'_>);
  let ways: [(Turns, &str); 2] = [
    (|window| adds_a_page(&mut window.screen), "browser-address"),
    (
      |window| super::beside(&mut window.screen, "http://localhost:3000/"),
      "message-text",
    ),
  ];
  for (turns, focus) in ways {
    let stage = codex_works_with(IMPORT);
    let (mut window, page, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
    presses_the_cross_of_the_page(&mut window.screen);
    assert!(window.screen.is_there("browser-in-use"));
    turns(&mut window);
    window.screen.settle();
    assert!(!window.screen.is_there("browser-in-use"));
    assert_eq!(window.screen.focus().as_deref(), Some(focus));
    let chat = window.chat();
    window.screen.desk.pages.closes_anyway(&chat);
    assert_eq!(window.tabs(), 2);
    assert!(page.hands().shown().agent.get_untracked().is_some(), "it is used still");
    let tabs = window.screen.ids("tab-page-");
    window.screen.click(&tabs[0]);
    window.screen.settle();
    assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
    assert!(!window.screen.is_there("browser-in-use"), "nobody asks once more");
    presses_the_cross_of_the_page(&mut window.screen);
    assert!(window.screen.is_there("browser-in-use"));
    window.screen.click(&tabs[1]);
    window.screen.settle();
    assert!(!window.screen.is_there("browser-in-use"));
  }
}

#[test]
fn browser_agent_box_takes_the_focus_from_nobody_as_it_goes() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, _) = Beside::with_a_page_of_codex(&stage, IMPORT);
  presses_the_cross_of_the_page(&mut window.screen);
  window.screen.click("browser-address");
  window.screen.key("a");
  window.ends_the_turn();
  assert!(!window.screen.is_there("browser-in-use"));
  assert_eq!(window.screen.focus().as_deref(), Some("browser-address"));
}

#[test]
fn browser_agent_lets_go_of_a_page_with_its_turn_also_if_the_next_one_follows_at_once() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let begins_with_what_waits = |window: &mut Beside<'_>| {
    window.screen.stage.chat(CSV, |chat| {
      let taken = TakenOut {
        message: Message {
          text: "And the last row?".into(),
          ..Message::default()
        },
        with: With {
          account: scene::CODEX.into(),
          model: None,
          effort: None,
        },
        times: None,
      };
      chat.waits(taken, scene::codex(), None, false);
      chat.ends(Ended::Done);
      assert_eq!(chat.listed.now, Now::Working);
    });
    window.screen.settle();
  };
  window.screen.click("browser-take-over");
  assert!(page.hands().is_taken_over());
  begins_with_what_waits(&mut window);
  assert!(!window.screen.is_there("browser-agent"));
  assert!(!page.hands().is_taken_over());

  window.does((number, IMPORT), click(3)).unwrap();
  page.hands().takes_over(true);
  begins_with_what_waits(&mut window);
  window.does((number, IMPORT), click(4)).unwrap();
  assert_eq!(page.take_done(), [pressed(3), pressed(4)]);

  // An agent can ask for something before the list says that its turn has begun.
  page.hands().takes_over(true);
  let page = Some((number, IMPORT));
  let next = window.asks_in_turn(Some(1_000_000), CSV, &who("Codex"), page, click(5));
  window.answers(next).unwrap();
}

#[test]
fn browser_agent_box_is_about_the_page_of_the_cross_wherever_one_looks() {
  let stage = codex_works_with(IMPORT);
  let (mut window, _, one) = Beside::with_a_page_of_codex(&stage, IMPORT);
  window.shows("http://localhost:3000/", &who("Codex"));
  let changes = Pane::Changes { file: None };
  window.screen.desk.side.widen(700.0, true);
  window.screen.desk.side.open(changes.clone());
  window.screen.settle();
  let tabs = window.screen.ids("tab-page-");
  let crosses: Vec<_> = tabs.iter().map(|tab| tab.replacen("tab-", "close-", 1)).collect();
  window.screen.click(&crosses[0]);
  window.screen.settle();
  assert!(window.screen.shows("Codex is using this page."));
  assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
  assert_eq!(window.screen.focus().as_deref(), Some("browser-keep-open"));

  window.screen.click("tab-changes");
  window.screen.settle();
  assert!(window.screen.desk.side.shows(&changes), "nobody is asked there");
  window.screen.desk.side.open(Pane::Browser);
  window.screen.settle();
  assert!(!window.screen.is_there("browser-in-use"), "nor once more");

  for puts_away in ["close-panes", "title-bar-panes"] {
    window.screen.click(&crosses[0]);
    window.screen.settle();
    assert!(window.screen.is_there("browser-in-use"));
    window.screen.click(puts_away);
    window.screen.settle();
    window.screen.wait(LONGER_THAN_A_GLIDE);
    window.screen.click("title-bar-panes");
    window.screen.settle();
    assert!(window.screen.is_there("browser-page"));
    assert!(!window.screen.is_there("browser-in-use"), "nor after {puts_away}");
  }

  window.screen.click(&crosses[1]);
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "localhost:3000");
  window.screen.click("browser-close-anyway");
  window.screen.settle();
  assert_eq!(window.screen.value("browser-address"), "localhost:8080/import");
  assert_eq!(window.screen.ids("tab-page-"), tabs[..1]);
  assert!(window.does((one, IMPORT), click(3)).is_ok());
}

#[test]
fn browser_agent_goes_with_the_window_after_one_question() {
  let stage = codex_works_with(IMPORT);
  let handle = Window::new();
  let mut screen = Screen::with(&stage, handle.handle());
  screen.open(CSV);
  let mut window = Beside::of(screen);
  let (page, number) = window.shows(IMPORT, &who("Codex"));
  presses_the_cross_of_the_page(&mut window.screen);
  assert!(window.screen.is_there("browser-in-use"));
  closing::ask(&window.screen.desk);
  window.screen.settle();
  let one = "Codex is using a page in this window. The page closes with it, and Codex goes on without it.";
  assert!(window.screen.shows(one), "{}", window.screen.texts());
  assert!(!window.screen.is_there("browser-in-use"), "one question is enough");
  window.screen.picture("browser-closing-the-window");

  let waits = "A question waits until you open simpleharness again.";
  let (ask, _) = window.asks_the_person((number, IMPORT), WORDS);
  assert!(
    !window.screen.shows(waits),
    "that question goes with the page: {}",
    window.screen.texts()
  );
  window.shows("http://localhost:3000/", &who("Codex"));
  assert!(window.screen.shows("Agents are using 2 pages in this window."));
  drop(page);
  window.screen.click("closing-keep");
  window.screen.settle();
  assert_eq!(window.answers(ask), Err(WhyNot::Closed));
  assert_eq!(stage.web().pages().len(), 0);
}

#[test]
fn browser_agent_does_not_hide_a_question_of_the_chat_behind_what_its_page_asks() {
  let stage = codex_works_with(IMPORT);
  let handle = Window::new();
  let mut screen = Screen::with(&stage, handle.handle());
  screen.open(CSV);
  let mut window = Beside::of(screen);
  let (page, number) = window.shows(IMPORT, &who("Codex"));
  page.has_asked(Asks::Says {
    text: "Session expired".into(),
  });
  let waits = "A question waits until you open simpleharness again.";
  let asks_at_closing = |window: &mut Beside<'_>| {
    closing::ask(&window.screen.desk);
    window.screen.settle();
    assert!(window.screen.shows("Codex is using a page in this window."));
    let shows = window.screen.shows(waits);
    window.screen.key("Esc");
    window.screen.settle();
    shows
  };
  let question = stage.chat(CSV, |chat| {
    let call = ToolCall {
      id: "b2".into(),
      tool: "run_command".into(),
      arguments: json!({"command": "cargo test"}),
    };
    chat.asks(who("Codex"), scene::runs(call, "cargo test", false))
  });
  window.screen.desk.places.go(Place::Chat(HEIC));
  window.screen.settle();
  assert!(asks_at_closing(&mut window), "no call waits for the page");

  page.hands().takes_over(true);
  let call = window.asks(&who("Codex"), Some((number, IMPORT)), look());
  window.waits_for_the_person(call);
  assert!(asks_at_closing(&mut window), "the chat asks nothing about that page");

  page.hands().takes_over(false);
  stage.chat(CSV, |chat| _ = chat.add(What::Withdrawn { question }));
  window.is_told_that_it_waits_until(call, PersonHas::AnsweredThePage);
  assert!(!asks_at_closing(&mut window));
}

#[test]
fn browser_agent_is_out_of_everything_when_the_runner_goes() {
  let stage = codex_works_with(IMPORT);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, IMPORT);
  let (_, question) = window.asks_the_person((number, IMPORT), WORDS);
  assert!(question > 0);
  stage.crash();
  window
    .screen
    .until("nobody asks any more", |screen| !screen.is_there("browser-asks"));
  window.screen.settle();
  assert!(!window.screen.is_there("browser-agent"));
  assert!(window.screen.is_there("browser-page"), "the page stays");
  assert!(page.hands().is_shared());
}

#[test]
fn browser_agent_hides_what_was_typed_for_nobody_else() {
  let stage = codex_works_with(OFFICE);
  let (mut window, page, number) = Beside::with_a_page_of_codex(&stage, OFFICE);
  page.hands().secrets.holds("1", "Fähre-7731!");
  page.says("You typed Fähre-7731!");
  page.is_called("Fähre-7731!");
  page.hands().complains("typed Fähre-7731!");
  page.goes_by_itself_to("https://harbour-office.example/enter?who=kim&word=F%C3%A4hre-7731%21");
  let answers =
    [look(), click(3), Does::Problems, Does::Picture(Shot::Whole)].map(|does| window.does((number, OFFICE), does));
  let listed = window.asks(&who("Codex"), None, Does::List);
  let all = format!("{answers:?} {:?}", window.answers(listed));
  assert!(!all.contains("7731"), "{all}");
  assert!(
    all.contains("word=***") && all.contains("You typed ***") && all.contains("typed ***"),
    "{all}"
  );
  page.finds_nothing(Some(NotDone::Never("[3 text field = \"Fähre-7731!\"]".into())));
  let failed = window.does((number, OFFICE), click(3));
  assert_eq!(failed, Err(WhyNot::Failed("[3 text field = \"***\"]".into())));
}
