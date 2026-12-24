use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::core::Effect;
use serde_json::json;
use simpleharness::desk::Desk;
use simpleharness::known::OpenChat;
use simpleharness::place::Place;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, Outcome};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind};

use super::{Writes, closes, comes_back, hidden_window, is_there, listed, new_chat, open, page, said};
use crate::support::conversation::Conversation;
use crate::support::scene::{CODEX, FERRY_TIMES, HEIC, NOTES_SITE, ROUTES, attached, codex, picture};
use crate::support::stage::{Reach, Stage};
use crate::support::words;

const NONE: [Did; 0] = [];

#[derive(Debug, PartialEq)]
enum Did {
  Begin(Option<Mode>),
  Say(ChatId, String, usize),
  Mode(Mode),
  PutAway(bool),
  TryAgain,
  Stop,
  Delete(ChatId),
}

fn did(ask: &Ask) -> Option<Did> {
  Some(match ask {
    Ask::Begin { mode, .. } => Did::Begin(*mode),
    Ask::Say { chat, message, .. } => Did::Say(*chat, message.text.clone(), message.images.len()),
    Ask::Mode { mode, .. } => Did::Mode(*mode),
    Ask::PutAway { away, .. } => Did::PutAway(*away),
    Ask::TryAgain { .. } => Did::TryAgain,
    Ask::Stop(_) => Did::Stop,
    Ask::Delete(chat) => Did::Delete(*chat),
    _ => return None,
  })
}

fn is_say(ask: &Ask) -> bool {
  matches!(ask, Ask::Say { .. })
}

const FIRST: ChatId = 8;

fn astra() -> With {
  With {
    account: CODEX.to_owned(),
    model: Some("gpt-6.3-astra".to_owned()),
    effort: Some("low".to_owned()),
  }
}

fn written(desk: &Desk, with_picture: bool) -> OpenChat {
  let chat = new_chat(desk);
  chat.chosen.set(Some(astra()));
  chat.chosen_mode.set(Some(Mode::Read));
  chat.draft.text.set("Read the times".to_owned());
  if with_picture {
    chat.draft.pictures.set([attached()].into());
  }
  chat
}

#[track_caller]
fn is_as_written(chat: &OpenChat, pictures: usize) {
  assert_eq!(chat.draft.text.get_untracked(), "Read the times");
  assert_eq!(chat.draft.pictures.get_untracked().len(), pictures);
  assert_eq!((chat.chosen.get_untracked(), chat.mode()), (Some(astra()), Mode::Read));
}

#[track_caller]
fn is_a_new_chat_again(stage: &Stage, desk: &Desk, chat: &OpenChat, pictures: usize) {
  stage.until("it is over", || !chat.sending.get_untracked());
  stage.settle();
  assert!(desk.known.shown().get_untracked() == *chat);
  assert_eq!(chat.number.get_untracked(), None);
  assert_eq!(
    page(desk),
    Place::NewChat {
      project: Some(FERRY_TIMES.to_owned())
    }
  );
  assert!(chat.listed.get_untracked().is_none());
  assert_eq!(said(chat), [""; 0]);
  is_as_written(chat, pictures);
  assert_eq!(stage.asked(did).last(), Some(&Did::Delete(FIRST)));
  assert!(stage.world(|world| world.chat(FIRST).is_none()));
}

fn watches(desk: &Desk, id: ChatId) -> (Arc<AtomicBool>, Effect) {
  let (chats, was_shown) = (desk.known.chats().clone(), Arc::new(AtomicBool::new(false)));
  let watched = was_shown.clone();
  let watching = Effect::new(move || {
    let is_shown = chats.with(|chats| chats.iter().any(|shown| shown.chat.id == id));
    watched.fetch_or(is_shown, Ordering::Relaxed);
  });
  (was_shown, watching)
}

#[test]
fn known_begins_a_chat_with_its_first_message() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  let held = stage.holds(is_say);
  let identity = chat.identity;
  chat.send();
  chat.send();
  stage.until("it is said", || {
    stage.asked(did)
      == [
        Did::Begin(Some(Mode::Read)),
        Did::Say(FIRST, "Read the times".to_owned(), 0),
      ]
  });
  stage.settle();
  assert!(chat.sending.get_untracked());
  assert_eq!(page(&desk), Place::Chat(FIRST));
  let shown = desk.known.shown().get_untracked();
  assert!(shown == chat && shown.identity == identity);
  assert!(listed(&desk, FIRST).is_none(), "nobody knows yet whether it stays");
  is_as_written(&chat, 0);
  assert!(new_chat(&desk) != chat);
  desk.places.go(Place::Chat(FIRST));

  held.go();
  stage.until("it is taken", || !chat.sending.get_untracked());
  assert_eq!(chat.draft.text.get_untracked(), "");
  assert_eq!(chat.refused.get_untracked(), None);
  assert_eq!(*desk.known.remembered().used.get_untracked(), [astra()]);
  stage.until("it is among the others", || {
    listed(&desk, FIRST).is_some_and(|shown| shown.chat.mode == Mode::Read && shown.chat.now == Now::Working)
  });
  stage.until("one reads what was said", || said(&chat) == ["Read the times"]);
  assert_eq!(chat.goes_with(), Some(astra()));
  assert_eq!(stage.asked(did).len(), 2);
}

#[test]
fn known_takes_back_a_chat_whose_message_is_refused() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.settle();
  let chats = desk.known.chats().clone();
  let writes = Writes::of(move || chats.with(|_| ()));
  let chat = written(&desk, true);
  stage.refuses(is_say, "The `picture` cannot be sent.");
  chat.send();
  is_a_new_chat_again(&stage, &desk, &chat, 1);
  let refused = chat.refused.get_untracked().unwrap();
  assert_eq!(&*words().told(&refused.refusal.told), "The picture cannot be sent.");
  assert_eq!(writes.take(), 0, "it was never among the others");

  stage.obeys();
  chat.send();
  stage.until("the next try is taken", || {
    !chat.sending.get_untracked() && listed(&desk, FIRST + 1).is_some()
  });
  assert_eq!(chat.refused.get_untracked(), None);
  stage.until("one reads what was said", || said(&chat) == ["Read the times"]);
}

#[test]
fn known_deletes_with_the_next_start_a_chat_that_it_could_not_delete() {
  for is_written_in in [false, true] {
    let stage = Stage::drawn();
    let desk = stage.desk();
    let chat = written(&desk, false);
    stage.refuses(is_say, "No.");
    stage.refuses(|ask| matches!(ask, Ask::Delete(_)), "The disk is full.");
    chat.send();
    stage.until("it is to be deleted", || {
      stage.asked(did).last() == Some(&Did::Delete(FIRST))
    });
    stage.until("it is over", || !chat.sending.get_untracked());
    stage.settle();
    assert!(listed(&desk, FIRST).is_none());
    closes(&stage, desk);
    stage.obeys();
    if is_written_in {
      stage.chat(FIRST, |chat| {
        chat.said("From another window");
        chat.begins(&codex());
      });
    }

    let desk = stage.desk_of(hidden_window());
    let (was_shown, _watching) = watches(&desk, FIRST);
    is_there(&stage, &desk);
    stage.settle();
    let is_at_the_runner = stage.world(|world| world.chat(FIRST).is_some());
    assert_eq!(is_at_the_runner, is_written_in);
    assert_eq!(was_shown.load(Ordering::Relaxed), is_written_in);
    let draft = desk.known.shown().get_untracked().draft.text.get_untracked();
    assert_eq!(draft, "Read the times");
    closes(&stage, desk);
    let remembered = stage.world(|world| world.remembered.clone()).unwrap();
    assert_eq!(remembered["taken_back"], json!([]));
  }
}

#[test]
fn known_keeps_a_chat_that_cannot_begin() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.refuses(|ask| matches!(ask, Ask::Begin { .. }), "There is no such project.");
  let chat = written(&desk, false);
  chat.send();
  stage.until("it says why", || chat.refused.get_untracked().is_some());
  stage.until("it is over", || !chat.sending.get_untracked());
  assert_eq!(chat.number.get_untracked(), None);
  is_as_written(&chat, 0);
  assert_eq!(stage.asked(did), [Did::Begin(Some(Mode::Read))]);
}

#[test]
fn known_keeps_a_chat_whose_runner_has_not_answered() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, true);
  let held = stage.holds(is_say);
  chat.send();
  stage.until("it is said", || stage.asked(did).len() == 2);
  comes_back(&stage, &desk, || stage.crash());
  drop(held);
  stage.until("it is over", || !chat.sending.get_untracked());
  stage.settle();
  assert_eq!(page(&desk), Place::Chat(FIRST));
  assert!(listed(&desk, FIRST).is_some());
  assert_eq!(chat.draft.text.get_untracked(), "Read the times");
  let refused = chat.refused.get_untracked().unwrap();
  assert_eq!(
    refused.refusal.told.sentence,
    "The runner, which does the work, has stopped."
  );
  assert_eq!(stage.asked(did).len(), 2, "nothing is said twice");
}

#[test]
fn known_keeps_what_was_written_if_the_runner_gives_no_answer() {
  for is_done in [false, true] {
    let stage = Stage::drawn();
    let desk = stage.desk();
    let chat = written(&desk, true);
    match is_done {
      true => stage.breaks_once_done(is_say),
      false => stage.breaks(is_say),
    }
    chat.send();
    stage.until("it is over", || !chat.sending.get_untracked());
    stage.settle();
    assert_eq!(page(&desk), Place::Chat(FIRST));
    assert_eq!(!said(&chat).is_empty(), is_done);
    assert_eq!(chat.draft.text.get_untracked(), "Read the times");
    let refused = chat.refused.get_untracked().unwrap();
    assert_eq!(
      refused.refusal.told.sentence,
      "This PC has no answer to this: a fault in simpleharness kept it from answering."
    );
    assert_eq!(stage.asked(did).len(), 2, "nothing is said twice");
  }
}

fn is_begin(ask: &Ask) -> bool {
  matches!(ask, Ask::Begin { .. })
}

#[test]
fn known_leaves_no_empty_chat_if_the_runner_went_right_after_it_had_begun() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let of_others = [(9, NOTES_SITE), (10, FERRY_TIMES)].map(|(id, project)| Conversation::new(id, project, "", 0));
  let (was_shown, _watching) = watches(&desk, FIRST);
  let chat = written(&desk, false);
  let held = stage.holds_replies(is_begin);
  chat.send();
  stage.until("it has begun", || stage.world(|world| world.chat(FIRST).is_some()));
  stage.settle();
  comes_back(&stage, &desk, || {
    stage.reach(Reach::Waits);
    stage.crash();
    stage.change(|world| world.chats.extend(of_others));
    stage.reach(Reach::Works);
  });
  drop(held);
  stage.until("it is deleted", || stage.world(|world| world.chat(FIRST).is_none()));
  stage.until("it is over", || !chat.sending.get_untracked());
  stage.settle();
  assert!(!was_shown.load(Ordering::Relaxed));
  assert_eq!(stage.asked(did), [Did::Begin(Some(Mode::Read)), Did::Delete(FIRST)]);
  assert!(
    listed(&desk, 9).is_some() && listed(&desk, 10).is_some(),
    "those of another window stay"
  );
  assert!(desk.known.shown().get_untracked() == chat);
  is_as_written(&chat, 0);

  chat.send();
  stage.until("the next try is taken", || !chat.sending.get_untracked());
  let id = chat.number.get_untracked().unwrap();
  stage.until("it is among the others", || listed(&desk, id).is_some());
  stage.settle();
  assert_eq!(said(&chat), ["Read the times"]);
  assert!(!stage.asked(did).contains(&Did::Delete(id)));
}

#[test]
fn known_takes_a_message_back_while_its_pictures_are_prepared() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, true);
  let _held = stage.holds(is_say);
  chat.send();
  stage.until("it is said", || stage.asked(did).len() == 2);
  let images = |ask: &Ask| match ask {
    Ask::Say { message, .. } => Some(message.images.clone()),
    _ => None,
  };
  assert_eq!(stage.asked(images), [[picture()]]);
  chat.stop();
  is_a_new_chat_again(&stage, &desk, &chat, 1);
  assert_eq!(*chat.draft.pictures.get_untracked(), [attached()]);
  assert_eq!(chat.refused.get_untracked(), None, "the person knows why");
  assert_eq!(stage.asked(did)[2..], [Did::Stop, Did::Delete(FIRST)]);

  let old = open(&stage, &desk, ROUTES);
  old.draft.text.set("Look at this".to_owned());
  old.draft.pictures.set([attached()].into());
  stage.forget_asked();
  old.send();
  stage.until("it is said", || stage.asked(did).len() == 1);
  old.stop();
  stage.until("it is over", || !old.sending.get_untracked());
  stage.settle();
  assert_eq!(old.draft.text.get_untracked(), "Look at this");
  assert_eq!(old.draft.pictures.get_untracked().len(), 1);
  assert_eq!((page(&desk), said(&old).len()), (Place::Chat(ROUTES), 1));
}

#[test]
fn known_stops_the_turn_of_a_message_that_has_no_pictures() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  let held = stage.holds(is_say);
  chat.send();
  stage.until("it is said", || stage.asked(did).len() == 2);
  chat.stop();
  stage.until("it is stopped", || stage.asked(did).last() == Some(&Did::Stop));
  held.go();
  stage.until("it is over", || !chat.sending.get_untracked());
  assert_eq!(chat.draft.text.get_untracked(), "");
  assert_eq!(chat.refused.get_untracked(), None);
  stage.until("its turn is stopped", || {
    listed(&desk, FIRST).is_some_and(|shown| shown.chat.ended == Some(Outcome::Stopped))
  });
}

#[test]
fn known_says_nothing_that_was_taken_back_before() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  let held = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  chat.send();
  stage.until("it begins", || stage.asked(did).len() == 1);
  chat.stop();
  held.go();
  is_a_new_chat_again(&stage, &desk, &chat, 0);
  assert_eq!(stage.asked(did), [Did::Begin(Some(Mode::Read)), Did::Delete(FIRST)]);
}

#[test]
fn known_loses_nothing_if_another_new_chat_is_written_meanwhile() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  stage.refuses(is_say, "No.");
  let held = stage.holds(is_say);
  chat.send();
  stage.until("it is said", || stage.asked(did).len() == 2);
  let other = new_chat(&desk);
  other.draft.text.set("Something else".to_owned());
  held.go();
  stage.until("it is refused", || !chat.sending.get_untracked());
  stage.settle();
  assert!(new_chat(&desk) == other);
  assert_eq!(other.draft.text.get_untracked(), "Something else");
  assert!(listed(&desk, FIRST).is_some());
  assert!(open(&stage, &desk, FIRST) == chat);
  is_as_written(&chat, 0);
  assert_eq!(chat.refused.get_untracked().unwrap().refusal.told.sentence, "No.");
}

#[test]
fn known_puts_a_refused_chat_in_the_place_of_an_empty_new_one() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  stage.refuses(is_say, "No.");
  let held = stage.holds(is_say);
  chat.send();
  stage.until("it is said", || stage.asked(did).len() == 2);
  assert!(new_chat(&desk) != chat);
  held.go();
  stage.until("it is the new chat again", || {
    desk.known.shown().get_untracked() == chat
  });
  is_as_written(&chat, 0);
}

#[test]
fn known_says_the_first_message_in_the_mode_that_was_chosen_last() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = written(&desk, false);
  let held = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  chat.send();
  stage.until("it begins", || stage.asked(did).len() == 1);
  chat.chosen_mode.set(Some(Mode::Autopilot));
  held.go();
  stage.until("it is taken", || !chat.sending.get_untracked());
  let say = Did::Say(FIRST, "Read the times".to_owned(), 0);
  assert_eq!(stage.asked(did)[1..], [Did::Mode(Mode::Autopilot), say]);
}

#[test]
fn known_brings_an_archived_chat_back_before_anybody_works_in_it() {
  let stage = Stage::drawn();
  stage.chat(ROUTES, |chat| chat.listed.put_away = true);
  stage.chat(HEIC, |chat| {
    chat.said("Once more");
    chat.begins(&codex());
    chat.ends(Ended::Failed(Failure {
      kind: FailureKind::Other,
      told: Told::said("It failed."),
    }));
    chat.listed.put_away = true;
  });
  let desk = stage.desk();
  let chat = open(&stage, &desk, ROUTES);
  chat.draft.text.set("Go on".to_owned());
  chat.send();
  stage.until("it is taken", || !chat.sending.get_untracked());
  let say = Did::Say(ROUTES, "Go on".to_owned(), 0);
  assert_eq!(stage.asked(did), [Did::PutAway(false), say]);
  stage.until("it is back", || {
    listed(&desk, ROUTES).is_some_and(|shown| !shown.chat.put_away)
  });

  stage.forget_asked();
  let chat = open(&stage, &desk, HEIC);
  chat.chosen.set(Some(astra()));
  let refused = stage.holds_replies(|ask| matches!(ask, Ask::TryAgain { .. }));
  chat.try_again();
  chat.try_again();
  stage.until("it is tried", || {
    stage.asked(did) == [Did::PutAway(false), Did::TryAgain]
  });
  drop(refused);
  stage.until("one knows with what", || {
    let used = desk.known.remembered().used.get_untracked();
    used.first().is_some_and(|with| with.account == CODEX)
  });

  stage.forget_asked();
  stage.until("it is back", || {
    listed(&desk, HEIC).is_some_and(|shown| !shown.chat.put_away)
  });
  chat.try_again();
  stage.until("it says why not", || chat.refused.get_untracked().is_some());
  assert_eq!(stage.asked(did), [Did::TryAgain]);
}

#[test]
fn known_says_nothing_without_words_or_pictures() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let chat = new_chat(&desk);
  chat.draft.text.set(" \n".to_owned());
  chat.send();
  stage.settle();
  assert!(!chat.sending.get_untracked());
  assert_eq!(stage.asked(did), NONE);
}
