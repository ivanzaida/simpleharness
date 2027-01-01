use std::sync::Arc;
use std::time::Duration;

use simpleharness::known::{Connection, OpenChat, SignInTo};
use simpleharness::story::{HelperIsAt, Line, Says};
use simpleharness_link::messages::{Ask, News, Reply};
use simpleharness_link::pages::{Does, WhyNot};
use simpleharness_link::settings::Theme;
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::Ended;
use simpleharness_ui::step::State;
use url::Url;

use super::{Writes, comes_back, connection, follow, go, hidden_window, is_there, open, opened, said};
use crate::support::conversation::who;
use crate::support::scene::{CSV, FERRY_TIMES, Far, HEIC, NORTHWIND, ROUTES, csv, now, world_with};
use crate::support::stage::{Reach, Stage};
use crate::support::words;

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn known_is_there_once_it_knows_the_chats() {
  let stage = Stage::drawn();
  let news = stage.holds_news();
  let desk = stage.desk_of(hidden_window());
  stage.until("it follows", || !stage.asked(follow).is_empty());
  stage.settle();
  assert_eq!(connection(&desk), Connection::Starting);
  assert!(!desk.known.has_begun().get_untracked());
  news.go();
  is_there(&stage, &desk);
  assert_eq!(desk.known.chats().get_untracked().len(), 7);
  assert_eq!(desk.known.settings().get_untracked().projects.len(), 3);
  assert!(desk.known.has_begun().get_untracked());
}

#[test]
fn known_news_change_their_own_signal_and_only_if_they_are_new() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.settle();
  let known = desk.known.clone();
  let writes: [(&str, Writes); 6] = [
    ("connection", {
      let signal = known.connection().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
    ("settings", {
      let signal = known.settings().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
    ("servers", {
      let signal = known.servers().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
    ("limits", {
      let signal = known.limits().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
    ("chats", {
      let signal = known.chats().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
    ("shown", {
      let signal = known.shown().clone();
      Writes::of(move || signal.with(|_| ()))
    }),
  ];
  let written = || {
    stage.settle();
    let written = writes.iter().map(|(name, writes)| (*name, writes.take()));
    written.filter(|(_, count)| *count > 0).collect::<Vec<_>>()
  };

  let (settings, servers, limits, chats) = stage.world(|world| {
    let chats = world.chats.iter().map(|chat| chat.shown()).collect();
    let limits = world.limits.clone();
    (world.settings.clone(), world.servers.clone(), limits, chats)
  });
  for as_before in [
    News::Settings(settings),
    News::Servers(servers),
    News::Limits(limits),
    News::Chats(chats),
  ] {
    stage.tells(&as_before);
    assert_eq!(written(), [], "{as_before:?}");
  }
  stage.change(|world| world.limits.clear());
  assert_eq!(written(), [("limits", 1)]);
  stage.change(|world| world.settings.general.theme = Theme::Light);
  assert_eq!(written(), [("settings", 1)]);
  stage.chat(HEIC, |chat| chat.listed.title = "Dates".to_owned());
  assert_eq!(written(), [("chats", 1)]);
}

#[test]
fn known_finds_its_runner_again_and_nothing_is_missing_or_there_twice() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let before = said(&chat);
  let last = |stage: &Stage| stage.world(|world| world.chat(ROUTES).unwrap().last());
  stage.chat(ROUTES, |chat| chat.said("one"));
  let one = last(&stage);
  stage.chat(ROUTES, |chat| chat.said("two"));
  stage.chat(ROUTES, |chat| chat.said("three"));
  let three = last(&stage);
  stage.until("all three are there", || said(&chat).len() == before.len() + 3);
  let looked = stage.asked(opened);
  let (_, _, look) = looked[0];

  comes_back(&stage, &desk, || {
    stage.crash_losing(ROUTES, one);
    stage.chat(ROUTES, |chat| chat.said("four"));
  });
  stage.until("the rest is there", || {
    said(&chat).last().is_some_and(|text| text == "four")
  });
  let now: Vec<String> = before.iter().cloned().chain(["one".into(), "four".into()]).collect();
  assert_eq!(said(&chat), now);
  let looked = stage.asked(opened);
  assert_eq!(looked.len(), 2);
  assert_eq!((looked[1].0, looked[1].1), (ROUTES, three));
  assert!(looked[1].2 > look, "{looked:?}");

  let four = last(&stage);
  comes_back(&stage, &desk, || stage.cut());
  stage.settle();
  assert_eq!(said(&chat), now);
  let looked = stage.asked(opened);
  assert_eq!((looked.len(), looked[2].1), (3, four));
  assert!(looked[2].2 > looked[1].2, "{looked:?}");
}

#[test]
fn known_goes_back_with_a_runner_that_has_nothing_new() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let before = said(&chat);
  let last = stage.world(|world| world.chat(ROUTES).unwrap().last());
  stage.chat(ROUTES, |chat| chat.said("lost"));
  stage.until("it is there", || said(&chat).len() > before.len());
  comes_back(&stage, &desk, || stage.crash_losing(ROUTES, last));
  stage.until("it is taken away", || said(&chat) == before);
}

#[test]
fn known_says_only_after_a_second_that_the_runner_is_started_again() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.reach(Reach::Waits);
  stage.crash();
  stage.until("it has gone", || connection(&desk) == Connection::Starting);
  stage.settle();
  stage.wait(SECOND - Duration::from_millis(1));
  stage.settle();
  assert_eq!(connection(&desk), Connection::Starting);
  stage.wait(Duration::from_millis(1));
  stage.until("a second is over", || connection(&desk) == Connection::Again);
  stage.reach(Reach::Works);
  is_there(&stage, &desk);
  stage.wait(SECOND * 2);
  stage.settle();
  assert_eq!(connection(&desk), Connection::There);
}

fn steps_helper_and_task(chat: &OpenChat) -> (usize, Option<HelperIsAt>, Option<TaskState>) {
  let runs = |line: &&Arc<Line>| matches!(&line.says, Says::Step(step) if matches!(step.state, State::Running { .. }));
  let steps = chat.lines.get_untracked().iter().filter(runs).count();
  let helper = chat.helpers.get_untracked().last().map(|helper| helper.is_at.clone());
  let task = chat.tasks.get_untracked().last().map(|task| task.state.clone());
  (steps, helper, task)
}

#[test]
fn known_breaks_off_what_goes_on_while_the_runner_is_away() {
  let stage = Stage::with(world_with(csv(Far::Delegated)));
  stage.chat(CSV, |chat| {
    chat.runs(Task {
      id: 7,
      who: who("Claude Code"),
      call: "serve".to_owned(),
      command: "npm run dev".to_owned(),
      shell: "PowerShell".to_owned(),
      folder: FERRY_TIMES.to_owned(),
      description: None,
      background: true,
      begun: now() - 60_000,
      state: TaskState::Running,
      from_terminal: false,
    });
  });
  let desk = stage.desk();
  let chat = open(&stage, &desk, CSV);
  let before = steps_helper_and_task(&chat);
  assert!(
    matches!(before, (1, Some(HelperIsAt::Work { .. }), Some(TaskState::Running))),
    "{before:?}"
  );

  stage.reach(Reach::Waits);
  stage.cut();
  stage.until("it has gone", || connection(&desk) == Connection::Starting);
  stage.settle();
  assert_eq!(steps_helper_and_task(&chat), before, "it can be back at once");
  stage.wait(SECOND);
  stage.until("a second is over", || connection(&desk) == Connection::Again);
  let broken = steps_helper_and_task(&chat);
  let (
    0,
    Some(HelperIsAt::End {
      how: Ended::Interrupted,
      ..
    }),
    Some(TaskState::Stopped { at }),
  ) = broken.clone()
  else {
    panic!("{broken:?}");
  };
  assert_eq!(at, now());

  go(&stage, &desk, ROUTES);
  stage.wait(SECOND);
  let chat = go(&stage, &desk, CSV);
  assert_eq!(
    steps_helper_and_task(&chat),
    broken,
    "it has ended when the runner was lost"
  );

  stage.reach(Reach::Works);
  is_there(&stage, &desk);
  stage.until("the runner still does it", || steps_helper_and_task(&chat) == before);
}

#[test]
fn known_breaks_off_what_went_on_in_a_chat_that_is_shown_later() {
  let stage = Stage::with(world_with(csv(Far::Delegated)));
  let desk = stage.desk();
  let before = steps_helper_and_task(&open(&stage, &desk, CSV));
  assert_eq!(before.0, 1);
  open(&stage, &desk, ROUTES);
  stage.reach(Reach::Waits);
  stage.cut();
  stage.until("it has gone", || connection(&desk) == Connection::Starting);
  stage.settle();
  stage.wait(SECOND);
  stage.until("a second is over", || connection(&desk) == Connection::Again);
  let chat = go(&stage, &desk, CSV);
  assert!(matches!(
    steps_helper_and_task(&chat),
    (
      0,
      Some(HelperIsAt::End {
        how: Ended::Interrupted,
        ..
      }),
      None
    )
  ));
}

#[test]
fn known_still_says_it_if_the_runner_goes_once_more_before_it_has_told_the_chats() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.reach(Reach::Waits);
  stage.crash();
  stage.until("it has gone", || connection(&desk) == Connection::Starting);
  stage.settle();
  stage.wait(SECOND);
  stage.until("a second is over", || connection(&desk) == Connection::Again);
  let writes = {
    let signal = desk.known.connection().clone();
    Writes::of(move || signal.with(|_| ()))
  };

  let news = stage.holds_news();
  let follows = stage.asked(follow).len();
  stage.reach(Reach::Works);
  stage.until("it is followed", || stage.asked(follow).len() > follows);
  stage.reach(Reach::Waits);
  stage.crash();
  stage.settle();
  stage.wait(SECOND * 5);
  stage.settle();
  assert_eq!((connection(&desk), writes.take()), (Connection::Again, 0));

  news.go();
  stage.reach(Reach::Works);
  is_there(&stage, &desk);
  assert_eq!(writes.take(), 1);
}

#[test]
fn known_is_gone_if_the_runner_cannot_be_started_and_tries_once_more_when_told() {
  let stage = Stage::drawn();
  stage.reach(Reach::Fails("`runner.exe`: access is denied".to_owned()));
  let desk = stage.desk_of(hidden_window());
  stage.until("it is gone", || matches!(connection(&desk), Connection::Gone { .. }));
  let gone = connection(&desk);
  let Connection::Gone { why } = &gone else {
    unreachable!()
  };
  assert_eq!(
    &*words().told(why),
    "The runner, which does the work, can’t be started:\nrunner.exe: access is denied"
  );
  desk.known.try_again();
  stage.until("it has been tried", || connection(&desk) == gone);
  stage.settle();
  stage.reach(Reach::Works);
  stage.settle();
  assert_eq!(connection(&desk), gone, "nobody tries by themselves");
  desk.known.try_again();
  is_there(&stage, &desk);
}

#[test]
fn known_waits_for_an_older_runner_and_goes_on_by_itself() {
  let stage = Stage::drawn();
  stage.reach(Reach::Older("0.3.0".to_owned()));
  let desk = stage.desk_of(hidden_window());
  stage.until("it is gone", || matches!(connection(&desk), Connection::Gone { .. }));
  let gone = connection(&desk);
  let writes = {
    let signal = desk.known.connection().clone();
    Writes::of(move || signal.with(|_| ()))
  };
  for _ in 0..3 {
    stage.wait(SECOND * 3);
    stage.settle();
  }
  assert_eq!((connection(&desk), writes.take()), (gone.clone(), 0));

  stage.reach(Reach::Waits);
  stage.wait(SECOND * 3);
  stage.settle();
  stage.wait(SECOND * 5);
  stage.settle();
  assert_eq!((connection(&desk), writes.take()), (gone.clone(), 0));
  desk.known.try_again();
  stage.until("a press shows", || connection(&desk) == Connection::Starting);
  stage.settle();
  stage.wait(SECOND);
  stage.until("a second is over", || connection(&desk) == Connection::Again);
  stage.reach(Reach::Older("0.3.0".to_owned()));
  stage.until("it still works", || connection(&desk) == gone);

  stage.settle();
  stage.reach(Reach::Works);
  stage.settle();
  assert_eq!(connection(&desk), gone);
  stage.wait(SECOND * 3);
  is_there(&stage, &desk);
}

#[test]
fn known_does_not_start_a_runner_over_and_over() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  for _ in 0..2 {
    comes_back(&stage, &desk, || stage.crash());
  }
  stage.wait(SECOND * 9);
  let follows = stage.asked(follow).len();
  stage.crash();
  stage.until("it is gone", || matches!(connection(&desk), Connection::Gone { .. }));
  stage.settle();
  assert_eq!(stage.asked(follow).len(), follows);
  desk.known.try_again();
  is_there(&stage, &desk);

  for _ in 0..4 {
    comes_back(&stage, &desk, || stage.crash());
    stage.wait(SECOND * 6);
    stage.settle();
  }
  assert_eq!(connection(&desk), Connection::There);
}

#[test]
fn known_ends_what_was_asked_with_a_sentence_and_asks_nothing_twice() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let is_rename = |ask: &Ask| matches!(ask, Ask::Rename { .. });
  let _held = stage.holds(is_rename);
  let asking = {
    let known = desk.known.clone();
    let title = "Another".to_owned();
    let ask = Ask::Rename { chat: CSV, title };
    stage.runtime().spawn(async move { known.ask(ask).await })
  };
  let renamed = || stage.asked(|ask| is_rename(ask).then_some(())).len();
  stage.until("it was asked", || renamed() == 1);
  comes_back(&stage, &desk, || stage.crash());
  let refused = stage.block_on(asking).unwrap().unwrap_err();
  assert_eq!(refused.told.sentence, "The runner, which does the work, has stopped.");
  stage.settle();
  assert_eq!(renamed(), 1);
}

#[test]
fn known_opens_web_pages_and_nothing_else() {
  let stage = Stage::drawn();
  let _desk = stage.desk();
  for page in [
    "file:///C:/Windows/System32/calc.exe",
    "https://example.com/sign-in",
    "ms-settings:privacy",
    "http://127.0.0.1:8080/",
  ] {
    stage.tells(&News::SignInAt {
      page: Url::parse(page).unwrap(),
      to: SignInTo::Account("codex".to_owned()),
    });
  }
  stage.settle();
  assert_eq!(stage.shown(), ["https://example.com/sign-in", "http://127.0.0.1:8080/"]);
}

#[test]
fn known_opens_no_page_that_would_come_back_to_the_wrong_computer() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let page = "https://example.com/?redirect_uri=http%3A%2F%2Flocalhost%3A1455%2F";
    world.sign_in_page = Some(Url::parse(page).unwrap());
  });
  stage.is_on("workshop");
  let desk = stage.desk();
  let to = SignInTo::Account("codex-work".to_owned());
  desk.known.sign_in(to.clone());
  let refused = || desk.known.sign_in_of(&to).and_then(|own| own.refused);
  stage.until("it says why", || refused().is_some());
  stage.settle();
  assert!(refused().unwrap().told.sentence.contains("on workshop itself"));
  assert_eq!(stage.shown(), [""; 0]);
}

#[test]
fn known_says_at_once_that_it_shows_no_pages_to_agents() {
  let stage = Stage::drawn();
  stage.web().is_removed(true);
  let _desk = stage.desk();
  stage.tells(&News::InPage {
    call: 7,
    chat: CSV,
    who: who("Codex"),
    turn: Some(12),
    page: None,
    does: Does::List,
  });
  let answers = || {
    stage.asked(|ask| match ask {
      Ask::PageSays { call, answer } => Some((*call, answer.clone())),
      _ => None,
    })
  };
  stage.until("it has said so", || !answers().is_empty());
  assert_eq!(answers(), [(7, Err(WhyNot::NoPages))]);
}

#[test]
fn known_goes_with_its_window() {
  for how in [Reach::Works, Reach::Fails("no".to_owned())] {
    let stage = Stage::drawn();
    let desk = stage.desk();
    open(&stage, &desk, ROUTES);
    let _held = stage.holds(|ask| matches!(ask, Ask::Standing(_)));
    desk.known.standing(NORTHWIND);
    desk.known.sign_in(SignInTo::Account(NORTHWIND.to_owned()));
    stage.until("the browser shows the page", || !stage.shown().is_empty());
    if how != Reach::Works {
      stage.reach(how);
      stage.crash();
      stage.until("it is gone", || matches!(connection(&desk), Connection::Gone { .. }));
    }
    stage.settle();
    let settings = Arc::downgrade(&desk.known.settings().get_untracked());
    drop(desk);
    stage.until("nothing of the window is left", || settings.strong_count() == 0);
  }
}

#[test]
fn known_lets_the_last_of_it_arrive_when_the_window_is_closed() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.known.sign_in(SignInTo::Account(NORTHWIND.to_owned()));
  stage.until("the browser shows the page", || !stage.shown().is_empty());
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Stop(_)));
  let known = desk.known.clone();
  desk
    .known
    .shown()
    .get_untracked()
    .draft
    .text
    .set("Written last".to_owned());
  desk.spawn(async move {
    let stopped = known.ask(Ask::Stop(CSV)).await;
    assert_eq!(stopped, Ok(Reply::Done));
  });
  let leaving = {
    let known = desk.known.clone();
    stage.runtime().spawn(async move { known.leave().await })
  };
  stage.until("it is asked", || {
    !stage.asked(|ask| matches!(ask, Ask::Stop(_)).then_some(())).is_empty()
  });
  stage.settle();
  assert!(!leaving.is_finished());
  held.go();
  stage.block_on(leaving).unwrap();
  let remembered = stage.world(|world| world.remembered.clone()).unwrap();
  assert!(remembered.to_string().contains("Written last"), "{remembered}");
}
