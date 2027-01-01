use simpleharness::known::Busy;
use simpleharness::place::{Page, Place};
use simpleharness_link::chat::Now;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;
use simpleharness_link::task::{Task, TaskState};

use super::{RIGHT_TO_LEFT, archived, chat, new_chat, page, project, says, with_an_archive, with_nothing};
use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, LINKS, NOTES_SITE, PARSER, ROUTES, SEARCH, stands};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::words;

fn asks_to_remove(screen: &mut Screen, folder: &str) {
  screen.settle();
  screen.click(&format!("{}-more", project(folder)));
  screen.settle();
  screen.click(&format!("{}-remove", project(folder)));
  screen.settle();
}

fn runs(chat: &mut Conversation, id: u32) {
  chat.runs(Task {
    id,
    who: who("Codex"),
    call: format!("r{id}"),
    command: "npm run dev".to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: true,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
}

fn removed(stage: &Stage) -> usize {
  let removed = stage.asked(|ask| matches!(ask, Ask::Change(Change::RemoveProject(_))).then_some(()));
  removed.len()
}

#[test]
fn sidebar_forgets_a_project_that_was_removed_until_it_is_added_again() {
  let stage = Stage::with(with_an_archive());
  let mut screen = Screen::on(&stage);
  let places = screen.desk.places.clone();
  for place in [
    new_chat(NOTES_SITE),
    Place::Settings(Page::Project(NOTES_SITE.to_owned())),
    Place::Chat(CSV),
    Place::Chat(LINKS),
  ] {
    places.go(place);
  }
  asks_to_remove(&mut screen, NOTES_SITE);
  assert!(screen.shows("Remove this project from the list?"));
  let said = says(&screen, "remove-project");
  assert!(said.contains("notes-site · E:\\code 2 chats and 1 archived"), "{said}");
  for sentence in [
    "The folder and all files in it stay as they are.",
    "The chats are kept too, and are back when you add the folder again.",
    "Its trusted folders and what its new chats start with are forgotten.",
  ] {
    assert!(said.contains(sentence), "{said}");
  }
  assert!(!said.contains("stopped"), "{said}");
  assert_eq!(screen.focus().as_deref(), Some("remove"));
  screen.click("cancel");
  screen.settle();
  assert!(!screen.is_there("remove-project") && removed(&stage) == 0);

  asks_to_remove(&mut screen, NOTES_SITE);
  screen.click("remove");
  screen.settle();
  assert_eq!(removed(&stage), 1);
  assert!(!screen.is_there("remove-project"));
  assert_eq!(page(&screen), Place::Chat(CSV));
  for gone in [project(NOTES_SITE), chat(LINKS), chat(SEARCH)] {
    assert!(!screen.is_there(&gone), "{gone}");
  }
  places.back();
  assert_eq!(page(&screen), Place::NewChat { project: None });
  places.forward();
  assert!(!places.leads().get_untracked().forward);

  stage.picks(NOTES_SITE);
  screen.click("sidebar-add");
  screen.settle();
  assert!(screen.is_there(&chat(LINKS)) && screen.is_there(&chat(SEARCH)));
}

#[test]
fn sidebar_says_how_many_chats_a_project_has() {
  for (open, put_away, expected) in [
    (0, 0, "no chats"),
    (1, 0, "1 chat"),
    (1234, 0, "1,234 chats"),
    (0, 1, "1 archived chat"),
    (0, 3, "3 archived chats"),
    (1, 2, "1 chat and 2 archived"),
  ] {
    let mut world = scene::world();
    world.chats.retain(|chat| chat.listed.project != NOTES_SITE);
    world
      .chats
      .extend((0..open).map(|number| super::done(1000 + number, NOTES_SITE, "One", 0)));
    world
      .chats
      .extend((0..put_away).map(|number| archived(100 + number, NOTES_SITE, "Old", 0)));
    let stage = Stage::with(world);
    let mut screen = Screen::on(&stage);
    asks_to_remove(&mut screen, NOTES_SITE);
    let said = says(&screen, "remove-project");
    assert!(said.contains(&format!("E:\\code {expected} The folder")), "{said}");
  }
}

#[test]
fn sidebar_says_what_stops_with_a_project() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  asks_to_remove(&mut screen, FERRY_TIMES);
  let said = says(&screen, "remove-project");
  assert!(said.contains("Winter timetable parser working"), "{said}");
  assert!(said.contains("The agent at work is stopped. The folder"), "{said}");
  assert!(said.contains("Stop and remove Cancel"), "{said}");
  assert_eq!(screen.focus().as_deref(), Some("cancel"));

  stage.chat(PARSER, |chat| stands(chat, Now::Idle, None));
  screen.settle();
  let said = says(&screen, "remove-project");
  assert!(!said.contains("stopped"), "{said}");
  assert!(said.ends_with("Remove Cancel"), "the buttons keep their places: {said}");

  stage.chat(CSV, |chat| runs(chat, 1));
  screen.settle();
  assert!(
    screen
      .text("remove-project")
      .contains("Last CSV row missing 1 command The command is stopped.")
  );
  stage.chat(CSV, |chat| runs(chat, 2));
  screen.settle();
  assert!(
    screen
      .text("remove-project")
      .contains("2 commands The commands are stopped.")
  );

  stage.chat(ROUTES, |chat| stands(chat, Now::Waiting, None));
  stage.chat(PARSER, |chat| stands(chat, Now::Working, None));
  screen.settle();
  let said = says(&screen, "remove-project");
  let expected = [
    format!("Speed up route search {}", Busy::Waits.says(words())),
    format!("Winter timetable parser {}", Busy::Works.says(words())),
    format!("Last CSV row missing {}", Busy::Runs(2).says(words())),
    "What runs in these chats is stopped.".to_owned(),
  ];
  assert!(said.contains(&expected.join(" ")), "{said}");
}

#[test]
fn sidebar_shows_three_of_the_chats_that_stop_and_the_others_behind_a_link() {
  let mut world = scene::world();
  world.chats.extend((0..100).map(|number| {
    let mut chat = super::done(1000 + number, NOTES_SITE, &format!("Chat {number}"), 0);
    stands(&mut chat, Now::Working, None);
    chat
  }));
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  asks_to_remove(&mut screen, NOTES_SITE);
  let many = |screen: &Screen| says(screen, "remove-project").matches(" working").count();
  assert_eq!(many(&screen), 3);
  assert_eq!(says(&screen, "remove-project-more"), "Show more · 97");
  screen.click("remove-project-more");
  screen.settle();
  assert_eq!(many(&screen), 100);
  assert_eq!(says(&screen, "remove-project-more"), "Show less");
  let (dialog, cancel) = (screen.bounds("page"), screen.bounds("cancel"));
  assert!(
    cancel.y + cancel.height < dialog.y + dialog.height,
    "the buttons stay in the window"
  );
  assert!(screen.in_view("cancel"));
}

#[test]
fn sidebar_asks_about_projects_with_long_and_strange_names() {
  let hidden = "E:\\code\\ferry\u{202e}semit";
  let deep = format!(r"E:\{}{}", r"timetables\".repeat(18), "n".repeat(60));
  for folder in [hidden, &deep] {
    let mut world = scene::world();
    world.settings.projects.push(with_nothing(folder.to_owned()));
    world.chats.extend(
      [(300, "A long name. ".repeat(16)), (301, RIGHT_TO_LEFT.to_owned())].map(|(id, title)| {
        let mut chat = super::done(id, folder, &title, 0);
        stands(&mut chat, Now::Working, None);
        chat
      }),
    );
    let stage = Stage::with(world);
    let mut screen = Screen::on(&stage);
    asks_to_remove(&mut screen, folder);
    assert_eq!(screen.sticks_out_of("remove-project"), Vec::<String>::new());
    let said = says(&screen, "remove-project");
    assert_eq!(
      said.contains(r"ferry\u{202E}semit · E:\code"),
      folder == hidden,
      "{said}"
    );
  }
}

#[test]
fn sidebar_does_not_change_the_question_while_its_chats_are_stopped() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(PARSER);
  asks_to_remove(&mut screen, FERRY_TIMES);
  let before = says(&screen, "remove-project");
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Change(Change::RemoveProject(_))));
  screen.click("remove");
  screen.click("remove");
  screen.until("the chat is stopped", |screen| {
    let chats = screen.desk.known.chats().get_untracked();
    let parser = chats.iter().find(|shown| shown.chat.id == PARSER);
    parser.is_some_and(|shown| Busy::of(shown).is_none())
  });
  screen.settle();
  assert_eq!(says(&screen, "remove-project"), before);
  assert_eq!(page(&screen), Place::Chat(PARSER));
  held.go();
  screen.until("the question is gone", |screen| !screen.is_there("remove-project"));
  assert_eq!(removed(&stage), 1);
  assert_eq!(page(&screen), Place::NewChat { project: None });
}

#[test]
fn sidebar_keeps_the_question_open_if_a_project_cannot_be_removed() {
  let stage = Stage::drawn();
  stage.refuses(
    |ask| matches!(ask, Ask::Change(_)),
    "The settings can’t be saved: the disk is full.",
  );
  let mut screen = Screen::on(&stage);
  asks_to_remove(&mut screen, NOTES_SITE);
  screen.click("remove");
  screen.settle();
  assert!(says(&screen, "remove-project").contains("the disk is full."));
  assert!(screen.is_there(&chat(LINKS)));

  stage.obeys();
  screen.click("remove");
  screen.settle();
  assert!(!screen.is_there("remove-project") && !screen.is_there(&chat(LINKS)));

  asks_to_remove(&mut screen, FERRY_TIMES);
  stage.reach(Reach::Fails("There is no such file.".to_owned()));
  assert!(says(&screen, "remove-project").contains("is stopped"));
  stage.crash();
  screen.settle();
  assert!(
    !says(&screen, "remove-project").contains("is stopped"),
    "it has stopped already"
  );
  stage.forget_asked();
  screen.click("remove");
  screen.settle();
  assert_eq!(removed(&stage), 0, "nobody can do it");
  screen.click("cancel");
  screen.settle();
  assert!(!screen.is_there("remove-project"));
}
