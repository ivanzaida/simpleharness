use std::time::Duration;

use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::messages::Ask;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Changed, Offer, Release, Stands, Update};

use crate::support::scene::{CSV, DUPLICATES, LINKS, PARSER, SEARCH, stands, time};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::window::Window;

const NOTES: &str = "Steps between two answers are one line, which opens on a click.\n\nAn agent that thinks says so, and \
                     shows its thoughts if it tells them.\n\nLinks in your own messages open.";
const STEPS: &str = "## New\n\n- Steps between two answers are one line, which opens on a click.\n\n## Fixed\n\n- “Open \
                     folder” opens the folder in front of the window.";
const SEARCHES: &str = "## Better\n\n- A chat of 500 steps scrolls without a stutter.\n- Search in a chat opens the line \
                        that holds what it found.";
const MONITOR: &str = "## Fixed\n\n- The window comes back on the right monitor after a restart.\n- An account that was \
                       signed out is found again at once.";
const REFUSED: &str = "The place where updates come from cannot be reached now. Try again later.";
const VERSION: &str = "1.1.0";
const SECOND: Duration = Duration::from_secs(1);

fn update(stage: &Stage, change: impl FnOnce(&mut Update)) {
  stage.change(|world| change(&mut world.update));
}

fn offer(notes: &str) -> Option<Offer> {
  Some(Offer {
    version: "1.1.0".to_owned(),
    notes: notes.to_owned(),
  })
}

fn idle() -> Stage {
  let stage = Stage::drawn();
  for chat in [CSV, PARSER] {
    stage.chat(chat, |chat| {
      stands(chat, Now::Idle, Some(Outcome::Done));
      chat.tasks.clear();
    });
  }
  update(&stage, |update| update.offer = offer(NOTES));
  stage
}

fn busy() -> Stage {
  let stage = idle();
  stage.chat(PARSER, |chat| stands(chat, Now::Waiting, None));
  for chat in [CSV, DUPLICATES, LINKS, SEARCH] {
    stage.chat(chat, |chat| stands(chat, Now::Working, None));
  }
  stage
}

fn updates(stage: &Stage) -> Vec<bool> {
  stage.asked(|ask| match ask {
    Ask::Update {
      version,
      stops_everything,
      goes_without_way_back,
    } => {
      let is_said = stage.world(|world| world.update.no_way_back.is_some());
      assert_eq!(*goes_without_way_back, is_said);
      let offered = stage.world(|world| world.update.offer.as_ref().map(|offer| offer.version.clone()));
      assert_eq!(Some(version), offered.as_ref());
      Some(*stops_everything)
    }
    _ => None,
  })
}

fn waits() -> Dialog {
  Dialog::UpdateWaits {
    version: VERSION.into(),
  }
}

fn clicks(screen: &mut Screen, id: &str) {
  screen.click(id);
  screen.settle();
}

fn is_open(screen: &Screen, dialog: &Dialog) -> bool {
  let open = screen.desk.dialogs.all().get_untracked();
  open.iter().any(|opened| opened.dialog() == dialog)
}

fn changed(releases: &[(&str, Option<&str>, &str)]) -> Changed {
  let releases = releases.iter().map(|(version, day, notes)| Release {
    version: (*version).to_owned(),
    published: day.map(|day| time(&format!("{day} 12:00"))),
    notes: (*notes).to_owned(),
  });
  let releases: Vec<_> = releases.collect();
  Changed {
    from: "1.0.0".to_owned(),
    to: releases[0].version.clone(),
    releases,
    is_cut: false,
    is_seen: false,
  }
}

#[test]
fn updates_are_offered_in_one_line_and_nothing_happens_by_itself() {
  let stage = idle();
  update(&stage, |update| update.offer = None);
  let mut screen = Screen::on(&stage);
  assert!(!screen.is_there("sidebar-update"));
  update(&stage, |update| update.offer = offer(NOTES));
  screen.awaits_id("sidebar-update");
  assert!(screen.text("sidebar-update").contains("Update to 1.1.0"));
  screen.settle();
  screen.picture("update-offered");
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
  clicks(&mut screen, "sidebar-update");
  assert!(screen.shows("simpleharness 1.1.0"));
  assert!(screen.shows("Links in your own messages open."));
  assert!(screen.shows("You have 1.0.0. The window closes for a moment"));
  screen.picture("update-what-is-new");
  clicks(&mut screen, "update-later");
  assert!(!is_open(&screen, &Dialog::Update) && screen.is_there("sidebar-update"));
  assert!(updates(&stage).is_empty());
  clicks(&mut screen, "sidebar-update");
  screen.wait(SECOND);
  clicks(&mut screen, "update-begin");
  screen.until("it is downloaded", |screen| {
    screen.text("sidebar-update").contains("Downloading 1.1.0")
  });
  assert_eq!(updates(&stage), [false]);
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
}

#[test]
fn updates_are_told_of_in_words_that_open_and_load_nothing() {
  let stage = idle();
  let notes = "A [link](https://harbour.example/a) and ![a ferry](https://harbour.example/f.png), <b>bold</b>.";
  update(&stage, |update| update.offer = offer(notes));
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  assert!(screen.shows("A link and a ferry, <b>bold</b>."), "{}", screen.texts());
  screen.click_text("A link and a ferry, <b>bold</b>.");
  screen.settle();
  assert!(is_open(&screen, &Dialog::Update));
  assert!(!screen.texts().contains("harbour.example"));
  update(&stage, |update| update.offer = offer(" \n"));
  screen.awaits("Nothing was written about this version.");
  update(&stage, |update| update.offer = None);
  screen.until("there is nothing to ask any more", |screen| {
    !is_open(screen, &Dialog::Update)
  });
}

#[test]
fn updates_say_which_chats_they_wait_for() {
  let stage = busy();
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  clicks(&mut screen, "update-begin");
  assert!(
    updates(&stage).is_empty(),
    "somebody has to say what is to become of the chats"
  );
  assert!(screen.shows("Update when these are done?"));
  assert!(screen.shows("waits for you") && screen.shows("Show more"));
  screen.picture("update-while-working");
  clicks(&mut screen, "update-when-done");
  screen.until("it is under way", |screen| {
    screen.desk.dialogs.all().get_untracked().is_empty() && screen.text("sidebar-update").contains("Downloading")
  });
  assert_eq!(updates(&stage), [false]);

  update(&stage, |update| {
    update.stands = Stands::WhenDone {
      version: VERSION.into(),
    }
  });
  screen.until("it waits", |screen| {
    screen.text("sidebar-update").contains("Updates when all is done")
  });
  clicks(&mut screen, "sidebar-update");
  assert!(screen.shows("Updating to 1.1.0") && screen.shows("waits for you"));
  screen.picture("update-waits");
  clicks(&mut screen, "update-keep");
  assert!(!is_open(&screen, &waits()));
  assert_eq!(
    stage.world(|world| world.update.stands.clone()),
    Stands::WhenDone {
      version: VERSION.into()
    }
  );

  screen.wait(SECOND);
  clicks(&mut screen, "sidebar-update");
  clicks(&mut screen, "update-stop");
  screen.until("it is asked", |_| updates(&stage) == [false, true]);

  screen.wait(SECOND);
  clicks(&mut screen, "sidebar-update");
  clicks(&mut screen, "update-take-back");
  screen.until("it is taken back", |screen| {
    screen.text("sidebar-update").contains("Update to 1.1.0")
  });
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
}

#[test]
fn updates_say_before_the_yes_that_there_is_no_way_back() {
  const SAYS: &str = "There is no package of 1.0.0 on this computer to go back to. If the new version does not start, look for \
                      an older one at https://harbour.example/versions.";
  for stage in [idle(), busy()] {
    let mut screen = Screen::on(&stage);
    clicks(&mut screen, "sidebar-update");
    assert!(!screen.shows("to go back to"));
    update(&stage, |update| {
      update.no_way_back = Some("https://harbour.example/versions".to_owned());
    });
    screen.awaits(SAYS);
    screen.settle();
    screen.picture("update-no-way-back");
    clicks(&mut screen, "update-begin");
    if is_open(&screen, &waits()) {
      assert!(screen.shows(SAYS));
      clicks(&mut screen, "update-when-done");
    }
    screen.until("it is asked for", |_| updates(&stage) == [false]);
  }
}

#[test]
fn updates_that_wait_say_so_when_nobody_works_any_more() {
  let stage = busy();
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  clicks(&mut screen, "update-begin");
  for chat in [PARSER, CSV, DUPLICATES, LINKS, SEARCH] {
    stage.chat(chat, |chat| stands(chat, Now::Idle, Some(Outcome::Done)));
  }
  screen.awaits("No agent works any more.");
  assert!(!screen.is_there("update-stop"));
  clicks(&mut screen, "update-when-done");
  assert_eq!(updates(&stage), [false]);
}

#[test]
fn updates_that_fail_say_why_and_can_be_tried_again() {
  let stage = idle();
  update(&stage, |update| {
    update.stands = Stands::NotInstalled {
      version: "1.1.0".to_owned(),
      why: Told::new("update.damaged", []),
    }
  });
  let mut screen = Screen::on(&stage);
  assert!(screen.text("sidebar-update").contains("1.1.0 wasn’t installed"));
  screen.settle();
  screen.picture("update-not-installed-line");
  clicks(&mut screen, "sidebar-update");
  assert!(screen.shows("The new version has arrived damaged, so it was not started."));
  assert!(screen.shows("You still have 1.0.0."));
  screen.picture("update-not-installed");
  stage.refuses(|ask| matches!(ask, Ask::Update { .. }), REFUSED);
  clicks(&mut screen, "update-begin");
  screen.awaits(REFUSED);
  assert!(is_open(&screen, &Dialog::Update));
  stage.obeys();
  screen.wait(SECOND);
  clicks(&mut screen, "update-begin");
  screen.until("it begins anew", |screen| {
    screen.text("sidebar-update").contains("Downloading")
  });
  assert_eq!(updates(&stage), [false, false]);
}

#[test]
fn updates_that_give_way_to_a_newer_version_ask_about_that_one() {
  let stage = idle();
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  update(&stage, |update| {
    let why = [("newer", "1.2.0".into()), ("version", "1.1.0".into())];
    update.stands = Stands::NotInstalled {
      version: "1.1.0".to_owned(),
      why: Told::new("update.newer_came", why),
    };
    update.offer = Some(Offer {
      version: "1.2.0".to_owned(),
      notes: "Chats have a memory.".to_owned(),
    });
  });
  screen.awaits("Version 1.2.0 came out meanwhile, so 1.1.0 was not installed.");
  assert!(screen.shows("Chats have a memory."));
  screen.picture("update-gave-way");
  clicks(&mut screen, "update-begin");
  screen.until("it is asked for", |_| updates(&stage) == [false]);
}

#[test]
fn updates_question_about_the_chats_holds_for_no_other_version() {
  let stage = busy();
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  clicks(&mut screen, "update-begin");
  assert!(is_open(&screen, &waits()));
  update(&stage, |update| {
    update.offer = Some(Offer {
      version: "1.2.0".to_owned(),
      notes: String::new(),
    });
  });
  screen.until("nobody has read what is new in that one", |screen| {
    !is_open(screen, &waits())
  });
  assert!(updates(&stage).is_empty());

  // It can also have come between the click and the question.
  screen.desk.dialogs.open(waits());
  screen.until("it asks about none", |screen| !is_open(screen, &waits()));
  assert!(!screen.is_there("update-when-done") && updates(&stage).is_empty());
}

#[test]
fn updates_that_were_withdrawn_can_be_tried_again_and_taken_back() {
  let stage = busy();
  update(&stage, |update| {
    update.offer = None;
    update.stands = Stands::NotInstalled {
      version: VERSION.into(),
      why: Told::new("update.withdrawn", [("version", VERSION.into())]),
    };
  });
  let mut screen = Screen::on(&stage);
  for stands in [
    Stands::Downloading {
      version: VERSION.into(),
    },
    Stands::WhenDone {
      version: VERSION.into(),
    },
  ] {
    update(&stage, |update| update.stands = stands);
    screen.until("it is under way", |screen| {
      !screen.text("sidebar-update").contains("wasn’t installed")
    });
    screen.wait(SECOND);
    clicks(&mut screen, "sidebar-update");
    assert!(screen.shows("Updating to 1.1.0"));
    clicks(&mut screen, "update-take-back");
    screen.until("it is taken back", |screen| !screen.is_there("sidebar-update"));
    assert_eq!(stage.world(|world| world.update.stands.clone()), Stands::AtRest);
    update(&stage, |update| {
      update.stands = Stands::NotInstalled {
        version: VERSION.into(),
        why: Told::new("update.withdrawn", [("version", VERSION.into())]),
      };
    });
    screen.awaits("1.1.0 wasn’t installed");
  }
}

#[test]
fn updates_close_the_window_without_a_question_once_they_are_installed() {
  let (stage, window) = (busy(), Window::new());
  let mut screen = Screen::with(&stage, window.handle());
  update(&stage, |update| {
    update.stands = Stands::Downloading {
      version: VERSION.into(),
    }
  });
  screen.settle();
  window.asked();
  update(&stage, |update| {
    update.stands = Stands::Installing {
      version: VERSION.into(),
    }
  });
  screen.until("it is closed", |_| window.asked() == 1);
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
}

#[test]
fn updates_show_once_by_themselves_what_has_changed() {
  let stage = Stage::drawn();
  update(&stage, |update| {
    update.version = "1.0.3".to_owned();
    update.changed = Some(changed(&[
      ("1.0.3", Some("2026-01-14"), STEPS),
      ("1.0.2", Some("2026-01-08"), SEARCHES),
      ("1.0.1", Some("2025-12-02"), MONITOR),
    ]));
  });
  let mut screen = Screen::on(&stage);
  screen.awaits("Updated from 1.0.0 to 1.0.3");
  screen.settle();
  let texts = screen.texts();
  let places = [
    "1.0.3",
    "14 January",
    "New",
    "1.0.2",
    "8 January",
    "Better",
    "1.0.1",
    "2 December 2025",
  ];
  let mut at = texts.find("Updated from").unwrap() + "Updated from 1.0.0 to 1.0.3".len();
  for place in places {
    at += texts[at..]
      .find(place)
      .unwrap_or_else(|| panic!("no {place} there: {texts}"));
  }
  screen.picture("update-what-changed");
  clicks(&mut screen, "what-changed-close");
  assert!(!is_open(&screen, &Dialog::WhatChanged));
  assert!(stage.world(|world| world.update.changed.as_ref().unwrap().is_seen));

  let mut another = Screen::on(&stage);
  another.settle();
  assert!(!is_open(&another, &Dialog::WhatChanged));
  another.desk.places.go(Place::Settings(Page::General));
  another.settle();
  clicks(&mut another, "what-changed-again");
  assert!(another.shows("Updated from 1.0.0 to 1.0.3"));
}

#[test]
fn updates_of_one_version_show_it_without_its_number() {
  let stage = Stage::drawn();
  update(&stage, |update| {
    update.changed = Some(changed(&[("1.0.1", Some("2026-01-14"), STEPS)]));
  });
  let mut screen = Screen::on(&stage);
  screen.awaits("Updated to 1.0.1");
  screen.settle();
  assert!(!screen.shows("14 January"));
  screen.picture("update-what-changed-once");
}

#[test]
fn updates_are_looked_for_under_general_and_can_be_switched_off() {
  let stage = idle();
  update(&stage, |update| {
    (update.offer, update.looked) = (None, Some(time("2026-03-12 09:12")));
  });
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert!(screen.shows("Look for updates once a day") && screen.shows("Nothing about you, your chats or projects."));
  assert!(
    screen.shows("at 9:12. This is the newest version."),
    "{}",
    screen.texts()
  );
  screen.scroll("start-with", 4000.0);
  screen.settle();
  assert!(screen.in_view("look-for-update"));
  screen.picture("update-settings");

  stage.refuses(|ask| matches!(ask, Ask::LookForUpdate), REFUSED);
  clicks(&mut screen, "look-for-update");
  screen.awaits(REFUSED);
  stage.obeys();
  screen.wait(SECOND);
  clicks(&mut screen, "look-for-update");
  screen.until("it is looked for", |screen| !screen.shows(REFUSED));
  update(&stage, |update| update.offer = offer(NOTES));
  screen.awaits("Version 1.1.0 is newer.");

  clicks(&mut screen, "looks-for-updates");
  screen.awaits("Nothing is looked for or sent while this is off.");
  assert!(!stage.world(|world| world.settings.general.looks_for_updates));
  let looks = || stage.asked(|ask| matches!(ask, Ask::LookForUpdate).then_some(())).len();
  let before = looks();
  screen.wait(SECOND);
  clicks(&mut screen, "look-for-update");
  assert_eq!(looks(), before);
}

#[test]
fn updates_are_not_looked_for_in_a_copy_without_an_installer() {
  let stage = Stage::drawn();
  update(&stage, |update| update.is_installed = false);
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert!(screen.shows("This copy did not come from the installer"));
  assert!(!screen.is_there("look-for-update"));
}

#[test]
fn updates_wait_for_a_runner_that_is_there() {
  let stage = idle();
  let mut screen = Screen::on(&stage);
  clicks(&mut screen, "sidebar-update");
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.settle();
  clicks(&mut screen, "update-begin");
  assert!(updates(&stage).is_empty());
}
