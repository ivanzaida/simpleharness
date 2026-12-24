use simpleharness::sidebar::Sidebar;
use simpleharness_link::chat::{Now, Outcome};
use simpleharness_link::project::{Folder, FolderKind};

use super::{BY_DATE, FARES, chat, new_chat, project, with_an_archive};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, NOTES_SITE, PARSER, PHOTO_SORTER, stands};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

fn shows_the_archive(screen: &mut Screen) {
  screen.click("sidebar-filter");
  screen.settle();
  screen.click("sidebar-show-archived");
  screen.settle();
}

#[test]
fn sidebar_looks_as_drawn_with_the_menu_of_a_project() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  screen.click(&format!("{}-more", project(NOTES_SITE)));
  screen.settle();
  screen.hover(&format!("{}-remove", project(NOTES_SITE)));
  screen.settle();
  screen.picture("project-menu");
}

#[test]
fn sidebar_looks_as_drawn_with_the_filter_and_the_archive() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.click("sidebar-filter");
  screen.settle();
  screen.hover("sidebar-show-archived");
  screen.settle();
  screen.picture("sidebar-filter");
  screen.click("sidebar-show-archived");
  screen.settle();
  screen.picture("archived-chats-none");
  drop(screen);

  let stage = Stage::with(with_an_archive());
  let mut screen = Screen::on(&stage);
  screen.open(FARES);
  shows_the_archive(&mut screen);
  screen.click(&format!("{}-more", chat(BY_DATE)));
  screen.leave();
  screen.settle();
  screen.picture("archived-chats");
}

#[test]
fn sidebar_looks_as_drawn_when_a_project_is_removed() {
  let stage = Stage::with(with_an_archive());
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  for (folder, picture) in [(NOTES_SITE, "remove-project"), (FERRY_TIMES, "remove-project-working")] {
    screen.click(&format!("{}-more", project(folder)));
    screen.settle();
    screen.click(&format!("{}-remove", project(folder)));
    screen.settle();
    screen.picture(picture);
    screen.click("cancel");
    screen.settle();
  }
}

#[test]
fn sidebar_looks_as_drawn_when_a_whole_drive_is_chosen() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(new_chat(FERRY_TIMES));
  screen.settle();
  for (path, kind, picture) in [
    (r"C:\Users\Kim", FolderKind::Home, "project-whole-user-folder"),
    (r"E:\", FolderKind::Drive, "project-whole-drive"),
  ] {
    let folder = Folder {
      path: path.to_owned(),
      kind,
    };
    stage.change(|world| world.folders.insert(path.to_owned(), Ok(folder)));
    stage.picks(path);
    screen.click("sidebar-add");
    screen.settle();
    screen.picture(picture);
    screen.key("Escape");
    screen.settle();
  }
}

#[test]
fn sidebar_looks_as_drawn_beside_chats_and_without_them() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(new_chat(FERRY_TIMES));
  screen.settle();
  screen.picture("sidebar-new-chat");
  screen.open(CSV);
  stage.chat(CSV, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  screen.picture("sidebar-question");
  drop(screen);

  let mut world = scene::world();
  world.seen.as_mut().unwrap().chats.remove(&PARSER);
  let stage = Stage::with(world);
  stage.chat(PARSER, |chat| stands(chat, Now::Idle, Some(Outcome::Interrupted)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("sidebar-turn-interrupted");
  drop(screen);

  let stage = Stage::with(scene::world_with(scene::csv(Far::Delegated)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("sidebar-agent-working");
  drop(screen);

  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.picture("sidebar-first-start");
  drop(screen);

  let stage = Stage::drawn();
  stage.reach(Reach::Fails("There is no such file.".to_owned()));
  let mut screen = Screen::of(&stage, (260, 900), |ctx| ctx.mount::<Sidebar>(()));
  screen.settle();
  screen.picture("sidebar-runner-not-started");
}
