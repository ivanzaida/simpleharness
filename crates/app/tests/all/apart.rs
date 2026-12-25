use simpleharness::apart::Apart;
use simpleharness::place::{Dialog, Page, Place};
use simpleharness_link::chat::ChatId;
use simpleharness_link::settings::Project;

use crate::support::conversation::Conversation;
use crate::support::scene::now;
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const OF_A: &str = r"E:\client-a\website";
const OF_B: &str = r"E:\client-b\website";
const OF_OFFICE: &str = r"E:\harbour-office\timetables-of-the-harbour-office";
const OF_FERRIES: &str = r"E:\northwind-ferries\timetables-of-the-harbour-office";
const PRICES: ChatId = 2001;

#[track_caller]
fn are(folders: &[&str], names: &[&str]) {
  let projects = folders.iter().map(|folder| Project {
    folder: (*folder).to_owned(),
    ..Project::default()
  });
  let projects: Vec<_> = projects.collect();
  let apart = Apart::of(&projects);
  let own: Vec<_> = folders.iter().map(|folder| apart.name(folder)).collect();
  assert_eq!(own, names);
}

#[test]
fn apart_are_projects_by_the_nearest_folder_that_differs() {
  are(
    &[r"E:\client-a\website", r"E:\client-b\website", r"E:\client-b\shop"],
    &["website · client-a", "website · client-b", "shop"],
  );
  are(
    &[r"E:\client-a\app\web", r"E:\client-b\app\web\"],
    &["web · client-a", "web · client-b"],
  );
  are(&["/home/kim/web", "/home/web"], &["web · kim", "web · home"]);
  are(
    &[r"E:\web", r"D:\web", r"D:\old\web"],
    &["web · E:", "web · D:", "web · old"],
  );
  are(&["/web", "/srv/web"], &["web · /", "web · srv"]);
}

#[test]
fn apart_are_projects_of_which_no_single_folder_tells_all() {
  are(
    &["/x/a/web", "/y/a/web", "/x/b/web", "/y/b/web"],
    &["web · x/a", "web · y/a", "web · x/b", "web · y/b"],
  );
  are(
    &["/x/a/web", "/y/a/web", "/x/b/web"],
    &["web · x", "web · y", "web · b"],
  );
}

#[test]
fn apart_are_not_folders_that_only_look_alike() {
  are(&["D:", r"E:\"], &["D:", "E:"]);
  are(&["web"], &["web"]);
  are(&["web", "/srv/web"], &["web", "web · srv"]);
}

fn says(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |letter: char| ('\u{E000}'..='\u{F8FF}').contains(&letter);
  screen.text(id).replace(is_symbol, "").trim().to_owned()
}

#[test]
fn apart_are_projects_wherever_they_are_named() {
  let stage = Stage::drawn();
  stage.change(|world| {
    world
      .settings
      .projects
      .extend([OF_A, OF_B, OF_OFFICE, OF_FERRIES].map(|folder| Project {
        folder: folder.to_owned(),
        ..Project::default()
      }));
    for (id, project) in [(PRICES, OF_A), (PRICES + 1, OF_B), (PRICES + 2, OF_FERRIES)] {
      world
        .chats
        .push(Conversation::new(id, project, "Prices are wrong", now()));
    }
  });
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::NewChat {
    project: Some(OF_B.to_owned()),
  });
  screen.settle();
  for folder in [OF_A, OF_FERRIES] {
    screen.click(&format!("project-{folder}"));
  }
  screen.settle();
  let row = |folder: &str| format!("project-{folder}");
  assert_eq!(says(&screen, &row(OF_A)), "website · client-a · 1");
  assert_eq!(says(&screen, &row(OF_B)), "website · client-b");
  assert_eq!(says(&screen, &row(r"E:\code\ferry-times")), "ferry-times");
  assert_eq!(says(&screen, "under-box-project"), "website · client-b");
  let row = screen.bounds(&row(OF_FERRIES));
  assert_eq!(screen.sticks_out_of("sidebar"), [""; 0], "{row:?}");
  screen.leave();
  screen.picture("apart-chats");

  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  screen.write("prices client-a");
  screen.settle();
  assert_eq!(screen.ids("search-chats-2"), ["search-chats-2001"]);
  assert!(says(&screen, "search-chats-2001").starts_with("Prices are wrong · website · client-a"));
  screen.picture("apart-search");
  screen.key("Escape");
  screen.settle();

  screen.desk.places.go(Place::Settings(Page::General));
  screen.settle();
  assert_eq!(says(&screen, &format!("settings-{OF_A}")), "website · client-a");
  assert_eq!(says(&screen, r"settings-E:\code\ferry-times"), "ferry-times");
  screen.picture("apart-settings");

  stage.change(|world| world.settings.projects.retain(|own| own.folder != OF_A));
  screen.settle();
  assert_eq!(says(&screen, &format!("settings-{OF_B}")), "website");
}
