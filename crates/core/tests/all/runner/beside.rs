use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::browser;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::chat::{ChatId, Entry, Now, Question, Reply, What};
use simpleharness_link::messages::{Ask, News};
use simpleharness_link::pages::{Does, PageAnswer, PageNow, PersonHas, Said, WhyNot};
use simpleharness_link::turn::{Ended, Step, ToolAnswer};
use url::Url;

use super::means;
use super::near::{Near, near, near_in};
use super::screen::{Screen, is_a_sentence};
use crate::support::model::{Model, Say};

const HOME: &str = "http://localhost:8080/";

fn with_a_browser(folder: &Path, test: impl AsyncFnOnce(&Near)) {
  let means = Means {
    browser: browser::Options {
      profiles: folder.into(),
      ..browser::Options::default()
    },
    ..means(Arc::new(OfSettings))
  };
  near_in(folder, means, test);
}

fn uses(code: &str) -> Say {
  Say::call("browser", json!({"code": code}))
}

fn page() -> PageNow {
  PageNow {
    number: 3,
    address: Url::parse(HOME).unwrap(),
    title: "Ferry times".into(),
    let_in: false,
    by_way_of: Vec::new(),
    problems: Vec::new(),
    happened: Vec::new(),
  }
}

async fn in_page(screen: &mut Screen) -> News {
  screen.until(|screen| !screen.in_page.is_empty()).await;
  screen.in_page.pop_front().unwrap()
}

async fn is_asked(screen: &mut Screen) -> (u64, Does) {
  match in_page(screen).await {
    News::InPage {
      call, chat, turn, does, ..
    } => {
      let is_begun = |entry: &&Entry| matches!(entry.what, What::Begun(_));
      let begun = |screen: &Screen| {
        screen.open[&chat]
          .entries
          .iter()
          .rfind(is_begun)
          .map(|entry| entry.number)
      };
      screen.until(|screen| turn.is_some() && begun(screen) == turn).await;
      (call, does)
    }
    other => panic!("{other:?}"),
  }
}

async fn says(screen: &Screen, call: u64, answer: PageAnswer) {
  screen.done(Ask::PageSays { call, answer }).await;
}

async fn waits(screen: &Screen, call: u64, until: Option<PersonHas>) {
  let for_person = true;
  screen
    .done(Ask::PageWaits {
      call,
      for_person,
      until,
    })
    .await;
}

async fn opens_page(screen: &mut Screen) {
  let (call, does) = is_asked(screen).await;
  assert_eq!(does, Does::Show(Url::parse(HOME).unwrap()));
  says(screen, call, Ok(Said::Done(page()))).await;
}

struct InPage {
  call: u64,
  question: u64,
}

async fn asks_the_person(screen: &mut Screen, chat: ChatId) -> InPage {
  let (call, does) = is_asked(screen).await;
  assert_eq!(does, Does::Ask("Please sign in.".into()));
  waits(screen, call, None).await;
  let question = question(screen, chat, call).await;
  screen.until(|screen| screen.now(chat) == Some(Now::Waiting)).await;
  InPage { call, question }
}

async fn question(screen: &mut Screen, chat: ChatId, call: u64) -> u64 {
  let find = |screen: &Screen| {
    let mut entries = screen.open[&chat].entries.iter();
    let is_it = |what: &What| {
      matches!(what, What::Asked { question: Question::InPage(asked), .. }
        if asked.call == call && asked.words == "Please sign in." && asked.site == "http://localhost:8080")
    };
    entries.find(|entry| is_it(&entry.what)).map(|entry| entry.number)
  };
  screen.until(|screen| find(screen).is_some()).await;
  find(screen).unwrap()
}

fn answers(screen: &Screen, chat: ChatId) -> Vec<ToolAnswer> {
  let entries = screen.open[&chat].entries.iter();
  let answers = entries.filter_map(|entry| match &entry.what {
    What::Step(Step::ToolResult { answer, .. }) => Some(answer.clone()),
    _ => None,
  });
  answers.collect()
}

const ASKS: &str =
  "const shown = await browser.show('http://localhost:8080/');\nshow(await shown.ask('Please sign in.'));";

async fn begins(near: &Near, script: impl IntoIterator<Item = Say>) -> (Screen, Model, String, ChatId) {
  let (mut screen, model, account, project) = near.set_up(script).await;
  let chat = screen.begin(&project, None).await;
  screen.open(chat).await;
  screen.done(Ask::LooksAt(Some(chat))).await;
  screen.say(chat, &account, "Sign in there.").await;
  (screen, model, account, chat)
}

#[test]
fn runner_takes_an_answer_that_nobody_waits_for() {
  near(Arc::new(OfSettings), async |near| {
    let mut screen = Screen::following(near).await;
    says(&screen, 1, Ok(Said::Done(page()))).await;
    says(&screen, 1, Err(WhyNot::Closed)).await;
    waits(&screen, 1, None).await;
    screen.done(Ask::Follow).await;
    screen.until(|screen| screen.chats.is_some()).await;
    assert!(screen.in_page.is_empty());
  });
}

#[test]
#[ignore = "needs a browser"]
fn live_runner_asks_the_person_in_the_window_with_the_page_and_any_window_answers() {
  let folder = tempfile::tempdir().unwrap();
  with_a_browser(folder.path(), async |near| {
    let mut other = Screen::following(near).await;
    let (mut one, _model, _, chat) = begins(near, [uses(ASKS), Say::text("Done.")]).await;
    other.open(chat).await;
    opens_page(&mut one).await;
    let InPage { call, question } = asks_the_person(&mut one, chat).await;
    assert_eq!(self::question(&mut other, chat, call).await, question);

    let done = Ask::Answer {
      chat,
      question,
      reply: Reply::InPage { done: true },
    };
    other.done(done.clone()).await;
    is_a_sentence(&one.refused(done).await);
    assert_eq!(in_page(&mut one).await, News::LeavePage(call));
    for screen in [&mut one, &mut other] {
      screen.until_ended(chat, 1).await;
      assert_eq!(screen.open[&chat].ends(), [Ended::Done]);
      let [answer] = &answers(screen, chat)[..] else {
        panic!("one call was made")
      };
      assert!(
        !answer.failed && answer.text.contains("begins -----\ntrue\n\n"),
        "{answer:?}"
      );
    }
    assert!(other.in_page.is_empty(), "it has no page");
  });
}

#[test]
#[ignore = "needs a browser"]
fn live_runner_leaves_a_page_open_when_its_turn_is_stopped_and_finds_it_again() {
  let folder = tempfile::tempdir().unwrap();
  with_a_browser(folder.path(), async |near| {
    let again = "const [shown] = await browser.shown();\nshow(await shown.look());";
    let (mut screen, _model, account, chat) = begins(near, [uses(ASKS), uses(again), Say::text("Done.")]).await;
    opens_page(&mut screen).await;
    let InPage { call, question } = asks_the_person(&mut screen, chat).await;
    screen.done(Ask::Stop(chat)).await;
    assert_eq!(in_page(&mut screen).await, News::LeavePage(call));
    screen.until_ended(chat, 1).await;
    let entries = &screen.open[&chat].entries;
    assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);
    let withdrawn = entries
      .iter()
      .filter(|entry| entry.what == What::Withdrawn { question });
    assert_eq!(withdrawn.count(), 1);

    screen.say(chat, &account, "Go on.").await;
    let (call, does) = is_asked(&mut screen).await;
    assert_eq!(does, Does::List);
    says(&screen, call, Ok(Said::Pages(vec![page()]))).await;
    let (call, _) = is_asked(&mut screen).await;
    let text = Said::Text {
      page: page(),
      text: "[1] heading \"Berths\"".into(),
    };
    says(&screen, call, Ok(text)).await;
    screen.until_ended(chat, 2).await;
    let last = answers(&screen, chat).pop().unwrap();
    assert!(!last.failed && last.text.contains("[1] heading \"Berths\""), "{last:?}");
  });
}

#[test]
#[ignore = "needs a browser"]
fn live_runner_goes_on_without_a_page_whose_window_was_closed() {
  let folder = tempfile::tempdir().unwrap();
  with_a_browser(folder.path(), async |near| {
    let mut other = Screen::following(near).await;
    let (mut one, _model, _, chat) = begins(near, [uses(ASKS), uses(ASKS), Say::text("Done.")]).await;
    other.open(chat).await;
    opens_page(&mut one).await;
    let InPage { question, .. } = asks_the_person(&mut one, chat).await;
    drop(one);
    // Nothing of it has gone on in the other window. The next call opens a page of its own there.
    opens_page(&mut other).await;
    let withdrawn = |screen: &Screen| {
      let mut entries = screen.open[&chat].entries.iter();
      entries.any(|entry| entry.what == What::Withdrawn { question })
    };
    other.until(withdrawn).await;
    let InPage { question, .. } = asks_the_person(&mut other, chat).await;
    let reply = Reply::InPage { done: false };
    other.done(Ask::Answer { chat, question, reply }).await;
    other.until_ended(chat, 1).await;
    assert_eq!(other.open[&chat].ends(), [Ended::Done]);
    let answers = answers(&other, chat);
    assert!(
      answers[0].failed
        && answers[0].text.contains(
          "The window with this page was closed while `ask` ran. The page is gone, with what was typed and signed in to."
        ),
      "{answers:?}"
    );
    assert!(answers[1].text.contains("begins -----\nfalse\n\n"), "{answers:?}");
  });
}
