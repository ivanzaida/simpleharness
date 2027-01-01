use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::ClipboardContent;
use simpleharness::data::{Data, OnThisComputer};
use simpleharness::known::WindowPlace;
use simpleharness_link::data_folder::{BROWSER, DATABASE, Home, holds_data};
use simpleharness_link::messages::{Ask, Messages};
use simpleharness_link::runner::Runner;
use simpleharness_link::settings::Change;
use simpleharness_link::storage::Stands;
use simpleharness_link::window::Link;
use simpleharness_ui::presses::DOUBLE;

use tokio::runtime::Runtime;
use url::Url;

use super::computer::{Computer, practice};
use super::hands::{Hands, with_both_hands};
use super::waiting::{has_pictures, pixels};
use super::window::Window;
use crate::browser::real::{has_ended, lines_of_processes_in, one_at_a_time, processes_in};

const SAYS: &str = "Five seconds after this the empty message box has a suggestion";

const ACCOUNT: &str = "Second harbour";
const PLANNED: &str = "read what is there";
const QUEUED: &str = "read it once more";

/// Until it can be opened, a spinner stands in its place, which is part of the text of the chat.
#[track_caller]
fn awaits_the_picture(window: &mut Window) {
  window.until("the only picture of the chat can be opened", |window| {
    let mut all = window.ids("");
    all.retain(|id| id.ends_with("-picture-1"));
    all.len() == 1 && window.said(&all[0], "a11y_role").as_deref() == Some("button")
  });
}

fn moves(window: &mut Window, to: &Path) {
  moves_into(window, to, &to.join("simpleharness").join("data"));
}

fn moves_into(window: &mut Window, to: &Path, folder: &Path) {
  window.outside.picks(to);
  window.press("sidebar-settings");
  window.press("move-data");
  window.awaits("Move app data?");
  window.awaits(&folder.display().to_string());
  window.press("move-begin");
}

fn stands(window: &Window) -> Stands {
  let now = window.desk.known.storage().get_untracked();
  now.map_or(Stands::AtRest, |now| now.stands.clone())
}

/// It closes before the move and once more after it. Whoever comes late finds it done.
fn comes_back(computer: &Computer, mut window: Window, opens: impl Fn() -> Window) -> Window {
  loop {
    window.closes_for_the_move();
    computer.awaits_that_the_runner_opens_the_app();
    window = opens();
    if !matches!(stands(&window), Stands::Moving { .. } | Stands::Over) {
      return window;
    }
  }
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
      ("crash.json", "the crash to be asked about"),
      ("faults.old.txt", "the faults before"),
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
    awaits_the_picture(&mut window);
    let seen = window.text("lines");
    moves(&mut window, &disk);
    let mut window = comes_back(&computer, window, || Window::open(&computer, hands));
    let folder = computer.folder();
    let (new, now) = (
      fs::canonicalize(&folder),
      fs::canonicalize(disk.join("simpleharness/data")),
    );
    assert_eq!(new.unwrap(), now.unwrap());
    window.press("settings-back");
    window.press("chat-1");
    window.awaits(SAYS);
    awaits_the_picture(&mut window);
    assert_eq!(window.text("lines"), seen);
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
    let mut window = comes_back(&computer, window, || Window::open(&computer, hands));
    assert!(computer.folder().starts_with(fs::canonicalize(&disk).unwrap()) || computer.folder().starts_with(&disk));
    window.press("settings-back");
    window.press("chat-1");
    window.last_with_text("try-again-", "Try again");
    window.last_with_text("waiting-", QUEUED);
  });
}

#[test]
fn whole_moves_nothing_into_a_project_not_even_one_that_is_added_while_it_waits() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let inside = computer.project().join("Pictures");
    let disk = computer.data().with_file_name("disk");
    fs::create_dir(&inside).unwrap();
    fs::create_dir(&disk).unwrap();
    let mut window = Window::open(&computer, hands);
    window.says("question");
    window.awaits_id("question");
    window.outside.picks(&inside);
    window.press("sidebar-settings");
    window.press("move-data");
    window.awaits("can’t be kept in a project");
    assert!(window.desk.dialogs.all().with_untracked(|open| open.is_empty()));

    window.outside.picks(&disk);
    window.press("move-data");
    window.awaits("Move app data?");
    window.press("move-begin");
    window.press("move-when-done");
    window.awaits("when all is done.");
    let added = Ask::Change(Change::AddProject(disk.display().to_string()));
    let runtime = Runtime::new().unwrap();
    let (link, heard) = runtime.block_on(Link::<Messages>::open(&*computer.runner())).unwrap();
    runtime.block_on(link.ask(added)).unwrap().unwrap();
    drop((link, heard));
    window.press("move-data");
    window.press("move-stop");
    let mut window = comes_back(&computer, window, || Window::open(&computer, hands));
    window.awaits("App data wasn’t moved");
    window.awaits("can’t be kept in a project");
    window.press("not-moved-close");
    assert_eq!(computer.folder(), computer.data());
    assert!(fs::read_dir(&disk).unwrap().next().is_none());
    assert!(fs::read_dir(&inside).unwrap().next().is_none());
  });
}

/// With the last page of an agent the browser would end by itself.
fn has_a_page_of_yours(window: &mut Window) {
  let pages = window.desk.pages.of(&window.desk.known.shown().get_untracked());
  let shown = |at: usize| pages.tabs().get_untracked().get(at).and_then(|tab| tab.page.clone());
  let mut address = Url::parse(&shown(0).unwrap().address().get_untracked()).unwrap();
  address.set_query(Some("yours"));
  window.desk.show_beside(&address);
  window.until("a page of yours is there", |_| {
    shown(1).is_some_and(|page| !page.loads().get_untracked())
  });
}

#[test]
fn whole_moves_its_data_away_from_a_browser_that_has_shown_a_page() {
  let _one = one_at_a_time();
  for is_open in [true, false] {
    let computer = Computer::with_the_project();
    let all = computer.data().parent().unwrap();
    let disk = all.join("disk");
    fs::create_dir(&disk).unwrap();
    let opens = || Window::browsing(&computer, &computer.folder().join("web"));
    let mut window = opens();
    window.says("pane");
    window.awaits_id("browser-asks");
    window.press("browser-done");
    window.awaits_the_end();
    has_a_page_of_yours(&mut window);
    if !is_open {
      window.press("close-browser");
      window.awaits_that_it_is_gone("browser-page");
    }
    // By this the runner knows them.
    let profile = computer.data().join(BROWSER).join("EBWebView");
    let says = [
      format!("--user-data-dir={}", profile.display()),
      format!("--user-data-dir=\"{}\"", profile.display()),
    ];
    let own = lines_of_processes_in(all);
    let says_so = |line: &String| says.iter().any(|says| line.contains(says));
    assert!(!own.is_empty() && own.iter().all(says_so), "{own:?}");
    moves_into(&mut window, &disk, &disk);
    let before = window.closes_before_its_browser();
    computer.awaits_that_the_runner_opens_the_app();
    let mut window = opens();
    window.awaits("Moving app data");
    window.wait(DOUBLE);
    assert!(processes_in(all) > 0);
    assert!(matches!(stands(&window), Stands::Moving { done: 0, .. }));
    assert!(fs::read_dir(&disk).unwrap().next().is_none());
    before.ends();
    window = comes_back(&computer, window, opens);
    assert!(!window.shows("App data wasn’t moved"), "{}", window.texts());
    assert!(computer.folder().starts_with(&disk) || computer.folder().starts_with(fs::canonicalize(&disk).unwrap()));
    assert!(computer.folder().join("web/EBWebView/Default").is_dir());
    window.until("the old folder is gone", |_| !computer.data().exists());
    window.press("settings-back");
    window.says("pane");
    window.awaits_id("browser-asks");
    window.press("browser-done");
    window.awaits_the_end();
    window.ends_with_its_browser();
    has_ended(all);
  }
}

/// The move has begun, and does not go on before the file is let go of.
fn holds_the_move_up(computer: &Computer, hands: Hands, disk: &Path) -> (Window, File) {
  fs::create_dir(disk).unwrap();
  let mut window = Window::open(computer, hands);
  window.says("hello");
  window.awaits_the_end();
  let held = File::open(computer.data().join(DATABASE)).unwrap();
  moves_into(&mut window, disk, disk);
  window.closes_for_the_move();
  computer.awaits_that_the_runner_opens_the_app();
  let mut window = Window::open(computer, hands);
  window.awaits("Moving app data");
  let home = Home::new(computer.data().with_file_name("home"), None);
  window.until("it is noted what is filled", |_| {
    let place = home.read().unwrap().unwrap();
    if let Some(why) = &place.not_moved {
      assert_eq!(why.key, "storage.broken_off");
    }
    place.filled.is_some()
  });
  (window, held)
}

fn is_as_before(window: &mut Window, computer: &Computer, disk: &Path) {
  assert_eq!(computer.folder(), computer.data());
  window.until("nothing half copied is left", |_| {
    fs::read_dir(disk).unwrap().next().is_none()
  });
  window.press("settings-back");
  window.says("hello again");
  window.awaits("hello again");
  window.awaits_the_end();
}

#[test]
fn whole_goes_back_if_the_moved_database_is_not_there_or_another_one() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let disk = computer.data().with_file_name("disk");
    let (mut window, held) = holds_the_move_up(&computer, hands, &disk);
    let place = WindowPlace {
      x: 40,
      y: 60,
      width: 1000,
      height: 700,
      is_maximized: false,
    };
    window.desk.known.remembered().window.set(Some(place));
    window.wait(DOUBLE);
    drop(held);
    window.closes_for_the_move();
    computer.awaits_that_the_runner_opens_the_app();
    let moved = disk.join(DATABASE);
    fs::remove_file(&moved).unwrap();
    if let Hands::Keys = hands {
      let another = Computer::with_the_project();
      let mut window = Window::open(&another, hands);
      window.says("next");
      window.awaits(SAYS);
      window.awaits_the_end();
      window.closes_without_a_question();
      another.comes_to_rest();
      fs::copy(another.data().join(DATABASE), &moved).unwrap();
    }
    let left = files_in(&disk);
    assert!(left.len() > 1 && left.contains_key(&moved) == matches!(hands, Hands::Keys));
    let home = Home::new(computer.data().with_file_name("home"), None);
    let mut window = Window::open(&computer, hands);
    window.awaits("App data wasn’t moved");
    window.awaits(&format!("What was left in {} stays there", disk.display()));
    window.press("not-moved-close");
    for is_the_next_start in [false, true] {
      if is_the_next_start {
        window.closes_without_a_question();
        computer.comes_to_rest();
        window = Window::open(&computer, hands);
        assert!(!window.shows("App data wasn’t moved"));
      } else {
        window.press("settings-back");
      }
      window.press("chat-1");
      window.awaits("hello");
      assert_eq!(computer.folder(), computer.data());
      window.until("nothing is left to do", |_| {
        home.read().unwrap().unwrap().filled.is_none()
      });
      window.wait(Duration::from_secs(2));
      assert!(files_in(&disk) == left, "something in the new folder has changed");
    }
    window.says("hello again");
    window.awaits("hello again");
    window.awaits_the_end();
  });
}

fn files_in(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
  let all = fs::read_dir(folder).unwrap().map(|own| own.unwrap().path());
  all
    .flat_map(|path| match path.is_dir() {
      true => files_in(&path),
      false => BTreeMap::from([(path.clone(), fs::read(&path).unwrap())]),
    })
    .collect()
}

fn begins_to_move(computer: &Computer, disk: &Path) {
  fs::create_dir(disk).unwrap();
  let mut window = Window::open(computer, Hands::Mouse);
  moves_into(&mut window, disk, disk);
  window.closes_for_the_move();
  computer.awaits_that_the_runner_opens_the_app();
}

#[test]
fn whole_moves_nothing_if_no_window_comes() {
  let computer = Computer::with_the_project();
  let disk = computer.data().with_file_name("disk");
  begins_to_move(&computer, &disk);
  computer.awaits_that_the_runner_opens_the_app();
  let mut window = Window::open(&computer, Hands::Mouse);
  window.awaits("App data wasn’t moved");
  window.awaits("The window that shows the move did not open in time");
  window.press("not-moved-close");
  is_as_before(&mut window, &computer, &disk);
}

#[test]
fn whole_moves_nothing_if_the_window_says_nothing() {
  let computer = Computer::with_the_project();
  let disk = computer.data().with_file_name("disk");
  begins_to_move(&computer, &disk);
  let runtime = Runtime::new().unwrap();
  let runner = computer.runner();
  let (link, heard) = runtime.block_on(Link::<Messages>::open(&*runner)).unwrap();
  runtime.block_on(link.ask(Ask::Follow)).unwrap().unwrap();
  let home = Home::new(computer.data().with_file_name("home"), None);
  let begun = Instant::now();
  while home.read().unwrap().unwrap().not_moved.is_none() {
    assert!(begun.elapsed() < Duration::from_secs(90), "it moves");
    assert!(fs::read_dir(&disk).unwrap().next().is_none());
    thread::sleep(DOUBLE);
  }
  drop((link, heard));
  computer.awaits_that_the_runner_opens_the_app();
  let mut window = Window::open(&computer, Hands::Mouse);
  window.awaits("App data wasn’t moved");
  window.press("not-moved-close");
  is_as_before(&mut window, &computer, &disk);
}

#[test]
fn whole_stays_where_it_was_if_the_move_is_cancelled() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let disk = computer.data().with_file_name("disk");
    let (mut window, held) = holds_the_move_up(&computer, hands, &disk);
    window.press("moving-cancel");
    window.wait(DOUBLE);
    drop(held);
    let mut window = comes_back(&computer, window, || Window::open(&computer, hands));
    assert!(!window.shows("App data wasn’t moved"));
    is_as_before(&mut window, &computer, &disk);
  });
}

#[test]
fn whole_stays_where_it_was_if_the_runner_falls_during_the_move() {
  with_both_hands(|hands| {
    let computer = Computer::with_the_project();
    let disk = computer.data().with_file_name("disk");
    let (mut window, held) = holds_the_move_up(&computer, hands, &disk);
    drop(computer.kills_the_runner());
    drop(held);
    window.awaits("App data wasn’t moved");
    window.press("not-moved-close");
    is_as_before(&mut window, &computer, &disk);
  });
}

#[test]
fn whole_takes_only_a_folder_that_the_runner_can_work_in() {
  let computer = Computer::with_the_project();
  let all = tempfile::tempdir().unwrap();
  let (home, other) = (all.path().join("home"), all.path().join("other"));
  let mut looks_like_ours = b"SQLite format 3\0".to_vec();
  looks_like_ours.resize(4096, 0);
  looks_like_ours[63] = 15;
  fs::create_dir(&other).unwrap();
  fs::write(other.join(DATABASE), &looks_like_ours).unwrap();
  let gone = all.path().join("gone");
  Home::new(&home, None).choose(&gone).unwrap();

  let runner = OnThisComputer::new(practice(), Data::new(Home::new(&home, None)));
  let runtime = Runtime::new().unwrap();
  let chosen = |folder: &Path| {
    let why = runtime.block_on(runner.works_in(folder.into())).err();
    (
      why.map(|why| why.key),
      Home::new(&home, None).read().unwrap().unwrap().folder,
    )
  };
  let refused = Some("data_folder.no_data".into());
  assert_eq!(chosen(&other), (refused.clone(), gone.clone()));
  assert_eq!(chosen(all.path()), (refused, gone));
  assert_eq!(fs::read(other.join(DATABASE)).unwrap(), looks_like_ours);
  assert_eq!(chosen(computer.data()), (None, computer.data().to_owned()));
}
