use std::fs;

use lurq::app::events::ClipboardContent;
use simpleharness_link::data_folder::{Home, holds_data};
use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::waiting::{has_pictures, pixels};
use super::window::Window;

const SAYS: &str = "Five seconds after this the empty message box has a suggestion";

const ACCOUNT: &str = "Second harbour";
const PLANNED: &str = "read what is there";
const QUEUED: &str = "read it once more";

fn pictures(window: &Window) -> usize {
  let all = window.ids("");
  all.iter().filter(|id| id.ends_with("-picture-1")).count()
}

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
    let kept = [
      ("web/Default/Network/Cookies", "a sign-in to a page"),
      ("updates/previous/simpleharness-0.1.0-x64.msi", "the version before"),
    ];
    for (file, text) in kept {
      let file = computer.data().join(file);
      fs::create_dir_all(file.parent().unwrap()).unwrap();
      fs::write(file, text).unwrap();
    }
    window.press("sidebar-settings");
    window.press("settings-agents");
    window.press("agents-add");
    window.picks("account-agent", "add-to-DeepSeek");
    window.types("account-name", ACCOUNT);
    window.types("account-key", "sk-this-is-right");
    window.press("account-add");
    window.awaits(ACCOUNT);
    window.press("settings-back");
    window.paste(ClipboardContent::image(pixels()));
    has_pictures(&mut window, 1);
    window.says("next");
    window.awaits(SAYS);
    window.awaits_the_end();
    window.types("message-text", PLANNED);
    window.press("message-later");
    window.awaits_id("message-later-menu");
    window.picks_in_it("message-later-hour");
    window.last_with_text("waiting-", PLANNED);
    let seen = window.text("lines");
    window.until("the picture is in the chat", |window| pictures(window) == 1);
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
    window.until("the picture is there", |window| pictures(window) == 1);
    window.last_with_text("waiting-", PLANNED);
    for (file, text) in kept {
      assert_eq!(fs::read_to_string(folder.join(file)).unwrap(), text);
    }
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
    window.press("settings-agents");
    window.awaits(ACCOUNT);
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
    window.says_meanwhile(QUEUED);
    window.last_with_text("waiting-", QUEUED);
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
    window.last_with_text("waiting-", QUEUED);
  });
}
