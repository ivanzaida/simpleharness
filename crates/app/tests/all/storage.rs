use std::mem::discriminant;
use std::time::Duration;

use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::storage::{Stands, Storage, Target};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::theme::{Space, Type};

use crate::support::scene::{CSV, DUPLICATES, LINKS, PARSER, SEARCH, stands};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::window::Window;

const FROM: &str = r"D:\apps\simpleharness\data";
const TO: &str = r"E:\simpleharness\data";
const MEGABYTES: u64 = 1_000_000;

fn idle() -> Stage {
  let stage = Stage::drawn();
  stage.change(|world| {
    world.storage = Some(Storage {
      folder: FROM.into(),
      size: Some(640 * MEGABYTES),
      stands: Stands::AtRest,
    });
    world.room_there = Some(Target {
      folder: TO.into(),
      free: 347_000 * MEGABYTES,
      size: 640 * MEGABYTES,
    });
  });
  for chat in [CSV, PARSER] {
    stage.chat(chat, |chat| {
      stands(chat, Now::Idle, Some(Outcome::Done));
      chat.tasks.clear();
    });
  }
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

fn stores(stage: &Stage, to: Stands) {
  stage.change(|world| world.stores(to));
}

fn general(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  screen
}

fn moves(stage: &Stage) -> Vec<(String, bool)> {
  stage.asked(|ask| match ask {
    Ask::MoveData { to, stops_everything } => Some((to.clone(), *stops_everything)),
    _ => None,
  })
}

fn asked(stage: &Stage, which: &Ask) -> usize {
  let is_it = |ask: &Ask| discriminant(ask) == discriminant(which);
  stage.asked(|ask| is_it(ask).then_some(())).len()
}

fn is_open(screen: &Screen, which: impl Fn(&Dialog) -> bool) -> bool {
  let open = screen.desk.dialogs.all().get_untracked();
  open.iter().any(|opened| which(opened.dialog()))
}

fn chooses<'s>(stage: &'s Stage) -> Screen<'s> {
  stage.picks(r"E:\");
  let mut screen = general(stage);
  screen.click("move-data");
  screen.awaits("Move app data?");
  screen.settle();
  screen
}

#[test]
fn storage_says_where_the_data_are_and_counts_them_only_when_somebody_looks() {
  let stage = idle();
  stage.change(|world| world.storage.as_mut().unwrap().size = None);
  let screen = Screen::on(&stage);
  assert_eq!(asked(&stage, &Ask::CountData), 0);
  drop(screen);
  let mut screen = general(&stage);
  assert_eq!(asked(&stage, &Ask::CountData), 1);
  assert!(screen.shows(&format!("Chats, settings, sign-ins and cache in {FROM}")));
  stage.change(|world| world.storage.as_mut().unwrap().size = Some(640 * MEGABYTES));
  screen.awaits(&format!("Chats, settings, sign-ins and cache. 640 MB in {FROM}"));
  screen.settle();
  screen.scroll("move-data", 2000.0);
  screen.settle();
  screen.picture("storage-general");
}

#[test]
fn storage_is_not_shown_where_nothing_can_be_moved() {
  let stage = Stage::drawn();
  let mut screen = general(&stage);
  assert!(!screen.is_there("move-data") && !screen.shows("Storage"));
}

#[test]
fn storage_shows_the_whole_path_before_anything_happens() {
  let stage = idle();
  let mut screen = chooses(&stage);
  for shown in [FROM, TO, "640 MB", "347 GB free"] {
    assert!(screen.shows(shown), "{shown}");
  }
  screen.picture("storage-move");
  screen.click("move-cancel");
  screen.settle();
  assert!(moves(&stage).is_empty() && screen.desk.dialogs.all().get_untracked().is_empty());

  let mut screen = chooses(&stage);
  screen.click("move-begin");
  screen.until("it is asked", |_| moves(&stage) == [(TO.to_owned(), false)]);
}

#[test]
fn storage_shows_paths_whole_that_differ_only_at_their_end() {
  let unbroken = "SailingsOfTheLastTenYearsFromEveryHarbourAlongTheCoastWithoutASingleSpaceBetweenThem";
  let same = format!(r"H:\Backups of the harbour office\{unbroken}\Programs\Timetables");
  let (from, to) = (format!(r"{same}\before\data"), format!(r"{same}\after\data"));
  let stage = idle();
  stage.change(|world| {
    world.storage.as_mut().unwrap().folder = from.clone();
    world.room_there.as_mut().unwrap().folder = to.clone();
  });
  let mut screen = chooses(&stage);
  assert!(screen.text("move-from").contains(&from) && screen.text("move-to").contains(&to));
  let paths = ["move-from", "move-to"].map(|id| screen.bounds(id));
  let line = Type::Label.wrapped_line();
  for path in paths {
    assert!(path.height > 4.0 * line, "{path:?}");
  }
  assert!(paths[0].y + paths[0].height <= paths[1].y);
  assert_eq!(screen.sticks_out_of("move"), [""; 0]);
  assert!(screen.in_view("move-begin"));
  screen.picture("storage-move-long-paths");
}

#[test]
fn storage_says_why_a_folder_will_not_do() {
  let stage = idle();
  stage.change(|world| world.room_there = None);
  stage.picks(r"Z:\");
  let mut screen = general(&stage);
  screen.click("move-data");
  screen.awaits(r"Z:\ is on a network drive.");
  screen.settle();
  screen.scroll("move-data", 2000.0);
  screen.settle();
  screen.picture("storage-refused");
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
}

fn all_reasons_of_core() -> Vec<Told> {
  let folder = r"H:\Backups of the harbour office\Sailings of the last ten years\Programs\Timetables";
  let why = "Access is denied. (os error 5)";
  vec![
    told!("storage.network", folder),
    told!("storage.not_a_folder", folder),
    told!("storage.leads_elsewhere", folder),
    told!("storage.not_private", folder),
    told!("storage.same", folder),
    told!("storage.inside", folder),
    told!("storage.in_project", project = folder),
    told!("storage.in_trusted", folder),
    told!("storage.other_copy", folder),
    told!("storage.not_empty", folder),
    told!("storage.not_writable", folder, why),
    told!("storage.not_read", file = folder, why),
    told!("storage.no_room", folder),
  ]
}

fn refuses_folders(stage: &Stage, why: &Told) {
  let refusal = Refusal {
    kind: FailureKind::Other,
    told: why.clone(),
  };
  stage.obeys();
  stage.answers(move |ask| matches!(ask, Ask::LookAtFolder(_)).then(|| Err(refusal.clone())));
}

fn brings_button_to(screen: &mut Screen, top: f32) {
  let now = screen.bounds("move-data").y;
  screen.scroll("move-data", now - top);
  screen.settle();
}

fn view_of_the_page(screen: &mut Screen, height: u32) -> (f32, f32) {
  let top = screen.bounds("settings-page").y - Space::Section.px();
  (top, height as f32 - Space::Sm.px())
}

#[track_caller]
fn is_seen_whole(screen: &mut Screen, id: &str, view: (f32, f32)) {
  let bounds = screen.bounds(id);
  let (top, bottom) = (bounds.y, bounds.y + bounds.height);
  assert!(
    bounds.height > 0.0 && top >= view.0 - 0.5 && bottom <= view.1 + 0.5,
    "`{id}` is at {top} to {bottom}, and {view:?} is seen"
  );
}

#[test]
fn storage_brings_into_sight_why_a_folder_will_not_do() {
  for size in [SIZE, (720, 480)] {
    let stage = idle();
    let mut screen = general(&stage);
    screen.resize(size.0, size.1);
    screen.settle();
    let view = view_of_the_page(&mut screen, size.1);
    // Nothing is chosen, and the button keeps the focus.
    screen.click("move-data");
    screen.settle();
    let height = screen.bounds("move-data").height;
    for why in all_reasons_of_core() {
      for (top, is_in_sight) in [
        (view.1 - height, true),
        (view.1 + 200.0, false),
        (view.0 - 200.0, false),
      ] {
        brings_button_to(&mut screen, top);
        // All of the large window shows more than there is below the button.
        if size != SIZE {
          assert_eq!(screen.in_view("move-data"), is_in_sight, "the button at {top}");
        }
        refuses_folders(&stage, &why);
        stage.picks(r"H:\");
        let looked = stage
          .asked(|ask| matches!(ask, Ask::LookAtFolder(_)).then_some(()))
          .len();
        screen.key("Enter");
        screen.until("the folder was looked at", |_| {
          stage
            .asked(|ask| matches!(ask, Ask::LookAtFolder(_)).then_some(()))
            .len()
            > looked
        });
        screen.awaits(&why.sentence);
        screen.settle();
        screen.wait(Duration::from_secs(1));
        is_seen_whole(&mut screen, "move-refused", view);
        is_seen_whole(&mut screen, "move-data", view);
        assert_eq!(screen.said("move-refused", "a11y_role").as_deref(), Some("alert"));
        assert_eq!(screen.focus().as_deref(), Some("move-data"));
      }
    }
    screen.picture(&format!("storage-refused-in-sight-{}", size.0));
  }
}

#[test]
fn storage_scrolls_no_further_than_to_why_a_folder_will_not_do() {
  let stage = idle();
  let mut screen = general(&stage);
  screen.resize(720, 480);
  screen.settle();
  let (_, bottom) = view_of_the_page(&mut screen, 480);
  stage.change(|world| world.room_there = None);
  screen.click("move-data");
  screen.settle();

  brings_button_to(&mut screen, 200.0);
  let before = screen.bounds("move-data").y;
  stage.picks(r"Z:\");
  screen.click("move-data");
  screen.awaits(r"Z:\ is on a network drive.");
  screen.settle();
  screen.wait(Duration::from_secs(1));
  assert_eq!(screen.bounds("move-data").y, before, "it was in sight already");

  let height = screen.bounds("move-data").height;
  brings_button_to(&mut screen, bottom - height);
  stage.picks(r"Y:\");
  screen.click("move-data");
  screen.awaits(r"Y:\ is on a network drive.");
  screen.settle();
  screen.wait(Duration::from_secs(1));
  let why = screen.bounds("move-refused");
  assert!((why.y + why.height - bottom).abs() < 1.0, "{why:?}");

  brings_button_to(&mut screen, 100.0);
  let before = screen.bounds("move-data").y;
  screen.wait(Duration::from_secs(1));
  assert_eq!(
    screen.bounds("move-data").y,
    before,
    "whoever scrolls on is not brought back"
  );
}

#[test]
fn storage_brings_it_into_sight_in_a_single_slow_frame_and_without_motion() {
  for is_reduced in [false, true] {
    let stage = idle();
    let mut screen = general(&stage);
    screen.resize(720, 480);
    if is_reduced {
      screen.reduce_motion();
    }
    screen.settle();
    let view = view_of_the_page(&mut screen, 480);
    stage.change(|world| world.room_there = None);
    screen.click("move-data");
    screen.settle();
    let height = screen.bounds("move-data").height;
    brings_button_to(&mut screen, view.1 - height);
    screen.frames_take(Duration::from_millis(400));
    stage.picks(r"Z:\");
    screen.click("move-data");
    screen.awaits(r"Z:\ is on a network drive.");
    screen.settle();
    is_seen_whole(&mut screen, "move-refused", view);
    is_seen_whole(&mut screen, "move-data", view);
  }
}

#[test]
fn storage_waits_for_agents_or_stops_them() {
  let stage = busy();
  let mut screen = chooses(&stage);
  screen.click("move-begin");
  screen.awaits("Move when these are done?");
  screen.settle();
  assert!(moves(&stage).is_empty());
  assert!(screen.shows("waits for you") && screen.shows("What you start meanwhile is waited for too."));
  screen.picture("storage-while-working");
  screen.click("move-when-done");
  screen.awaits(&format!("Moves to {TO} when all is done."));
  assert_eq!(moves(&stage), [(TO.to_owned(), false)]);

  screen.settle();
  screen.click("move-data");
  screen.awaits("Moving app data when these are done");
  screen.settle();
  screen.picture("storage-waits");
  screen.click("move-stop");
  screen.until("they are stopped", |_| {
    moves(&stage).last() == Some(&(TO.to_owned(), true))
  });

  screen.settle();
  screen.click("move-data");
  screen.awaits_id("move-take-back");
  screen.settle();
  screen.click("move-take-back");
  screen.awaits(&format!("640 MB in {FROM}"));
  assert_eq!(asked(&stage, &Ask::DoNotMove), 1);
}

#[test]
fn storage_closes_the_window_before_the_move_and_after_it() {
  for stands in [Stands::Begins, Stands::Over] {
    let stage = idle();
    let window = Window::new();
    let mut screen = Screen::with(&stage, window.handle());
    screen.settle();
    window.asked();
    stores(&stage, stands);
    screen.until("it is closed", |_| window.asked() > 0);
    // The runner that moves them takes the place of the one before while this window still leaves.
    stores(&stage, Stands::Moving { done: 0, total: 1 });
    screen.settle();
    screen.wait(Duration::from_secs(1));
    screen.settle();
    assert_eq!(stage.web().begins_again(), 0);
    assert_eq!(
      asked(&stage, &Ask::LeavesData),
      0,
      "its browser goes on until it has ended"
    );
  }
}

#[test]
fn storage_opens_no_browser_while_the_data_move() {
  let stage = idle();
  let mut screen = Screen::on(&stage);
  let total = 640 * MEGABYTES;
  stores(&stage, Stands::Moving { done: 0, total });
  screen.awaits("Moving app data");
  screen.settle();
  assert_eq!(
    (stage.web().ends(), asked(&stage, &Ask::LeavesData)),
    (0, 0),
    "the pages may still be drawn"
  );
  screen.wait(Duration::from_secs(1));
  screen.until("the browser has ended", |_| asked(&stage, &Ask::LeavesData) == 1);
  assert_eq!(stage.web().ends(), 1);
  let done = 214 * MEGABYTES;
  stores(&stage, Stands::Moving { done, total });
  screen.awaits("214 of 640 MB. simpleharness opens again by itself.");
  screen.settle();
  screen.picture("storage-moving");
  screen.key("Escape");
  screen.settle();
  assert!(is_open(&screen, |dialog| *dialog == Dialog::MovingData));
  screen.click("moving-cancel");
  screen.until("it is asked", |_| asked(&stage, &Ask::DoNotMove) == 1);
}

#[test]
fn storage_that_was_not_moved_is_said_once() {
  let stage = idle();
  let mut screen = Screen::on(&stage);
  stores(&stage, Stands::Moving { done: 0, total: 1 });
  screen.awaits("Moving app data");
  screen.settle();
  screen.wait(Duration::from_secs(1));
  screen.until("the browser has ended", |_| asked(&stage, &Ask::LeavesData) == 1);
  let why = Told::said("The drive is full.");
  stores(&stage, Stands::NotMoved { why });
  screen.awaits("App data wasn’t moved");
  screen.awaits("The drive is full.");
  screen.settle();
  assert!(!is_open(&screen, |dialog| *dialog == Dialog::MovingData));
  assert_eq!(asked(&stage, &Ask::SawNotMoved), 1);
  assert_eq!(stage.web().begins_again(), 1, "the browser can be used again");
  screen.picture("storage-not-moved");
  screen.click("not-moved-close");
  screen.settle();
  assert!(screen.desk.dialogs.all().get_untracked().is_empty());
}

#[test]
fn storage_that_is_not_there_can_be_looked_for_and_chosen() {
  let stage = idle();
  stage.reach(Reach::NoData(told!("data_folder.missing", folder = TO)));
  let mut screen = Screen::on(&stage);
  screen.awaits(&format!("The folder with your chats and settings isn’t there: {TO}"));
  assert!(screen.shows("Connect its drive and try again, or choose where the folder is now."));
  screen.settle();
  screen.picture("storage-not-there");

  stage.picks(r"F:\nothing");
  screen.click("runner-choose-folder");
  screen.awaits("No data here.");
  assert!(!stage.is_reached());
  stage.picks(TO);
  screen.settle();
  screen.click("runner-choose-folder");
  screen.until("it opens", |_| stage.is_reached());

  let stage = idle();
  stage.reach(Reach::NoData(told!("data_folder.missing", folder = TO)));
  let mut screen = Screen::on(&stage);
  screen.awaits_id("runner-choose-folder");
  stage.reach(Reach::Works);
  screen.settle();
  if screen.is_there("runner-try-again") {
    screen.click("runner-try-again");
  }
  screen.until("it opens", |_| stage.is_reached());
}
