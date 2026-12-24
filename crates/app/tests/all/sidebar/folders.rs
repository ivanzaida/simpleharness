use simpleharness::errand::Errand;
use simpleharness::place::{Page, Place};
use simpleharness::projects;
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::Change;

use super::{chat, new_chat, page, project, says};
use crate::support::scene::{FERRY_TIMES, HEIC, PHOTO_SORTER};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::refusal;

const HARBOUR: &str = r"E:\code\harbour-map";
const DRIVE: &str = r"E:\";
const OWN: &str = r"C:\Users\Kim";

fn is(stage: &Stage, path: &str, kind: FolderKind) {
  let folder = Folder {
    path: path.to_owned(),
    kind,
  };
  stage.change(|world| world.folders.insert(path.to_owned(), Ok(folder)));
}

fn changes(stage: &Stage) -> Vec<Change> {
  stage.asked(|ask| match ask {
    Ask::Change(change) => Some(change.clone()),
    _ => None,
  })
}

fn looked_at(stage: &Stage) -> Vec<String> {
  stage.asked(|ask| match ask {
    Ask::Folder(path) => Some(path.clone()),
    _ => None,
  })
}

#[track_caller]
fn adds(changes: &[Change], expected: &[&str]) {
  let added: Vec<&str> = changes
    .iter()
    .map(|change| match change {
      Change::AddProject(folder) => folder.as_str(),
      other => panic!("{other:?}"),
    })
    .collect();
  assert_eq!(added, expected);
}

fn chooses(screen: &mut Screen, button: &str, path: &str) {
  screen.stage.picks(path);
  screen.click(button);
  screen.settle();
}

#[test]
fn sidebar_opens_a_new_chat_in_a_project_that_was_added() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  chooses(&mut screen, "sidebar-add", HARBOUR);
  assert_eq!(looked_at(&stage), [HARBOUR]);
  adds(&changes(&stage), &[HARBOUR]);
  assert_eq!(page(&screen), new_chat(HARBOUR));
  assert_eq!(says(&screen, &project(HARBOUR)), "harbour-map");
  assert!(screen.desk.places.leads().get_untracked().back);

  stage.forget_asked();
  screen.click("sidebar-add");
  screen.settle();
  assert!(
    looked_at(&stage).is_empty() && changes(&stage).is_empty(),
    "nobody has chosen"
  );
}

#[test]
fn sidebar_adds_the_first_project_without_a_step_back_to_nothing() {
  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.settle();
  chooses(&mut screen, "sidebar-add", HARBOUR);
  assert_eq!(page(&screen), new_chat(HARBOUR));
  assert!(!screen.desk.places.leads().get_untracked().back);
  assert!(screen.is_there(&project(HARBOUR)));
}

#[test]
fn sidebar_only_opens_a_folder_that_is_a_project_already() {
  let stage = Stage::drawn();
  is(&stage, PHOTO_SORTER, FolderKind::Home);
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  assert!(!screen.is_there(&chat(HEIC)));
  screen.click("sidebar-filter");
  screen.settle();
  screen.click("sidebar-show-archived");
  screen.settle();
  chooses(&mut screen, "sidebar-add", PHOTO_SORTER);
  assert!(changes(&stage).is_empty() && !screen.desk.dialogs.is_open());
  assert_eq!(page(&screen), new_chat(PHOTO_SORTER));
  assert!(screen.is_there(&chat(HEIC)), "the archive is left, and it is unfolded");
}

#[test]
fn sidebar_says_at_the_plus_why_a_folder_is_refused() {
  let stage = Stage::drawn();
  let why = "The folder `E:\\secret` can’t be read: access is denied.";
  stage.change(|world| world.folders.insert(r"E:\secret".to_owned(), Err(refusal(why))));
  let mut screen = Screen::on(&stage);
  screen.settle();
  let held = stage.holds(|ask| matches!(ask, Ask::Folder(_)));
  stage.picks(r"E:\secret");
  stage.picks(HARBOUR);
  screen.click("sidebar-add");
  screen.click("sidebar-add");
  held.go();
  screen.awaits_id("sidebar-refused");
  screen.settle();
  assert_eq!(looked_at(&stage), [r"E:\secret"], "the second press came too early");
  let refused = says(&screen, "sidebar-refused");
  assert!(
    refused.contains(r"E:\secret can’t be read: access is denied."),
    "{refused}"
  );
  assert!(changes(&stage).is_empty());

  screen.click("sidebar-add");
  screen.settle();
  assert!(!screen.is_there("sidebar-refused"));
  adds(&changes(&stage), &[HARBOUR]);
}

#[test]
fn sidebar_asks_before_a_whole_drive_becomes_a_project() {
  let stage = Stage::drawn();
  is(&stage, DRIVE, FolderKind::Drive);
  is(&stage, OWN, FolderKind::Home);
  let mut screen = Screen::on(&stage);
  screen.settle();
  chooses(&mut screen, "sidebar-add", DRIVE);
  assert!(screen.shows("Use the whole drive E: as a project?"));
  assert!(screen.shows("every folder on the drive, your other projects too"));
  assert!(screen.shows("new chats in it start with Workspace read, so that every change asks"));
  assert_eq!(screen.focus().as_deref(), Some("folder-another"));

  // Nobody has chosen another one, so the question is still there.
  screen.click("folder-another");
  screen.settle();
  assert!(screen.shows("Use the whole drive E: as a project?"));
  chooses(&mut screen, "folder-another", OWN);
  assert!(screen.shows("Use your whole user folder as a project?") && screen.shows(OWN));
  assert!(screen.shows("your documents, your pictures and what your programs have saved"));
  let questions = screen.ids("folder-question");
  assert_eq!(questions.iter().filter(|id| *id == "folder-question").count(), 1);
  screen.key("Escape");
  screen.settle();
  assert!(!screen.is_there("folder-question") && changes(&stage).is_empty());

  chooses(&mut screen, "sidebar-add", DRIVE);
  chooses(&mut screen, "folder-another", HARBOUR);
  assert!(!screen.is_there("folder-question"));
  adds(&changes(&stage), &[HARBOUR]);
  assert_eq!(page(&screen), new_chat(HARBOUR));

  chooses(&mut screen, "sidebar-add", DRIVE);
  screen.click("folder-anyway");
  screen.settle();
  assert!(!screen.is_there("folder-question"));
  adds(&changes(&stage), &[HARBOUR, DRIVE]);
  assert_eq!(page(&screen), new_chat(DRIVE));
  assert_eq!(says(&screen, &project(DRIVE)), "E:");
  let mode = stage.world(|world| world.settings.project(DRIVE).unwrap().mode);
  assert_eq!(mode, Some(Mode::Read));
}

#[test]
fn sidebar_names_a_share_and_a_folder_around_the_own_one() {
  let stage = Stage::drawn();
  let share = r"\\server\timetables";
  let long = format!(r"C:\Volumes\{}", "a-long-name-".repeat(20));
  for (path, kind, heading) in [
    (share, FolderKind::Drive, "Use the whole share as a project?"),
    (
      r"C:\Users",
      FolderKind::Home,
      "Use a folder with your whole user folder in it as a project?",
    ),
    (&long, FolderKind::Drive, "Use the whole drive a-long-name-"),
    (
      "D:\\\u{202e}gnol",
      FolderKind::Drive,
      r"Use the whole drive \u{202E}gnol as a project?",
    ),
  ] {
    is(&stage, path, kind);
    let mut screen = Screen::on(&stage);
    screen.settle();
    chooses(&mut screen, "sidebar-add", path);
    assert!(screen.shows(heading), "{}", says(&screen, "folder-question"));
    let written = path.replace('\u{202e}', r"\u{202E}");
    assert!(screen.shows(&written), "{}", says(&screen, "folder-question"));
    assert_eq!(screen.sticks_out_of("folder-question"), Vec::<String>::new());
  }
}

#[test]
fn sidebar_keeps_the_question_open_with_what_the_runner_refuses() {
  let stage = Stage::drawn();
  is(&stage, DRIVE, FolderKind::Drive);
  stage.change(|world| {
    world
      .folders
      .insert(OWN.to_owned(), Err(refusal("It is not there any more.")))
  });
  let mut screen = Screen::on(&stage);
  screen.settle();
  chooses(&mut screen, "sidebar-add", DRIVE);
  chooses(&mut screen, "folder-another", OWN);
  assert!(says(&screen, "folder-question").contains("It is not there any more."));

  stage.refuses(|ask| matches!(ask, Ask::Change(_)), "The settings can’t be saved.");
  screen.click("folder-anyway");
  screen.settle();
  let said = says(&screen, "folder-question");
  assert!(
    said.contains("The settings can’t be saved.") && !said.contains("any more"),
    "{said}"
  );
  assert_eq!(page(&screen), Place::NewChat { project: None });

  stage.reach(Reach::Fails("There is no such file.".to_owned()));
  stage.crash();
  screen.settle();
  stage.forget_asked();
  screen.click("folder-anyway");
  screen.click("folder-another");
  screen.settle();
  assert!(changes(&stage).is_empty(), "nobody can do it");
}

#[test]
fn sidebar_asks_before_a_whole_drive_is_trusted() {
  let stage = Stage::drawn();
  is(&stage, DRIVE, FolderKind::Drive);
  is(&stage, OWN, FolderKind::Home);
  let mut screen = Screen::on(&stage);
  let settings = Place::Settings(Page::Project(FERRY_TIMES.to_owned()));
  screen.desk.places.go(settings.clone());
  screen.settle();
  let errand = Errand::default();
  let trusts = |screen: &mut Screen, path: &str| {
    stage.picks(path);
    projects::trust(&screen.desk, FERRY_TIMES, &errand);
    screen.settle();
  };
  let trusted = || stage.world(|world| world.settings.project(FERRY_TIMES).unwrap().trusted.clone());
  let before = trusted();
  trusts(&mut screen, HARBOUR);
  assert_eq!(trusted().last().map(String::as_str), Some(HARBOUR));

  trusts(&mut screen, OWN);
  assert!(screen.shows("Trust your whole user folder?"));
  chooses(&mut screen, "folder-another", DRIVE);
  assert!(screen.shows("Trust the whole drive E:?"));
  assert!(screen.shows("In Workspace write agents also change files there without asking."));
  assert!(!screen.shows("Workspace read"));
  assert_eq!(trusted().len(), before.len() + 1);
  screen.click("folder-anyway");
  screen.settle();
  assert!(!screen.is_there("folder-question"));
  assert_eq!(trusted().last().map(String::as_str), Some(DRIVE));
  assert_eq!(page(&screen), settings);
  let is_trust = |change: &Change| matches!(change, Change::Trust { project, .. } if project == FERRY_TIMES);
  assert!(changes(&stage).iter().all(is_trust));

  let inside = format!(r"{FERRY_TIMES}\src");
  stage.refuses(|ask| matches!(ask, Ask::Change(_)), "It is in the project already.");
  trusts(&mut screen, &inside);
  assert_eq!(
    errand.refused().map(|refusal| refusal.told.sentence).as_deref(),
    Some("It is in the project already.")
  );
}
