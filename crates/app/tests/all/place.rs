use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::thread;

use lurq::core::{Effect, ElementRef};
use serde_json::json;
use simpleharness::place::{Dialog, Dialogs, NamedAt, Opened, Page, Pane, Place, Places, Renaming, Side};
use simpleharness_link::chat::ChatId;

use crate::support::scene::{self, CSV, FERRY_TIMES, HEIC, LINKS, NOTES_SITE, PARSER, PHOTO_SORTER};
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
fn place_after_a_chat_that_is_gone_is_a_chat_and_no_page_of_the_settings() {
  let gone = |place: &Place| *place == Place::Chat(2);
  let goes_through_the_settings = |places: &Places| {
    for page in [Page::General, Page::Agents] {
      places.go(Place::Settings(page));
    }
  };
  for (visits, before) in [(&[1, 3][..], Place::Chat(3)), (&[], new())] {
    let places = places(visits);
    goes_through_the_settings(&places);
    places.go(Place::Chat(2));
    places.forget(gone);
    assert_eq!(now(&places), before);
    assert_eq!(places.leads().get_untracked().back, !visits.is_empty());
  }

  let only_settings = Places::new(Place::Settings(Page::General));
  only_settings.go(Place::Chat(2));
  only_settings.forget(gone);
  assert_eq!(now(&only_settings), new());

  let elsewhere = places(&[1, 2]);
  goes_through_the_settings(&elsewhere);
  elsewhere.forget(gone);
  assert_eq!(now(&elsewhere), Place::Settings(Page::Agents), "the chat was not shown");
  elsewhere.back();
  elsewhere.back();
  assert_eq!(now(&elsewhere), Place::Chat(1));

  let project = || Place::Settings(Page::Project(PHOTO_SORTER.to_owned()));
  let of_settings = places(&[1]);
  of_settings.go(Place::Settings(Page::Agents));
  of_settings.go(project());
  of_settings.forget(|place| *place == project());
  assert_eq!(now(&of_settings), Place::Settings(Page::Agents));
}

#[test]
fn place_of_a_new_chat_becomes_that_of_the_chat() {
  let places = places(&[1]);
  places.go(new());
  places.becomes(&new(), &Place::Chat(4));
  assert_eq!(now(&places), Place::Chat(4));
  places.back();
  places.back();
  assert_eq!(now(&places), new(), "the first new chat was another one");

  places.go(Place::Settings(Page::Agents));
  places.becomes(&new(), &Place::Chat(5));
  assert_eq!(now(&places), Place::Settings(Page::Agents));
  places.back();
  assert_eq!(now(&places), Place::Chat(5));
}

#[test]
fn place_of_a_new_chat_is_in_the_project_one_was_in() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let new_in = |project: &str| Place::NewChat {
    project: Some(project.to_owned()),
  };
  let has_project = |project: &str| {
    let settings = desk.known.settings().get_untracked();
    settings.project(project).is_some()
  };
  let writes = || desk.places.message_box().get_untracked();
  let before = writes();
  desk.new_chat();
  assert_eq!((now(&desk.places), writes()), (new_in(FERRY_TIMES), before + 1));
  assert!(
    !desk.places.leads().get_untracked().back,
    "the first page was this one already"
  );

  for (chat, project, goes_through_the_settings) in [(HEIC, PHOTO_SORTER, false), (LINKS, NOTES_SITE, true)] {
    desk.places.go(Place::Chat(chat));
    if goes_through_the_settings {
      desk.places.go(Place::Settings(Page::General));
    }
    desk.new_chat();
    assert_eq!(now(&desk.places), new_in(project));
    let shown = desk.known.shown().get_untracked();
    assert_eq!(shown.number.get_untracked(), None);
    assert_eq!(shown.project.get_untracked().as_deref(), Some(project));
    desk.places.back();
    assert_ne!(now(&desk.places), new_in(project), "it is a step of its own");
  }

  desk.places.go(Place::Chat(LINKS));
  stage.change(|world| world.settings.projects.retain(|project| project.folder != NOTES_SITE));
  stage.until("the project is removed", || !has_project(NOTES_SITE));
  desk.new_chat();
  assert_eq!(now(&desk.places), new_in(FERRY_TIMES));

  desk.places.go(Place::Settings(Page::General));
  stage.change(|world| world.settings.projects.clear());
  stage.until("no project is there", || !has_project(FERRY_TIMES));
  let before = writes();
  desk.new_chat();
  assert_eq!((now(&desk.places), writes()), (Place::Settings(Page::General), before));
}

fn panes(side: &Side) -> Vec<Pane> {
  side.opened().get_untracked().tabs.to_vec()
}

fn front(side: &Side) -> Option<Pane> {
  side.opened().get_untracked().shown().cloned()
}

fn file(path: &str) -> Pane {
  Pane::File { path: path.to_owned() }
}

const CHANGES: Pane = Pane::Changes { file: None };
const HELPERS: Pane = Pane::Helpers { helper: None };
const TASKS: Pane = Pane::TASKS;

#[test]
fn place_of_what_is_opened_is_a_tab() {
  let side = Side::default();
  let (csv, readme) = (file("src/import/csv.rs"), file("README.md"));
  for pane in [CHANGES, HELPERS, csv.clone(), readme.clone()] {
    side.open(pane.clone());
    assert_eq!(front(&side), Some(pane));
  }
  assert_eq!(panes(&side), [CHANGES, HELPERS, csv.clone(), readme.clone()]);

  let one = Pane::Helpers { helper: Some(1) };
  side.open(one.clone());
  assert_eq!(panes(&side), [CHANGES, one.clone(), csv.clone(), readme.clone()]);
  assert!(side.is_open(&HELPERS) && side.shows(&one) && !side.shows(&HELPERS));
  assert!(!side.is_open(&CHANGES), "it is behind");
  side.open(csv.clone());
  assert_eq!(panes(&side), [CHANGES, one, csv.clone(), readme]);
  assert_eq!(front(&side), Some(csv));
}

#[test]
fn place_of_a_task_is_read_as_an_older_version_has_kept_it() {
  let read = |kept| serde_json::from_value::<Pane>(kept).unwrap();
  assert_eq!(read(json!({"Tasks": {"task": 3}})), Pane::of_task(3, None));
  assert_eq!(read(json!({"Tasks": {"task": null}})), TASKS);
  let pane = Pane::of_task(3, Some(40));
  assert_eq!(read(serde_json::to_value(&pane).unwrap()), pane);
}

#[test]
fn place_in_front_goes_to_the_tab_from_before() {
  let side = Side::default();
  for pane in [CHANGES, HELPERS, TASKS, Pane::Browser, HELPERS] {
    side.open(pane);
  }
  side.close(&TASKS);
  assert_eq!(front(&side), Some(HELPERS), "what is behind goes unnoticed");
  side.close(&HELPERS);
  assert_eq!(front(&side), Some(Pane::Browser));
  side.close(&Pane::Browser);
  assert_eq!(front(&side), Some(CHANGES));
  side.close(&CHANGES);
  assert!(panes(&side).is_empty() && !side.opened().get_untracked().is_open);
}

#[test]
fn place_that_is_put_away_comes_back_as_it_was() {
  let side = Side::default();
  for pane in [CHANGES, HELPERS, TASKS, HELPERS] {
    side.open(pane);
  }
  side.enlarge(true);
  let before = side.opened().get_untracked();
  side.put_away();
  assert_eq!(front(&side), None);
  assert!(!side.is_open(&HELPERS) && !side.large().get_untracked());
  assert_eq!(panes(&side), [CHANGES, HELPERS, TASKS]);
  side.bring_back();
  assert_eq!(side.opened().get_untracked(), before);
  assert!(side.large().get_untracked());

  side.put_away();
  side.open(CHANGES);
  assert_eq!(front(&side), Some(CHANGES));
  assert_eq!(panes(&side).len(), 3, "the others are still there");
  assert!(!side.large().get_untracked(), "another one was asked for");
}

#[test]
fn place_that_one_was_led_into_and_left_is_behind_as_before() {
  let from = ElementRef::new();
  let leaves = |side: &Side| side.leaves(&side.led().get_untracked().unwrap());
  let side = Side::default();
  for pane in [CHANGES, HELPERS, TASKS] {
    side.open(pane);
  }
  side.lead_into(HELPERS, &from);
  assert_eq!(front(&side), Some(HELPERS));
  leaves(&side);
  assert_eq!(front(&side), Some(TASKS));
  side.close(&TASKS);
  assert_eq!(front(&side), Some(HELPERS));

  let proposed = Pane::Proposed { question: 7 };
  let side = Side::default();
  for pane in [CHANGES, proposed.clone(), TASKS] {
    side.open(pane);
  }
  side.lead_into(proposed.clone(), &from);
  leaves(&side);
  side.close(&TASKS);
  assert_eq!(front(&side), Some(proposed));

  let side = Side::default();
  for pane in [CHANGES, HELPERS, TASKS] {
    side.open(pane);
  }
  side.put_away();
  side.lead_into(HELPERS, &from);
  leaves(&side);
  assert_eq!(front(&side), None);
  side.bring_back();
  assert_eq!(front(&side), Some(TASKS));
}

#[test]
fn place_can_be_open_without_a_tab() {
  let side = Side::default();
  side.bring_back();
  let opened = side.opened().get_untracked();
  assert!(opened.is_open && opened.tabs.is_empty() && opened.front().is_none());
  side.put_away();
  assert!(!side.opened().get_untracked().is_open);
}

#[test]
fn place_of_a_proposed_change_is_a_tab_that_is_not_kept() {
  let side = Side::default();
  let (first, next) = (Pane::Proposed { question: 7 }, Pane::Proposed { question: 9 });
  side.open(CHANGES);
  side.open(first.clone());
  assert_eq!(panes(&side), [CHANGES, first]);
  let kept = |side: &Side| serde_json::to_string(&side.kept().get_untracked().of_new_chats).unwrap();
  assert!(kept(&side).contains("Changes") && !kept(&side).contains("Proposed"));
  side.open(next.clone());
  assert_eq!(panes(&side), [CHANGES, next.clone()]);
  side.close(&next);
  assert_eq!(front(&side), Some(CHANGES));

  side.open(next.clone());
  side.open(HELPERS);
  assert_eq!(front(&side), Some(HELPERS));
  side.close(&HELPERS);
  assert_eq!(front(&side), Some(next.clone()));
  side.close(&CHANGES);
  side.close(&next);
  assert!(!side.opened().get_untracked().is_open);
}

#[test]
fn place_of_a_pane_is_large_until_the_last_one_is_closed() {
  let side = Side::default();
  let is_large = || side.large().get_untracked();
  side.enlarge(true);
  side.open(CHANGES);
  assert!(!is_large(), "there was none that could be large");
  side.enlarge(true);
  side.open(HELPERS);
  assert!(is_large());
  side.close(&HELPERS);
  assert!(is_large(), "another one is still open");
  side.close(&CHANGES);
  assert!(!is_large());
  side.open(TASKS);
  assert!(!is_large());
  side.enlarge(true);
  side.enlarge(false);
  assert!(!is_large());
}

#[test]
fn place_is_changed_by_its_readers() {
  let dialogs = Dialogs::default();
  let reads = dialogs.clone();
  let _closes = Effect::new(move || {
    let open = reads.all().get();
    for open in open.iter().filter(|open| *open.dialog() == Dialog::Search) {
      reads.close(open);
    }
  });
  dialogs.open(Dialog::Closing);
  dialogs.open_over(Dialog::Search);
  let open = dialogs.all().get_untracked();
  assert_eq!(open.len(), 1);
  assert_eq!(*open[0].dialog(), Dialog::Closing);
}

#[test]
fn place_is_shown_again_after_a_reader_has_failed() {
  let dialogs = Dialogs::default();
  let reads = dialogs.clone();
  let _fails = Effect::new(move || {
    let open = reads.all().get();
    assert!(open.iter().all(|open| *open.dialog() != Dialog::AddApi), "as it should");
  });
  let failed = panic::catch_unwind(AssertUnwindSafe(|| dialogs.open(Dialog::AddApi)));
  assert!(failed.is_err());
  dialogs.open(Dialog::Search);
  assert_eq!(dialogs.all().get_untracked()[0].dialog(), &Dialog::Search);
}

#[test]
fn place_is_changed_by_several_at_once() {
  let (places, side, dialogs) = (places(&[1]), Side::default(), Dialogs::default());
  thread::scope(|scope| {
    for number in 0..4 {
      let (places, side, dialogs) = (&places, &side, &dialogs);
      scope.spawn(move || {
        for round in 0..500 {
          places.go(Place::Chat(number * 1000 + round));
          places.back();
          places.forget(|place| *place == Place::Chat(number * 1000 + round));
          side.open(Pane::Proposed { question: number });
          side.close(&Pane::Proposed { question: number });
          dialogs.open_over(Dialog::DeleteChat { chat: number });
          for open in dialogs.all().get_untracked().iter() {
            dialogs.close(open);
          }
        }
        for open in dialogs.all().get_untracked().iter() {
          dialogs.close(open);
        }
      });
    }
  });
  assert!(!dialogs.is_open());
  assert!(panes(&side).is_empty());
  // Nothing of what was forgotten is left on the way back.
  while places.leads().get_untracked().back {
    places.back();
  }
  assert_eq!(now(&places), new());
}

#[test]
fn place_of_the_tabs_is_that_of_each_chat() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let side = desk.side.clone();
  stage.until("the chats are there", || desk.known.has_begun().get_untracked());
  let csv = file("src/import/csv.rs");
  desk.places.go(Place::Chat(CSV));
  side.open(CHANGES);
  side.open(csv.clone());
  side.open(CHANGES);

  desk.places.go(Place::Chat(PARSER));
  assert!(panes(&side).is_empty() && !side.opened().get_untracked().is_open);
  side.open(HELPERS);
  side.put_away();

  desk.places.go(Place::Settings(Page::General));
  desk.places.go(Place::Chat(CSV));
  assert_eq!(
    (panes(&side), front(&side)),
    (vec![CHANGES, csv.clone()], Some(CHANGES))
  );
  side.close(&CHANGES);
  assert_eq!(front(&side), Some(csv));

  desk.places.go(Place::Chat(PARSER));
  assert_eq!(
    (panes(&side), front(&side)),
    (vec![HELPERS], None),
    "it is put away here"
  );
}

#[test]
fn place_of_the_tabs_of_a_new_chat_goes_on_with_the_chat() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let side = desk.side.clone();
  desk.new_chat();
  side.open(Pane::Browser);
  let new = desk.known.shown().get_untracked();
  new.draft.text.set("Mend the last row".to_owned());
  new.send();
  stage.until("the chat has a number", || new.number.get_untracked().is_some());
  stage.settle();
  assert_eq!(front(&side), Some(Pane::Browser));
  let number = new.number.get_untracked().unwrap();
  assert!(side.kept().get_untracked().of_chats.contains_key(&number));

  desk.new_chat();
  assert!(panes(&side).is_empty(), "the next one is another");
  desk.places.go(Place::Chat(number));
  assert_eq!(front(&side), Some(Pane::Browser));
}

#[test]
fn place_of_a_proposed_change_is_gone_with_its_question() {
  let stage = Stage::with(scene::world_with(scene::csv(scene::Far::Asked)));
  let desk = stage.desk();
  desk.places.go(Place::Chat(CSV));
  let asked = desk.known.shown().get_untracked().asked.clone();
  desk.side.open(Pane::Proposed { question: 7 });
  // The ground tells no questions yet, so the news that there is none is made here.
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
fn place_of_a_closed_dialog_keeps_nothing_of_it() {
  let ways: [fn(&Dialogs, &Opened); 3] = [
    |dialogs, opened| dialogs.close(opened),
    |dialogs, _| dialogs.close_all(),
    |dialogs, _| dialogs.open(Dialog::Search),
  ];
  for renders_again in [false, true] {
    for closes in ways {
      let dialogs = Dialogs::default();
      dialogs.open(Dialog::DeepSeekKey);
      let opened = dialogs.all().get_untracked()[0].clone();
      let typed = Arc::new(());
      let kept = Arc::downgrade(&typed);
      let render = {
        let (dialogs, opened) = (dialogs.clone(), opened.clone());
        move || {
          let (dialogs, this, typed) = (dialogs.clone(), opened.clone(), typed.clone());
          opened.on_enter(move || {
            let _sent = &typed;
            dialogs.close(&this);
          });
        }
      };
      render();
      closes(&dialogs, &opened);
      if renders_again {
        render();
      }
      drop(render);
      assert_eq!(kept.strong_count(), 0);
    }
  }
}

#[test]
fn place_of_a_chat_that_is_deleted_is_left() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  stage.until("the chats are there", || desk.known.has_begun().get_untracked());
  desk.places.go(Place::Chat(HEIC));
  desk.places.go(Place::Chat(CSV));
  desk.side.open(file("src/import/csv.rs"));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  stage.until("the person is where they were before", || {
    now(&desk.places) == Place::Chat(HEIC)
  });
  stage.settle();
  let has_tabs = |chat| desk.side.kept().get_untracked().of_chats.contains_key(&chat);
  assert!(!has_tabs(CSV), "what its tabs hold goes with it");

  desk.side.open(file("src/main.rs"));
  desk.places.go(Place::Settings(Page::General));
  stage.settle();
  assert!(has_tabs(HEIC));
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != HEIC));
  stage.until("it is gone", || {
    let chats = desk.known.chats().get_untracked();
    chats.iter().all(|shown| shown.chat.id != HEIC)
  });
  stage.settle();
  assert!(!has_tabs(HEIC), "also behind the settings");
  desk.places.go(Place::Chat(PARSER));
  stage.settle();
  assert!(!has_tabs(HEIC), "and with the next chat they do not come back");
}
