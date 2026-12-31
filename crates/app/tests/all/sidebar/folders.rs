use lurq::components::{Column, Row};
use lurq::node::dimension::Dimension;
use simpleharness::chat::under_box::{UnderBox, UnderBoxProps};
use simpleharness::desk::Desk;
use simpleharness::errand::Errand;
use simpleharness::place::{Page, Place};
use simpleharness::projects;
use simpleharness::sidebar::Sidebar;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::{Change, Project};

use super::{DAY, chat, done, new_chat, page, project, says, shows_the_archive, with_an_archive, with_nothing};
use crate::support::scene::{self, FERRY_TIMES, HEIC, LINKS, NOTES_SITE, PHOTO_SORTER};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::refusal;

const ALL: Dimension = Dimension::Pct(100.0);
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
  assert!(
    !screen.desk.places.leads().get_untracked().back,
    "there is only one new chat"
  );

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
  shows_the_archive(&mut screen);
  chooses(&mut screen, "sidebar-add", PHOTO_SORTER);
  assert!(changes(&stage).is_empty() && !screen.desk.dialogs.is_open());
  assert_eq!(page(&screen), new_chat(PHOTO_SORTER));
  assert!(screen.is_there(&chat(HEIC)), "the archive is left, and it is unfolded");
}

#[test]
fn sidebar_leaves_the_archive_for_a_new_project_whoever_adds_it() {
  let stage = Stage::with(with_an_archive());
  let mut screen = Screen::on(&stage);
  shows_the_archive(&mut screen);
  screen.click("sidebar-new-chat");
  screen.settle();
  stage.change(|world| world.settings.projects.retain(|own| own.folder != NOTES_SITE));
  screen.settle();
  assert!(screen.shows("Back to chats"), "nothing has come");

  let elsewhere = Errand::default();
  stage.picks(HARBOUR);
  projects::add(&screen.desk, &elsewhere);
  screen.settle();
  assert_eq!(page(&screen), new_chat(HARBOUR));
  assert!(screen.is_there(&project(HARBOUR)) && !screen.shows("Back to chats"));

  shows_the_archive(&mut screen);
  stage.change(|world| world.settings.projects.clear());
  screen.settle();
  assert!(screen.shows("No projects yet"));
  stage.picks(NOTES_SITE);
  projects::add(&screen.desk, &elsewhere);
  screen.settle();
  assert!(screen.is_there(&chat(LINKS)) && !screen.shows("Archived chats"));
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
fn sidebar_begins_with_asking_in_a_whole_drive_whatever_was_chosen_before() {
  let stage = Stage::drawn();
  is(&stage, DRIVE, FolderKind::Drive);
  let mut screen = Screen::on(&stage);
  screen.settle();
  let new = screen.desk.known.shown().get_untracked();
  let begins_in = |screen: &mut Screen, folder: &str| {
    new.chosen_mode.set(Some(Mode::Autopilot));
    screen.click(&format!("{}-new-chat", project(folder)));
    screen.settle();
    assert_eq!(page(screen), new_chat(folder));
    new.mode()
  };
  new.chosen_mode.set(Some(Mode::Autopilot));
  chooses(&mut screen, "sidebar-add", HARBOUR);
  assert_eq!(new.mode(), Mode::Write, "it was chosen for ferry-times");

  chooses(&mut screen, "sidebar-add", DRIVE);
  let held = stage.holds_news();
  screen.click("folder-anyway");
  screen.until("it is taken", |screen| page(screen) == new_chat(DRIVE));
  screen.settle();
  let settings = screen.desk.known.settings().get_untracked();
  assert!(settings.project(DRIVE).is_none(), "the answer came before the news");
  assert_eq!(new.chosen_mode.get_untracked(), None);
  held.go();
  screen.settle();
  assert!(screen.desk.known.shown().get_untracked() == new);
  assert_eq!(new.mode(), Mode::Read);

  assert_eq!(begins_in(&mut screen, PHOTO_SORTER), Mode::Write);
  assert_eq!(begins_in(&mut screen, DRIVE), Mode::Read);
  new.draft.text.set("Find the largest files.".to_owned());
  new.send();
  screen.until("the chat has begun", |_| new.number.get_untracked().is_some());
  let begun = stage.asked(|ask| match ask {
    Ask::Begin { project, mode, .. } => Some((project.clone(), *mode)),
    _ => None,
  });
  assert_eq!(begun, [(DRIVE.to_owned(), None)]);
  screen.settle();
  assert_eq!(new.mode(), Mode::Read);
}

#[test]
fn sidebar_leaves_a_chosen_mode_behind_on_every_way_into_a_whole_drive() {
  const LARGEST: ChatId = 120;
  let mut world = scene::world();
  world.settings.projects.push(Project {
    mode: Some(Mode::Read),
    ..with_nothing(DRIVE.to_owned())
  });
  world.chats.push(done(LARGEST, DRIVE, "Find the largest files", DAY));
  let stage = Stage::with(world);
  let mut screen = Screen::of(&stage, (1000, 900), |ctx| {
    let chat = Desk::of(ctx).known.shown().get();
    let under_box = ctx.mount::<UnderBox>(UnderBoxProps { chat });
    Row::new()
      .size(ALL, ALL)
      .child(ctx.mount::<Sidebar>(()))
      .child(Column::new().flex(1.0).child(under_box))
      .into()
  });
  screen.settle();
  let new = screen.desk.known.shown().get_untracked();
  let chooses_autopilot = |screen: &mut Screen| {
    screen.click("under-box-mode");
    screen.click("choose-mode-autopilot");
    screen.settle();
    assert_eq!(new.mode(), Mode::Autopilot);
  };
  let by_new_chat = |screen: &mut Screen| {
    screen.open(LARGEST);
    screen.settle();
    screen.click("sidebar-new-chat");
  };
  let by_the_row = |screen: &mut Screen| screen.click(&format!("{}-new-chat", project(DRIVE)));
  let by_the_box = |screen: &mut Screen| {
    screen.click("under-box-project");
    screen.click(&format!("choose-project-{DRIVE}"));
  };
  let back = |screen: &mut Screen| {
    screen.desk.places.back();
    screen.settle();
    assert_eq!(page(screen), Place::Chat(LARGEST));
    screen.desk.places.back();
  };
  let mut asks_after = |way: &str, goes: &dyn Fn(&mut Screen)| {
    screen.open(LARGEST);
    screen.settle();
    screen.click(&format!("{}-new-chat", project(FERRY_TIMES)));
    screen.settle();
    chooses_autopilot(&mut screen);
    goes(&mut screen);
    screen.settle();
    assert_eq!(page(&screen), new_chat(DRIVE), "{way}");
    assert!(screen.desk.known.shown().get_untracked() == new, "{way}");
    assert_eq!(new.mode(), Mode::Read, "{way}");
  };
  asks_after("the button above the projects", &by_new_chat);
  asks_after("the button of its row", &by_the_row);
  asks_after("the menu under the message box", &by_the_box);
  asks_after("back", &back);

  chooses_autopilot(&mut screen);
  by_new_chat(&mut screen);
  screen.settle();
  assert_eq!(page(&screen), new_chat(DRIVE));
  assert_eq!(new.mode(), Mode::Autopilot, "it was chosen for this very chat");
}

#[test]
fn sidebar_names_a_share_and_a_folder_around_the_own_one() {
  let stage = Stage::drawn();
  let share = r"\\server\timetables";
  let long = format!(r"C:\Volumes\{}", "a-long-name-".repeat(20));
  for (path, kind, heading) in [
    (share, FolderKind::Drive, "Use the whole share as a project?"),
    (
      r"D:\people\users",
      FolderKind::AroundHome,
      "Use a folder with your whole user folder in it as a project?",
    ),
    (r"D:\kim", FolderKind::Home, "Use your whole user folder as a project?"),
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
  let new = screen.desk.known.shown().get_untracked();
  new.chosen_mode.set(Some(Mode::Autopilot));
  screen.click("folder-anyway");
  screen.settle();
  assert_eq!(new.chosen_mode.get_untracked(), Some(Mode::Autopilot));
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
