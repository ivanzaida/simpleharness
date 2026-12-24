use simpleharness::known::OpenChat;
use simpleharness::place::{Page, Place};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, With};

use crate::support::scene::{self, CSV, DEEPSEEK, FERRY_TIMES, HEIC, NOTES_SITE, PHOTO_SORTER, attached};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const HARBOUR: &str = r"C:\Volumes\harbour-map";
const TEXT: &str = "Sort them by the day.";
const WAYS_BACK: [&str; 3] = ["the button above the projects", "Ctrl+N", "back"];

fn page(screen: &Screen<'_>) -> Place {
  screen.desk.places.now().get_untracked()
}

fn new_in(folder: &str) -> Place {
  Place::NewChat {
    project: Some(folder.to_owned()),
  }
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn deepseek() -> With {
  With {
    account: DEEPSEEK.to_owned(),
    model: Some("deepseek-v4-pro".to_owned()),
    effort: Some("max".to_owned()),
  }
}

fn by_the_row(screen: &mut Screen<'_>, folder: &str) {
  screen.click(&format!("project-{folder}-new-chat"));
  screen.settle();
}

fn by_the_box(screen: &mut Screen<'_>, folder: &str) {
  screen.click("under-box-project");
  screen.click(&format!("choose-project-{folder}"));
  screen.settle();
}

fn chooses_autopilot(screen: &mut Screen<'_>) {
  screen.click("under-box-mode");
  screen.click("choose-mode-autopilot");
  screen.settle();
  assert_eq!(shown(screen).mode(), Mode::Autopilot);
}

fn goes(screen: &mut Screen<'_>, way: &str) {
  match way {
    "back" => screen.desk.places.back(),
    "Ctrl+N" => screen.key(way),
    _ => screen.click("sidebar-new-chat"),
  }
  screen.settle();
}

#[track_caller]
fn stands_in(screen: &Screen<'_>, folder: &str, text: &str, mode: Mode, of: &str) {
  let (new, name) = (shown(screen), folder.rsplit(['\\', '/']).next().unwrap());
  assert_eq!(page(screen), new_in(folder), "{of}");
  assert_eq!(new.project.get_untracked().as_deref(), Some(folder), "{of}");
  assert_eq!(new.draft.text.get_untracked(), text, "{of}");
  assert_eq!(new.mode(), mode, "{of}");
  assert!(screen.text("under-box-project").contains(name), "{of}");
}

#[test]
fn new_chat_with_something_in_it_is_as_it_was_left() {
  for (way, text) in WAYS_BACK.into_iter().flat_map(|way| [(way, TEXT), (way, "")]) {
    let stage = Stage::drawn();
    let mut screen = Screen::on(&stage);
    screen.settle();
    by_the_row(&mut screen, PHOTO_SORTER);
    chooses_autopilot(&mut screen);
    let new = shown(&screen);
    new.chosen.set(Some(deepseek()));
    match text.is_empty() {
      true => new.draft.pictures.set([attached()].into()),
      false => new.draft.text.set(text.to_owned()),
    }
    screen.open(CSV);
    screen.settle();
    goes(&mut screen, way);
    stands_in(&screen, PHOTO_SORTER, text, Mode::Autopilot, way);
    assert!(shown(&screen) == new, "{way}");
    assert_eq!(new.goes_with(), Some(deepseek()), "{way}");
    assert_eq!(new.draft.pictures.get_untracked().len(), usize::from(text.is_empty()));
  }
}

#[test]
fn new_chat_with_nothing_in_it_begins_where_one_was() {
  for way in &WAYS_BACK[..2] {
    let stage = Stage::drawn();
    let mut screen = Screen::on(&stage);
    screen.settle();
    by_the_row(&mut screen, PHOTO_SORTER);
    chooses_autopilot(&mut screen);
    screen.open(CSV);
    screen.desk.places.go(Place::Settings(Page::General));
    screen.settle();
    match *way {
      "Ctrl+N" => screen.key(way),
      _ => screen.desk.new_chat(),
    }
    screen.settle();
    stands_in(&screen, FERRY_TIMES, "", Mode::Write, way);
  }
}

#[test]
fn new_chat_goes_along_only_where_a_person_moves_it() {
  let stage = Stage::drawn();
  stage.change(|world| world.settings.projects[1].mode = Some(Mode::Read));
  let mut screen = Screen::on(&stage);
  screen.settle();
  type Moves = fn(&mut Screen<'_>, &str);
  for (way, moves) in [("its row", by_the_row as Moves), ("the menu below", by_the_box)] {
    by_the_row(&mut screen, FERRY_TIMES);
    chooses_autopilot(&mut screen);
    shown(&screen).draft.text.set(TEXT.to_owned());
    moves(&mut screen, NOTES_SITE);
    stands_in(&screen, NOTES_SITE, TEXT, Mode::Write, way);
    chooses_autopilot(&mut screen);
    moves(&mut screen, PHOTO_SORTER);
    stands_in(&screen, PHOTO_SORTER, TEXT, Mode::Read, way);
    moves(&mut screen, PHOTO_SORTER);
    stands_in(&screen, PHOTO_SORTER, TEXT, Mode::Read, way);
    assert!(!screen.desk.places.leads().get_untracked().back, "{way} is no step");
  }

  screen.open(HEIC);
  screen.settle();
  by_the_row(&mut screen, NOTES_SITE);
  stands_in(&screen, NOTES_SITE, TEXT, Mode::Write, "from another chat");
}

/// Whoever opens a page of a new chat in another project means the page, and not what is written.
#[test]
fn new_chat_is_not_moved_by_a_page() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  by_the_row(&mut screen, NOTES_SITE);
  screen.open(CSV);
  screen.settle();
  by_the_row(&mut screen, PHOTO_SORTER);
  shown(&screen).draft.text.set(TEXT.to_owned());
  chooses_autopilot(&mut screen);
  screen.desk.places.back();
  screen.desk.places.back();
  screen.settle();
  stands_in(&screen, PHOTO_SORTER, TEXT, Mode::Autopilot, "back twice");

  // Without its project it stands where the page is.
  screen.desk.places.forward();
  stage.change(|world| world.settings.projects.retain(|project| project.folder != PHOTO_SORTER));
  screen.settle();
  screen.key("Ctrl+N");
  screen.settle();
  stands_in(&screen, FERRY_TIMES, TEXT, Mode::Write, "its project was removed");
}

#[test]
fn new_chat_stays_when_a_project_is_added_beside_it() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.settle();
  shown(&screen).draft.text.set(TEXT.to_owned());
  chooses_autopilot(&mut screen);
  stage.picks(HARBOUR);
  screen.click("sidebar-add");
  screen.settle();
  assert!(screen.is_there(&format!("project-{HARBOUR}")));
  let new = shown(&screen);
  assert_eq!(new.project.get_untracked().as_deref(), Some(FERRY_TIMES));
  assert_eq!(new.mode(), Mode::Autopilot);

  by_the_row(&mut screen, PHOTO_SORTER);
  stage.picks(NOTES_SITE);
  screen.click("under-box-project");
  screen.click("choose-new-project");
  screen.settle();
  stands_in(&screen, NOTES_SITE, TEXT, Mode::Write, "it was chosen for it");
}

#[test]
fn new_chat_is_in_its_project_after_the_next_start() {
  for is_shown in [false, true] {
    let stage = Stage::drawn();
    let mut screen = Screen::on(&stage);
    screen.settle();
    by_the_row(&mut screen, PHOTO_SORTER);
    shown(&screen).draft.text.set(TEXT.to_owned());
    chooses_autopilot(&mut screen);
    if !is_shown {
      screen.open(CSV);
    }
    stage.block_on(screen.desk.known.leave());
    drop(screen);

    let mut screen = Screen::on(&stage);
    screen.settle();
    if !is_shown {
      assert_eq!(page(&screen), Place::Chat(CSV));
      screen.click("sidebar-new-chat");
      screen.settle();
    }
    stands_in(&screen, PHOTO_SORTER, TEXT, Mode::Write, "after the next start");
    stage.block_on(screen.desk.known.leave());
    drop(screen);

    stage.change(|world| world.settings.projects.retain(|project| project.folder != PHOTO_SORTER));
    let mut screen = Screen::on(&stage);
    screen.settle();
    screen.click("sidebar-new-chat");
    screen.settle();
    stands_in(&screen, FERRY_TIMES, TEXT, Mode::Write, "its project was removed");
  }
}

#[test]
fn new_chat_goes_where_it_was_moved_once_its_message_comes_back() {
  let stage = Stage::drawn();
  let begins = |ask: &Ask| matches!(ask, Ask::Begin { .. });
  stage.refuses(begins, "No.");
  let held = stage.holds(begins);
  let mut screen = Screen::on(&stage);
  screen.settle();
  chooses_autopilot(&mut screen);
  let new = shown(&screen);
  new.draft.text.set(TEXT.to_owned());
  new.send();
  screen.settle();
  by_the_row(&mut screen, PHOTO_SORTER);
  assert_eq!(
    new.project.get_untracked().as_deref(),
    Some(FERRY_TIMES),
    "it is on its way"
  );
  assert_eq!(new.mode(), Mode::Autopilot);
  held.go();
  screen.until("it comes back", |_| !new.sending.get_untracked());
  screen.settle();
  stands_in(&screen, PHOTO_SORTER, TEXT, Mode::Write, "it came back");
  assert!(shown(&screen) == new);
  let begun = stage.asked(|ask| match ask {
    Ask::Begin { project, mode } => Some((project.clone(), *mode)),
    _ => None,
  });
  assert_eq!(begun, [(FERRY_TIMES.to_owned(), Some(Mode::Autopilot))]);
}

#[test]
fn new_chat_asks_what_to_do_in_the_project_it_stands_in() {
  let stage = Stage::with(scene::world());
  let mut screen = Screen::on(&stage);
  screen.settle();
  by_the_row(&mut screen, NOTES_SITE);
  assert!(screen.shows("What should we work on in notes-site?"));
}
