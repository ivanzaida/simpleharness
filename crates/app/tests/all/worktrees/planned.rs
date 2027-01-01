use simpleharness::place::Place;
use simpleharness_link::chat::ChatId;
use simpleharness_link::later::{Every, Times};
use simpleharness_link::messages::{Ask, Reply, TakenOut};
use simpleharness_ui::presses::DOUBLE;

use super::{FULL, SECOND, TEXT, chooses, in_a_new_chat, is_being_made, number, says, sends, shown};
use crate::support::later::with;
use crate::support::scene::{CSV, FERRY_TIMES, claude, time};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::world::refusal;

const LOG: &str = "Look at the log of the nightly import.";
const SECOND_WORDS: &str = "And say why.";

fn begins_with_a_planned_one(screen: &mut Screen<'_>) -> ChatId {
  chooses(screen, "in-worktree");
  screen.click("message-text");
  screen.write(LOG);
  screen.settle();
  screen.click("message-later");
  screen.awaits_id("message-later-menu");
  screen.settle();
  screen.click("message-later-hour");
  number(screen)
}

#[track_caller]
fn row(screen: &mut Screen<'_>, words: &str) -> String {
  let mut found = None;
  screen.until(&format!("a row says “{words}”"), |screen| {
    let rows = screen.ids("waiting-").into_iter();
    let mut rows = rows.filter(|id| id["waiting-".len()..].bytes().all(|byte| byte.is_ascii_digit()));
    found = rows.find(|id| says(screen, id).contains(words));
    found.is_some()
  });
  found.unwrap()
}

fn is_given_up(stage: &Stage) -> bool {
  let gone = stage.asked(|ask| matches!(ask, Ask::TakeOut { .. } | Ask::Delete(_)).then_some(()));
  !gone.is_empty()
}

fn planned(stage: &Stage, chat: ChatId) -> usize {
  stage.world(|world| world.chat(chat).unwrap().numbers_of_the_planned().len())
}

fn fails(stage: &Stage, _: &mut Screen<'_>, chat: ChatId) {
  stage.change(|world| world.cannot_make_worktree(chat, Some(refusal(FULL))));
}

fn stops(_: &Stage, screen: &mut Screen<'_>, _: ChatId) {
  screen.click("message-stop");
}

#[test]
fn worktrees_a_message_that_was_missed_waits_in_its_row() {
  for every in [None, Some(Every::Day)] {
    let stage = Stage::drawn();
    let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
    let chat = begins_with_a_planned_one(&mut screen);
    screen.open(CSV);
    stage.chat(chat, |chat| {
      let first = chat.numbers_of_the_planned()[0];
      chat.loses_planned(first);
      let taken = TakenOut {
        message: simpleharness_link::chat::Message {
          text: LOG.to_owned(),
          images: Vec::new(),
          command: None,
          device: None,
        },
        with: with(&claude()),
        times: None,
      };
      let times = Times {
        next: time("2026-03-12 09:00"),
        every,
        clock: "09:00".to_owned(),
        end: None,
      };
      let number = chat.is_planned(taken, claude(), times, None);
      chat.is_missed(number);
    });
    screen.open(chat);
    let missed = row(&mut screen, "was for today at 9:00, not sent");
    screen.wait(SECOND);
    assert!(!is_given_up(&stage), "{every:?}");
    assert_eq!(planned(&stage, chat), usize::from(every.is_some()));
    assert_eq!(shown(&screen).number.get_untracked(), Some(chat));
    assert_eq!(screen.value("message-text"), "");
    assert!(screen.is_there(&format!("{missed}-send")));
    if every.is_some() {
      row(&mut screen, "every day at 9:00, next tomorrow");
      screen.picture("worktree-message-missed");
    }
  }
}

#[test]
fn worktrees_a_planned_message_stays_beside_one_that_comes_to_nothing() {
  type Ends = fn(&Stage, &mut Screen<'_>, ChatId);
  for (ends, why) in [(fails as Ends, Some(FULL)), (stops as Ends, None)] {
    let stage = Stage::drawn();
    let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
    let chat = begins_with_a_planned_one(&mut screen);
    let own = row(&mut screen, LOG);
    sends(&mut screen, TEXT);
    is_being_made(&mut screen);
    ends(&stage, &mut screen, chat);
    let not_sent = row(&mut screen, "not sent");
    screen.wait(SECOND);
    assert!(says(&screen, &not_sent).starts_with(TEXT));
    assert!(!is_given_up(&stage));
    assert_eq!(planned(&stage, chat), 1);
    assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(chat));
    let (arrow, line) = (screen.bounds(&format!("{not_sent}-send")), screen.bounds(&not_sent));
    screen.hover_at(arrow.x - 20.0, line.center().1);
    screen.wait(SECOND);
    assert_eq!(why.is_some_and(|why| screen.shows(why)), why.is_some());

    let planned: u64 = own["waiting-".len()..].parse().unwrap();
    let held = stage.holds_replies(move |ask| matches!(ask, Ask::TakeOut { waiting, .. } if *waiting == planned));
    screen.click(&format!("{own}-remove"));
    screen.until("the chat tells it first", |screen| !screen.is_there(&own));
    stage.rests();
    screen.settle();
    held.go();
    screen.until("nothing is planned any more", |screen| {
      screen.value("message-text") == TEXT && shown(screen).number.get_untracked().is_none()
    });
    screen.until("the chat is deleted", |_| {
      stage.world(|world| world.chat(chat).is_none())
    });
  }
}

#[test]
fn worktrees_a_chat_stays_if_another_window_was_faster_with_one_of_its_messages() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  sends(&mut screen, SECOND_WORDS);
  let second = shown(&screen).waiting.get_untracked()[1].number;
  stage.answers(move |ask| match ask {
    Ask::TakeOut { waiting, .. } if *waiting == second => Some(Ok(Reply::TookOut(None))),
    _ => None,
  });
  fails(&stage, &mut screen, chat);
  screen.until("the words are back", |screen| screen.value("message-text") == TEXT);
  screen.wait(SECOND);
  assert!(screen.shows(FULL));
  assert_eq!(shown(&screen).number.get_untracked(), Some(chat));
  assert!(stage.world(|world| world.chat(chat).is_some()));
}

#[test]
fn worktrees_a_message_that_is_being_changed_keeps_its_chat() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  sends(&mut screen, SECOND_WORDS);
  let second = row(&mut screen, SECOND_WORDS);
  screen.wait(DOUBLE);
  screen.click(&format!("{second}-change"));
  screen.awaits_id("message-editing");
  fails(&stage, &mut screen, chat);
  row(&mut screen, "not sent");
  screen.wait(SECOND);
  assert_eq!(shown(&screen).number.get_untracked(), Some(chat));
  assert_eq!(screen.value("message-text"), SECOND_WORDS);
  screen.click("message-text");
  screen.key("Esc");
  screen.until("it is in its row again", |screen| {
    screen.value("message-text").is_empty() && screen.ids("waiting-").contains(&second)
  });
  screen.wait(SECOND);
  row(&mut screen, TEXT);
  assert!(says(&screen, &second).ends_with("not sent"));
  assert_eq!(shown(&screen).number.get_untracked(), Some(chat));
  let gone = stage.asked(|ask| matches!(ask, Ask::Delete(_)).then_some(()));
  assert!(gone.is_empty(), "the message was on its way back into its row");
}

#[test]
fn worktrees_the_only_message_can_be_changed_while_its_worktree_fails() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  sends(&mut screen, TEXT);
  let chat = is_being_made(&mut screen);
  let own = row(&mut screen, TEXT);
  screen.wait(DOUBLE);
  screen.click(&format!("{own}-change"));
  screen.awaits_id("message-editing");
  fails(&stage, &mut screen, chat);
  screen.wait(SECOND);
  screen.click("message-text");
  screen.key("Ctrl+A");
  screen.write(SECOND_WORDS);
  screen.key("Enter");
  is_being_made(&mut screen);
  fails(&stage, &mut screen, chat);
  screen.until("the words are back", |screen| {
    screen.value("message-text") == SECOND_WORDS && shown(screen).number.get_untracked().is_none()
  });
  assert_eq!(says(&screen, "under-box-works"), "New worktree");
}
