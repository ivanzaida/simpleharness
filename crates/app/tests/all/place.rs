//! Where the person is, what stands beside it, and what lies over it.

use simpleharness::place::{Dialog, Dialogs, NamedAt, OpenPane, Page, Pane, Place, Places, Renaming, Side};
use simpleharness_link::chat::ChatId;

use crate::support::scene::{self, CSV, HEIC, PARSER};
use crate::support::stage::Stage;

fn new() -> Place {
  Place::NewChat { project: None }
}

fn places(visits: &[ChatId]) -> Places {
  let places = Places::new(new());
  for chat in visits {
    places.go(Place::Chat(*chat));
  }
  places
}

fn now(places: &Places) -> Place {
  places.now().get_untracked()
}

#[test]
fn place_back_and_forward() {
  let places = places(&[1, 2]);
  assert!(places.leads().get_untracked().back && !places.leads().get_untracked().forward);
  places.back();
  assert_eq!(now(&places), Place::Chat(1));
  places.back();
  assert_eq!(now(&places), new());
  assert!(!places.leads().get_untracked().back);
  places.back();
  assert_eq!(now(&places), new());
  places.forward();
  places.forward();
  assert_eq!(now(&places), Place::Chat(2));

  // Whoever goes somewhere else on the way back does not come forward to where they were.
  places.back();
  places.go(Place::Settings(Page::General));
  assert!(!places.leads().get_untracked().forward);
  places.back();
  assert_eq!(now(&places), Place::Chat(1));
}

#[test]
fn place_that_is_shown_is_no_step() {
  let places = places(&[1, 1, 1]);
  places.back();
  assert_eq!(now(&places), new());
}

#[test]
fn place_that_is_gone_is_forgotten() {
  let gone = |place: &Place| *place == Place::Chat(2);
  let places = places(&[1, 2, 3, 2]);
  places.renaming().set(Some(Renaming {
    chat: 2,
    at: NamedAt::Sidebar,
  }));
  places.forget(gone);
  assert_eq!(now(&places), Place::Chat(3));
  assert_eq!(places.renaming().get_untracked(), None);
  places.back();
  assert_eq!(now(&places), Place::Chat(1));
  places.back();
  assert_eq!(now(&places), new());
  assert!(!places.leads().get_untracked().back);

  // With nothing before it a new chat is there.
  let only = Places::new(Place::Chat(2));
  only.forget(gone);
  assert_eq!(now(&only), new());
}

#[test]
fn place_of_what_is_gone_leaves_no_step_that_leads_nowhere() {
  let places = places(&[1, 2, 1]);
  places.forget(|place| *place == Place::Chat(2));
  assert_eq!(now(&places), Place::Chat(1));
  places.back();
  assert_eq!(now(&places), new());
}

#[test]
fn place_of_a_new_chat_becomes_that_of_the_chat() {
  let places = places(&[1]);
  places.go(new());
  places.becomes(&new(), &Place::Chat(4));
  assert_eq!(now(&places), Place::Chat(4));
  places.back();
  places.back();
  // The first new chat was another one.
  assert_eq!(now(&places), new());

  // It has begun while the person was elsewhere already.
  places.go(Place::Settings(Page::Agents));
  places.becomes(&new(), &Place::Chat(5));
  assert_eq!(now(&places), Place::Settings(Page::Agents));
  places.back();
  assert_eq!(now(&places), Place::Chat(5));
}

fn panes(side: &Side) -> Vec<Pane> {
  let panes = side.panes().get_untracked();
  panes.iter().map(|open| open.pane.clone()).collect()
}

const CHANGES: Pane = Pane::Changes { file: None };
const HELPERS: Pane = Pane::Helpers { helper: None };
const TASKS: Pane = Pane::Tasks { task: None };

#[test]
fn place_of_a_pane_is_taken_by_the_next() {
  let side = Side::default();
  side.open(CHANGES);
  side.open(HELPERS);
  assert_eq!(panes(&side), [HELPERS]);

  // One of its kind shows what was chosen now.
  side.open(Pane::Helpers { helper: Some(1) });
  assert_eq!(panes(&side), [Pane::Helpers { helper: Some(1) }]);
  assert!(side.is_open(&HELPERS));

  side.close(&HELPERS);
  assert!(panes(&side).is_empty());
}

#[test]
fn place_of_a_pinned_pane_is_its_own() {
  let side = Side::default();
  side.open(CHANGES);
  side.pin(&CHANGES, true);
  side.open(HELPERS);
  assert_eq!(panes(&side), [CHANGES, HELPERS]);
  side.open(TASKS);
  assert_eq!(panes(&side), [CHANGES, TASKS]);
  let pinned = OpenPane {
    pane: CHANGES,
    pinned: true,
  };
  assert_eq!(side.pinned(), [pinned]);

  // Two are all that fit.
  side.pin(&TASKS, true);
  side.open(HELPERS);
  assert_eq!(panes(&side), [CHANGES, HELPERS]);
}

#[test]
fn place_of_a_proposed_change_is_given_back() {
  let side = Side::default();
  side.open(CHANGES);
  let proposed = Pane::Proposed { question: 7 };
  side.open(proposed.clone());
  assert_eq!(panes(&side), std::slice::from_ref(&proposed));
  side.pin(&proposed, true);
  assert!(side.pinned().is_empty(), "it goes with its question");
  side.close(&proposed);
  assert_eq!(panes(&side), [CHANGES]);
}

#[test]
fn place_of_the_panes_is_that_of_each_chat() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.until("the chats are there", || desk.known.has_begun().get_untracked());
  desk.places.go(Place::Chat(CSV));
  desk.side.open(CHANGES);
  desk.side.pin(&CHANGES, true);
  desk.side.open(Pane::File {
    path: "src/import/csv.rs".to_owned(),
  });

  desk.places.go(Place::Chat(PARSER));
  assert_eq!(panes(&desk.side), [CHANGES], "what is pinned is there in every chat");
  desk.side.pin(&CHANGES, false);
  desk.side.close(&CHANGES);

  desk.places.go(Place::Settings(Page::General));
  desk.places.go(Place::Chat(CSV));
  let file = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  assert_eq!(panes(&desk.side), [file]);
}

#[test]
fn place_of_a_proposed_change_is_gone_with_its_question() {
  let stage = Stage::with(scene::world_with(scene::csv(scene::Far::Asked)));
  let desk = stage.desk();
  desk.places.go(Place::Chat(CSV));
  let asked = desk.known.shown().get_untracked().asked.clone();
  // The lines of a chat are not told yet by the ground, so the question is laid down here.
  desk.side.open(Pane::Proposed { question: 7 });
  asked.set(asked.get_untracked());
  assert!(panes(&desk.side).is_empty());
}

#[test]
fn place_of_one_dialog_is_taken_by_the_next() {
  let dialogs = Dialogs::default();
  dialogs.open(Dialog::Search);
  dialogs.open(Dialog::AddApi);
  let open = dialogs.all().get_untracked();
  assert_eq!(open.len(), 1);
  assert_eq!(open[0].dialog(), &Dialog::AddApi);

  // The question before the window is closed comes over it, and once.
  dialogs.open_over(Dialog::Closing);
  dialogs.open_over(Dialog::Closing);
  let open = dialogs.all().get_untracked();
  assert_eq!(open.len(), 2);
  dialogs.close(&open[1]);
  assert_eq!(dialogs.all().get_untracked()[0].dialog(), &Dialog::AddApi);
  dialogs.close(&open[1]);
  dialogs.close(&open[0]);
  assert!(!dialogs.is_open());
}

#[test]
fn place_of_a_chat_that_is_deleted_is_left() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.until("the chats are there", || desk.known.has_begun().get_untracked());
  desk.places.go(Place::Chat(HEIC));
  desk.places.go(Place::Chat(CSV));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  stage.until("the person is where they were before", || {
    now(&desk.places) == Place::Chat(HEIC)
  });
}
