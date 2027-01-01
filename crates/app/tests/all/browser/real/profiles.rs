use std::fs;
use std::path::PathBuf;

use super::*;
use crate::browser::{beside, closes_all};
use crate::support::scene::HEIC;

fn kept_in(folder: &Folder) -> PathBuf {
  folder.path().join("web").join("EBWebView")
}

fn of_chats(folder: &Folder) -> Vec<String> {
  let all = fs::read_dir(kept_in(folder)).into_iter().flatten().flatten();
  let names = all.filter_map(|entry| entry.file_name().into_string().ok());
  names.filter(|name| name.starts_with("WV2Profile_k-chat-")).collect()
}

impl Window<'_> {
  #[track_caller]
  fn shows(&mut self, address: &str, title: &str) {
    beside(&mut self.screen, address);
    self.until(&format!("{address} is called {title}"), |screen| {
      front(screen).is_some_and(|page| page.address().get_untracked() == address) && self::title(screen) == title
    });
  }
}

#[test]
fn browser_real_sign_in_is_kept_for_a_chat_and_goes_with_it() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let berths = |query: &str| site.page(&format!("/berths?{query}"));
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.shows(&site.page("/sign-in"), "Sign in");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Signed in as Kim"
  });
  window.shows(&berths("beside"), "Signed in as Kim");
  closes_all(&mut window.screen);
  assert_eq!(window.tabs(), 0);
  window.shows(&berths("closed"), "Signed in as Kim");
  window.screen.open(HEIC);
  window.screen.settle();
  window.shows(&berths("another"), "Nobody is signed in");
  window.ends();
  has_ended(folder.path());
  assert!(
    cfg!(target_os = "macos") || of_chats(&folder).len() == 2,
    "{:?}",
    of_chats(&folder)
  );

  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.shows(&berths("later"), "Signed in as Kim");
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  window.until("its pages are gone", |screen| {
    let known = screen.desk.known.clone();
    known
      .chats()
      .with_untracked(|chats| chats.iter().all(|shown| shown.chat.id != CSV))
  });
  window.rests();
  window.ends();
  has_ended(folder.path());

  // What the browser had still open goes with the next window.
  let browser = folder.browser(&stage);
  let mut screen = Screen::browsing(&stage, browser.clone());
  screen.open(HEIC);
  let mut window = Window { screen };
  if !cfg!(target_os = "macos") {
    window.until("its folder is gone", |_| of_chats(&folder).len() == 1);
  }
  window.shows(&berths("still"), "Nobody is signed in");
  window.ends();
}

#[test]
fn browser_real_sign_in_outlasts_a_book_that_cannot_be_read() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.shows(&site.page("/sign-in"), "Sign in");
  window.taps_in_this_tab((50.0, 50.0), "one is signed in", |screen| {
    title(screen) == "Signed in as Kim"
  });
  window.ends();
  has_ended(folder.path());

  let chats = folder.path().join("web").join("chats");
  let (locked, book) = (chats.join("book.lock"), chats.join("book.json"));
  let whole = fs::read(&book).unwrap();
  let nobody_is_signed_in = |query: &str| {
    let browser = folder.browser(&stage);
    let mut window = Window::on(&stage, &browser);
    window.shows(&site.page(&format!("/berths?{query}")), "Nobody is signed in");
    window.rests();
    window.ends();
    has_ended(folder.path());
  };
  fs::remove_file(&locked).unwrap();
  fs::create_dir(&locked).unwrap();
  nobody_is_signed_in("locked");
  fs::remove_dir(&locked).unwrap();
  fs::write(&book, &whole[..whole.len() / 2]).unwrap();
  nobody_is_signed_in("damaged");
  assert_eq!(fs::read(&book).unwrap(), whole[..whole.len() / 2]);
  fs::write(&book, &whole).unwrap();

  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.shows(&site.page("/berths?later"), "Signed in as Kim");
  window.ends();
}

#[cfg(windows)]
#[test]
fn browser_real_profiles_of_projects_are_removed() {
  use simpleharness::web::rules::profile_of_project;

  use crate::support::scene::FERRY_TIMES;

  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let old = [
    profile_of_project(FERRY_TIMES),
    "project-of-one-that-is-gone".to_owned(),
    "chat-0".to_owned(),
  ];
  let old = old.map(|name| kept_in(&folder).join(format!("WV2Profile_k-{name}")));
  for old in &old {
    fs::create_dir_all(old.join("Network")).unwrap();
    fs::write(old.join("Network").join("Cookies"), "who=kim").unwrap();
  }
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.until("they are gone", |_| old.iter().all(|old| !old.exists()));
  window.shows(&site.page("/fares"), "Fares");
  window.ends();
}

#[cfg(windows)]
#[test]
fn browser_real_profiles_of_projects_are_removed_when_no_project_is_left() {
  let _one = one_at_a_time();
  let (stage, folder) = (super::super::stage(), Folder::new());
  stage.change(|world| {
    world.chats.clear();
    world.settings.projects.clear();
  });
  let old = kept_in(&folder).join("WV2Profile_k-project-09631d41160ecf40");
  fs::create_dir_all(&old).unwrap();
  fs::write(old.join("Cookies"), "who=kim").unwrap();
  let mut screen = Screen::browsing(&stage, folder.browser(&stage));
  screen.until("it is gone", |_| !old.exists());
}
