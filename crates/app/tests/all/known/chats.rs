use std::time::{Duration, Instant};

use simpleharness::known::Opening;
use simpleharness::place::{Page, Place};
use simpleharness_link::chat::{ChatId, Entry, Next, What};
use simpleharness_link::messages::{Ask, News, Reply};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind};

use super::{Writes, go, new_chat, open, opened, said};
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CODEX, CSV, FERRY_TIMES, HEIC, PARSER, PHOTO_SORTER, ROUTES, attached, codex};
use crate::support::stage::Stage;
use crate::support::words;

fn entry(number: u64, text: &str) -> Next {
  Next::Entries(vec![Entry {
    thinking_since: None,
    number,
    at: scene::now(),
    what: What::Said(text.to_owned()),
    pictures: Vec::new(),
    planned_by: None,
    was_planned: false,
    command: None,
    device: None,
  }])
}

fn closed(ask: &Ask) -> Option<(ChatId, u64)> {
  match ask {
    Ask::Close { chat, look } => Some((*chat, *look)),
    _ => None,
  }
}

#[test]
fn known_chat_is_there_once_it_has_what_it_was_opened_with() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let news = stage.holds_news();
  let chat = go(&stage, &desk, ROUTES);
  stage.until("it is asked for", || !stage.asked(opened).is_empty());
  stage.settle();
  assert_eq!(chat.opening.get_untracked(), Opening::Reading);
  assert_eq!(said(&chat), [""; 0]);
  news.go();
  stage.until("it is there", || chat.opening.get_untracked() == Opening::There);
  assert_eq!(said(&chat).len(), 1);
}

#[test]
fn known_chat_passes_over_what_an_earlier_look_brings() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let (_, _, first) = stage.asked(opened)[0];
  open(&stage, &desk, HEIC);
  open(&stage, &desk, ROUTES);
  let (_, _, now) = *stage.asked(opened).last().unwrap();
  let (last, before) = (stage.world(|world| world.chat(ROUTES).unwrap().last()), said(&chat));

  let next = |look, next| News::Next {
    chat: ROUTES,
    look,
    next,
  };
  stage.tells(&next(first, entry(last + 1, "of before")));
  stage.tells(&News::Lost {
    chat: ROUTES,
    look: first,
    why: Told::said("of before"),
  });
  stage.settle();
  assert_eq!(
    (said(&chat), chat.opening.get_untracked()),
    (before.clone(), Opening::There)
  );
  stage.tells(&next(now, entry(last + 1, "of now")));
  stage.until("it is there", || said(&chat).len() == before.len() + 1);
}

#[test]
fn known_chat_is_shown_without_what_somebody_went_back_behind() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let before = said(&chat);
  stage.chat(ROUTES, |chat| chat.said("one"));
  let one = stage.world(|world| world.chat(ROUTES).unwrap().last());
  stage.chat(ROUTES, |chat| chat.said("two"));
  stage.until("both are there", || said(&chat).len() == before.len() + 2);
  open(&stage, &desk, HEIC);
  stage.chat(ROUTES, |chat| chat.goes_back(one));
  let chat = open(&stage, &desk, ROUTES);
  stage.until("they are gone", || said(&chat) == before);

  stage.chat(ROUTES, |chat| chat.said("three"));
  let three = stage.world(|world| world.chat(ROUTES).unwrap().last());
  stage.until("the next one is there", || said(&chat).len() == before.len() + 1);
  stage.chat(ROUTES, |chat| chat.goes_back(three));
  stage.until("it is gone as well", || said(&chat) == before);
  assert_eq!(chat.opening.get_untracked(), Opening::There);
}

#[test]
fn known_chat_does_not_wait_for_what_is_gone_since_it_was_opened() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let mine = open(&stage, &desk, ROUTES);
  let before = said(&mine);
  let last = stage.world(|world| world.chat(ROUTES).unwrap().last());
  stage.chat(ROUTES, |chat| chat.said("mine"));
  stage.until("it is there", || said(&mine).len() == before.len() + 1);
  open(&stage, &desk, HEIC);

  // From here on the test itself tells what is in a chat.
  let runner_has = last + 100;
  stage.answers(move |ask| opened(ask).map(|_| Ok(Reply::Opened(runner_has))));
  let tells = |chat, next| {
    let (_, _, look) = *stage.asked(opened).last().unwrap();
    stage.tells(&News::Next { chat, look, next });
    stage.settle();
  };
  let goes = |chat| {
    let asked = stage.asked(opened).len();
    let shown = go(&stage, &desk, chat);
    stage.until("it is asked for", || stage.asked(opened).len() > asked);
    shown
  };

  let chat = goes(CSV);
  tells(CSV, entry(5, "kept"));
  tells(CSV, entry(50, "gone"));
  assert_eq!(chat.opening.get_untracked(), Opening::Reading);
  tells(CSV, Next::Back(20));
  assert_eq!(chat.opening.get_untracked(), Opening::There);
  assert_eq!(said(&chat), ["kept"]);

  // The reply and the news come on two ways.
  let reply = stage.holds_replies(|ask| opened(ask).is_some());
  let chat = goes(PARSER);
  tells(PARSER, entry(20, "kept"));
  tells(PARSER, Next::Back(20));
  assert_eq!(chat.opening.get_untracked(), Opening::Reading);
  reply.go();
  stage.until("it is there", || chat.opening.get_untracked() == Opening::There);
  assert_eq!(said(&chat), ["kept"]);

  // First of all it is only about what was here, and a crash of the runner says the same.
  let chat = goes(ROUTES);
  tells(ROUTES, Next::Back(last));
  assert_eq!(said(&chat).len(), before.len() + 1);
  tells(ROUTES, Next::Back(last));
  assert_eq!(said(&chat), before);
}

#[test]
fn known_chat_that_cannot_be_read_says_why_and_is_opened_again() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.refuses(|ask| opened(ask).is_some(), "The chat `5` cannot be read.");
  let chat = go(&stage, &desk, ROUTES);
  let says = |why: &str| match chat.opening.get_untracked() {
    Opening::Lost { why: told } => *words().told(&told) == *why,
    _ => false,
  };
  stage.until("it says so", || says("The chat 5 cannot be read."));
  stage.obeys();
  open(&stage, &desk, HEIC);
  open(&stage, &desk, ROUTES);
  let before = said(&chat);
  assert_eq!(before.len(), 1);

  let (_, _, look) = *stage.asked(opened).last().unwrap();
  let why = Told::said("The disk `D` is full.");
  stage.tells(&News::Lost {
    chat: ROUTES,
    look,
    why,
  });
  stage.until("it says so again", || says("The disk D is full."));
  assert_eq!(said(&chat), before);
  open(&stage, &desk, HEIC);
  open(&stage, &desk, ROUTES);
}

#[test]
fn known_chat_that_is_left_is_closed_and_there_at_once_when_one_comes_back() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let (before, last) = (said(&chat), stage.world(|world| world.chat(ROUTES).unwrap().last()));
  let (_, _, look) = stage.asked(opened)[0];
  open(&stage, &desk, HEIC);
  stage.until("it is closed", || stage.asked(closed) == [(ROUTES, look)]);
  stage.chat(ROUTES, |chat| chat.said("Meanwhile"));
  stage.settle();
  assert_eq!(said(&chat), before);

  let news = stage.holds_news();
  let again = go(&stage, &desk, ROUTES);
  assert!(again == chat && again.opening.get_untracked() == Opening::There);
  assert_eq!(said(&again), before);
  stage.until("only the rest is asked for", || {
    stage.asked(opened).last().map(|(chat, after, _)| (*chat, *after)) == Some((ROUTES, last))
  });
  news.go();
  stage.until("the rest is there", || said(&chat).len() == before.len() + 1);

  desk.places.go(Place::Settings(Page::General));
  stage.settle();
  assert_eq!(stage.asked(closed).len(), 2, "behind the settings it stays open");
}

#[test]
fn known_chats_are_forgotten_after_ten_but_not_what_was_written_in_them() {
  let stage = Stage::drawn();
  stage.change(|world| {
    let more = (20..32).map(|id| {
      let mut chat = Conversation::new(id, FERRY_TIMES, "One of many", scene::now());
      chat.said("Hello");
      chat
    });
    world.chats.extend(more);
  });
  let desk = stage.desk();
  let first = open(&stage, &desk, 20);
  first.draft.text.set("Not sent yet".to_owned());
  first.draft.pictures.set([attached()].into());
  let second = open(&stage, &desk, 21);
  for id in 22..31 {
    open(&stage, &desk, id);
  }
  assert!(open(&stage, &desk, 20) == first, "ten are kept");
  for id in 21..32 {
    open(&stage, &desk, id);
  }
  stage.forget_asked();
  let again = open(&stage, &desk, 20);
  assert!(again != first);
  assert_eq!(again.draft.text.get_untracked(), "Not sent yet");
  assert_eq!(*again.draft.pictures.get_untracked(), [attached()]);
  assert_eq!(said(&again), ["Hello"]);
  let again = open(&stage, &desk, 22);
  assert_eq!(said(&again), ["Hello"]);
  let looked: Vec<_> = stage
    .asked(opened)
    .into_iter()
    .map(|(id, after, _)| (id, after > 0))
    .collect();
  assert_eq!(looked, [(20, false), (22, true)]);
  assert!(open(&stage, &desk, 21) != second);
}

#[test]
fn known_chat_takes_together_what_comes_together() {
  let stage = Stage::drawn();
  stage.chat(ROUTES, |chat| {
    (0..5000).for_each(|number| chat.said(&format!("Message {number}")));
  });
  let desk = stage.desk();
  let news = stage.holds_news();
  let chat = go(&stage, &desk, ROUTES);
  let writes = {
    let (lines, opening) = (chat.lines.clone(), chat.opening.clone());
    let lines = Writes::of(move || lines.with(|_| ()));
    let opening = Writes::of(move || opening.with(|_| ()));
    move || (lines.take(), opening.take())
  };
  news.go();
  stage.until("it is there", || chat.opening.get_untracked() == Opening::There);
  stage.settle();
  assert_eq!((said(&chat).len(), writes()), (5001, (1, 1)));

  stage.chat(ROUTES, |chat| {
    (0..5000).for_each(|number| chat.said(&format!("Later {number}")));
  });
  stage.until("they are there", || said(&chat).len() == 10_001);
  stage.settle();
  assert_eq!(writes(), (1, 0));
}

#[test]
fn known_chat_is_written_at_most_sixty_times_a_second() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  let lines = chat.lines.clone();
  let writes = Writes::of(move || lines.with(|_| ()));
  let began = Instant::now();
  for number in 0..2000 {
    stage.chat(ROUTES, |chat| chat.said(&format!("Piece {number}")));
  }
  stage.until("all are there", || said(&chat).len() == 2001);
  let most = began.elapsed().as_millis() / 16 + 1;
  let writes = writes.take() as u128;
  assert!(
    (1..=most).contains(&writes),
    "{writes} times, and {most} would be enough"
  );
}

#[test]
fn known_chat_that_is_deleted_is_left_and_forgotten() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  open(&stage, &desk, HEIC);
  open(&stage, &desk, ROUTES);
  stage.forget_asked();
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != ROUTES));
  stage.until("the one before is shown", || {
    desk.known.shown().get_untracked().number.get_untracked() == Some(HEIC)
  });
  stage.settle();
  assert_eq!(desk.known.chats().get_untracked().len(), 6);
  let looked: Vec<ChatId> = stage.asked(opened).into_iter().map(|(chat, ..)| chat).collect();
  assert_eq!(looked, [HEIC]);
}

fn around(ask: &Ask) -> Option<String> {
  match ask {
    Ask::Surroundings(project) => Some(project.clone()),
    _ => None,
  }
}

#[test]
fn known_chat_asks_what_is_around_it() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.settle();
  stage.forget_asked();
  let chat = open(&stage, &desk, ROUTES);
  let is_on = |branch: &str| {
    let around = chat.surroundings.get_untracked();
    around.is_some_and(|around| around.branch.as_deref() == Some(branch))
  };
  stage.until("they are there", || is_on("main"));
  assert_eq!(stage.asked(around), [FERRY_TIMES]);

  let switch = |branch: &str| {
    stage.change(|world| {
      let own = world.surroundings.get_mut(FERRY_TIMES).unwrap();
      own.branch = Some(branch.to_owned());
    });
  };
  switch("winter");
  stage.chat(ROUTES, |chat| {
    chat.said("Go on");
    chat.begins(&codex());
  });
  stage.settle();
  assert_eq!(stage.asked(around).len(), 1, "nothing has ended");
  stage.chat(ROUTES, |chat| chat.ends(Ended::Done));
  stage.until("they are asked for again", || is_on("winter"));
  assert_eq!(stage.asked(around).len(), 2);

  switch("summer");
  desk.places.in_front().set(false);
  stage.settle();
  assert_eq!(stage.asked(around).len(), 2);
  desk.places.in_front().set(true);
  stage.until("and once more", || is_on("summer"));
  assert_eq!(stage.asked(around).len(), 3);

  let other = new_chat(&desk);
  other.project.set(Some(PHOTO_SORTER.to_owned()));
  open(&stage, &desk, HEIC);
  assert_eq!(stage.asked(around).last().map(String::as_str), Some(PHOTO_SORTER));
}

#[test]
fn known_chat_asks_again_for_an_account_that_broke_a_turn_off() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  desk.known.standing(CODEX);
  desk.known.models(CODEX);
  let asked = || {
    let standings = stage.asked(|ask| matches!(ask, Ask::Standing(id) if id == CODEX).then_some(()));
    let models = stage.asked(|ask| matches!(ask, Ask::Models(id) if id == CODEX).then_some(()));
    (standings.len(), models.len())
  };
  let fails = |kind| {
    stage.wait(Duration::from_millis(1));
    stage.chat(ROUTES, |chat| {
      chat.said("Go on");
      chat.begins(&codex());
      chat.ends(Ended::Failed(Failure {
        kind,
        told: Told::said("It failed."),
      }));
    });
  };
  open(&stage, &desk, ROUTES);
  stage.settle();
  assert_eq!(asked(), (1, 1));
  fails(FailureKind::Other);
  stage.settle();
  assert_eq!(asked(), (1, 1));
  fails(FailureKind::SignedOut);
  stage.until("both are asked again", || asked() == (2, 2));

  open(&stage, &desk, HEIC);
  fails(FailureKind::SignedOut);
  stage.settle();
  assert_eq!(asked(), (2, 2), "nobody has read it yet");
  open(&stage, &desk, ROUTES);
  stage.until("it is read now", || asked() == (3, 3));
}
