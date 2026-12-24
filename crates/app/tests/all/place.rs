use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::thread;

use lurq::core::Effect;
use simpleharness::place::{Dialog, Dialogs, NamedAt, OpenPane, Opened, Page, Pane, Place, Places, Renaming, Side};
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
fn place_of_a_proposed_change_belongs_to_the_next_pane() {
  let proposed = Pane::Proposed { question: 7 };
  let file = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  let side = Side::default();
  side.open(CHANGES);
  side.open(proposed.clone());
  side.open(file.clone());
  assert_eq!(panes(&side), std::slice::from_ref(&file));
  side.close(&proposed);
  assert_eq!(panes(&side), [file]);

  side.open(CHANGES);
  side.open(proposed.clone());
  side.open(CHANGES);
  assert_eq!(panes(&side), [CHANGES]);
}

#[test]
fn place_of_what_is_pinned_is_kept_below_a_proposed_change() {
  let proposed = Pane::Proposed { question: 7 };
  let side = Side::default();
  side.open(CHANGES);
  side.pin(&CHANGES, true);
  side.open(HELPERS);
  side.pin(&HELPERS, true);
  side.open(proposed.clone());
  assert_eq!(panes(&side), [CHANGES, proposed.clone()]);
  assert_eq!(side.pinned().len(), 2, "both are there after the next start");

  let one = Pane::Changes {
    file: Some("src/import/csv.rs".to_owned()),
  };
  side.open(one.clone());
  assert_eq!(panes(&side), [one.clone(), proposed.clone()]);
  assert!(side.is_open(&CHANGES) && side.shows(&one) && !side.shows(&CHANGES));
  side.close(&CHANGES);
  assert_eq!(panes(&side), [HELPERS, proposed.clone()]);
  side.pin(&HELPERS, false);
  assert_eq!(panes(&side), std::slice::from_ref(&proposed));
  side.close(&proposed);
  assert_eq!(panes(&side), [HELPERS]);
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
  assert!(!is_large());
  side.open(TASKS);
  assert!(!is_large());
  side.enlarge(true);
  side.enlarge(false);
  assert!(!is_large());
}

#[test]
fn place_of_a_pinned_file_is_in_its_project() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let side = desk.side.clone();
  let file = |path: &str| Pane::File { path: path.to_owned() };
  let (csv, readme) = (file("src/import/csv.rs"), file("README.md"));
  let new_in = |project: &str| Place::NewChat {
    project: Some(project.to_owned()),
  };
  let shown_in = |place: Place| {
    desk.places.go(place);
    panes(&side)
  };

  assert_eq!(shown_in(Place::Chat(CSV)), []);
  side.open(csv.clone());
  side.pin(&csv, true);
  side.open(HELPERS);
  assert_eq!(shown_in(Place::Chat(PARSER)), std::slice::from_ref(&csv));
  assert_eq!(shown_in(new_in(FERRY_TIMES)), std::slice::from_ref(&csv));
  assert_eq!(shown_in(new_in(PHOTO_SORTER)), [], "the same page, in another project");
  assert_eq!(shown_in(Place::Chat(HEIC)), []);
  side.open(readme.clone());
  side.pin(&readme, true);
  side.open(CHANGES);
  side.pin(&CHANGES, true);
  assert_eq!(shown_in(Place::Chat(PARSER)), [CHANGES, csv.clone()]);
  assert_eq!(shown_in(Place::Settings(Page::General)), [CHANGES, csv.clone()]);
  assert_eq!(shown_in(Place::Chat(HEIC)), [CHANGES, readme.clone()]);
  assert_eq!(side.pinned().len(), 1, "after the next start no file is open");

  desk.places.go(Place::Chat(CSV));
  assert_eq!(panes(&side), [CHANGES, csv.clone()]);
  side.pin(&csv, false);
  assert_eq!(shown_in(Place::Chat(PARSER)), [CHANGES], "it is no longer pinned");
  assert_eq!(shown_in(Place::Chat(CSV)), [CHANGES, csv]);
  assert_eq!(shown_in(new_in(PHOTO_SORTER)), [CHANGES, readme]);
}

#[test]
fn place_of_a_pinned_file_waits_until_there_is_room() {
  let stage = Stage::drawn();
  let desk = stage.desk();
  let side = desk.side.clone();
  let csv = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  desk.places.go(Place::Chat(CSV));
  side.open(csv.clone());
  side.pin(&csv, true);
  desk.places.go(Place::Chat(HEIC));
  for pane in [CHANGES, HELPERS] {
    side.open(pane.clone());
    side.pin(&pane, true);
  }
  desk.places.go(Place::Chat(CSV));
  assert_eq!(panes(&side), [CHANGES, HELPERS]);
  side.close(&CHANGES);
  desk.places.go(Place::Chat(PARSER));
  assert_eq!(panes(&side), [HELPERS, csv]);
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
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  stage.until("the person is where they were before", || {
    now(&desk.places) == Place::Chat(HEIC)
  });
}
