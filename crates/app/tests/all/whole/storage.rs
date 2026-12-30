use std::fs;

use simpleharness_link::data_folder::{Home, holds_data};
use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const SAYS: &str = "The first word of your message says what I do.";

fn moves(window: &mut Window, to: &std::path::Path) {
  window.outside.picks(to);
  window.press("sidebar-settings");
  window.press("move-data");
  window.awaits("Move app data?");
  window.awaits(&to.join("simpleharness").join("data").display().to_string());
  window.press("move-begin");
}

#[test]
fn whole_moves_its_data_and_finds_all_of_it_there() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let disk = computer.data().with_file_name("disk");
    fs::create_dir(&disk).unwrap();
    fs::write(disk.join("photo.png"), "of the person").unwrap();
    let mut window = Window::open(&computer, hands);
    window.says("hello");
    window.awaits(SAYS);
    window.awaits_the_end();
    let seen = window.text("lines");
    moves(&mut window, &disk);
    window.closes_for_the_move();

    let mut window = Window::open(&computer, hands);
    let folder = computer.folder();
    let (new, now) = (
      fs::canonicalize(&folder),
      fs::canonicalize(disk.join("simpleharness/data")),
    );
    assert_eq!(new.unwrap(), now.unwrap());
    window.press("settings-back");
    window.press("chat-1");
    window.awaits(SAYS);
    assert_eq!(window.text("lines"), seen);
    window.until("the old folder is gone", |_| !computer.data().exists());
    let home = Home::new(computer.data().with_file_name("home"), None);
    window.until("nothing is left to do", |_| {
      let place = home.read().unwrap().unwrap();
      place.is_begun && place.before.is_none() && place.filled.is_none()
    });
    assert_eq!(fs::read(disk.join("photo.png")).unwrap(), b"of the person");
    window.says("hello again");
    window.awaits("hello again");
    window.awaits_the_end();
    window.press("sidebar-settings");
    window.awaits(&folder.display().to_string());
  });
}

#[test]
fn whole_waits_with_the_move_until_the_agents_are_stopped() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let disk = computer.data().with_file_name("disk");
    fs::create_dir(&disk).unwrap();
    fs::write(disk.join("photo.png"), "of the person").unwrap();
    let mut window = Window::open(&computer, hands);
    window.says("question");
    window.awaits_id("question");
    moves(&mut window, &disk);
    window.awaits("Move when these are done?");
    window.press("move-when-done");
    window.awaits("when all is done.");
    window.wait(DOUBLE);
    assert!(holds_data(computer.data()) && !disk.join("simpleharness").exists());
    window.press("move-data");
    window.press("move-stop");
    window.closes_for_the_move();
    let mut window = Window::open(&computer, hands);
    assert!(computer.folder().starts_with(fs::canonicalize(&disk).unwrap()) || computer.folder().starts_with(&disk));
    window.press("settings-back");
    window.press("chat-1");
    window.last_with_text("try-again-", "Try again");
  });
}
