use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use simpleharness_core::work::room::OfSettings;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;

use super::near::near;
use super::screen::Screen;
use super::updates::nothing_comes;
use crate::support::repository::{git, git_init};

fn repository(folder: &Path, name: &str, origin: Option<&str>) -> PathBuf {
  let folder = folder.join(name);
  fs::create_dir(&folder).unwrap();
  git_init(&folder);
  if let Some(origin) = origin {
    git(&folder, &["remote", "add", "origin", origin]);
  }
  folder
}

fn address<'a>(screen: &'a Screen, project: &str) -> Option<&'a str> {
  Some(&screen.origins.get(project)?.as_ref()?.address)
}

#[test]
fn runner_tells_the_origins_of_all_projects_and_when_one_changes() {
  near(Arc::new(OfSettings), async |near| {
    let app = repository(&near.folder, "app", Some("https://kim:secret@github.com/kim/app.git"));
    let notes = repository(&near.folder, "notes", Some("git@github.com:kim/notes"));
    let alone = repository(&near.folder, "alone", None);
    let mut screen = Screen::following(near).await;
    let app_named = screen.add_project(&app).await;
    let notes_named = screen.add_project(&notes).await;
    let alone_named = screen.add_project(&alone).await;
    nothing_comes().await;
    assert!(screen.origins.is_empty(), "nobody has asked for them");
    screen.done(Ask::FollowOrigins).await;
    screen.until(|screen| screen.origins.len() == 3).await;
    assert_eq!(screen.origins[&alone_named], None);
    assert_eq!(address(&screen, &app_named), Some("github.com/kim/app"));
    assert_eq!(address(&screen, &notes_named), Some("github.com/kim/notes"));

    git(&alone, &["remote", "add", "origin", "https://gitlab.com/kim/alone"]);
    git(&app, &["remote", "set-url", "origin", "https://github.com/lee/app"]);
    git(&notes, &["remote", "remove", "origin"]);
    let mut other = Screen::following(near).await;
    other.done(Ask::FollowOrigins).await;
    for screen in [&mut screen, &mut other] {
      let is_told = |screen: &Screen| {
        address(screen, &app_named) == Some("github.com/lee/app")
          && address(screen, &alone_named) == Some("gitlab.com/kim/alone")
          && screen.origins.get(&notes_named) == Some(&None)
      };
      screen.until(is_told).await;
    }

    screen.change(Change::RemoveProject(app_named.clone())).await;
    screen.until(|screen| !screen.origins.contains_key(&app_named)).await;
    assert_eq!(screen.origins.len(), 2);
  });
}
