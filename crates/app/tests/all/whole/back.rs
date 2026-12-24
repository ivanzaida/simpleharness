use std::fs;

use simpleharness_ui::presses::DOUBLE;

use super::computer::Computer;
use super::hands::with_both_hands;
use super::window::Window;

const FIRST: &str = "edit the import";
const SECOND: &str = "edit it once more";

#[test]
fn whole_goes_back_with_the_files() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let file = |name: &str| computer.project().join(name);
    let read = |name: &str| fs::read(file(name)).unwrap();
    let (code, tests, notes) = ("src/import/csv.rs", "tests/csv_rows.rs", "practice.md");
    let before = read(code);

    let mut window = Window::open(&computer, hands);
    window.says(FIRST);
    window.awaits("three new tests");
    window.awaits_the_end();
    window.says(SECOND);
    window.awaits("There is nothing to repair here");
    window.awaits_the_end();
    let repaired = read(code);
    assert!(repaired != before && file(tests).exists() && file(notes).exists());

    goes_back(&mut window, SECOND, |window| {
      window.awaits("Put 1 file back as it was");
      window.awaits_in("going-back-0", "new, is deleted");
    });
    window.until("its words are in the box", |own| own.value("message-text") == SECOND);
    assert!(!file(notes).exists() && file(tests).exists());
    assert_eq!(read(code), repaired);

    drop(computer.kills_the_runner());
    window.until("the runner is there again", |own| own.desk.known.is_there());
    fs::write(file(tests), "Somebody else has written this.\n").unwrap();
    goes_back(&mut window, FIRST, |window| {
      window.awaits("Put 1 file back as it was");
      window.awaits_in("going-back-0", "changed since, stays as it is");
      window.awaits_in("going-back-1", "csv.rs");
    });
    let both = format!("{FIRST}\n\n{SECOND}");
    window.until("the words of both are in the box", |own| {
      own.value("message-text") == both
    });
    assert_eq!(read(code), before);
    assert_eq!(read(tests), b"Somebody else has written this.\n");
    window.press("title-bar-changes");
    window.awaits_id("changed-file-tests/csv_rows.rs");
    assert!(!window.is_there("changed-file-src/import/csv.rs"));

    fs::remove_file(file(tests)).unwrap();
    window.wait(DOUBLE);
    window.says("edit the import again");
    window.awaits("three new tests");
    assert_eq!(read(code), repaired);
  });
}

fn goes_back(window: &mut Window, message: &str, looks: impl FnOnce(&mut Window)) {
  let message = window.last_with_text("message-", message);
  let number = message.strip_prefix("message-").unwrap();
  window.press(&format!("under-{number}-back"));
  looks(window);
  window.press("go-back");
  window.awaits_that_it_is_gone("go-back-in-chat");
}
