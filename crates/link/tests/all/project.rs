use serde_json::json;
use simpleharness_link::project::{OnComputer, Origin, as_one};

fn on(computer: &str, folder: &str, origin: Option<(&str, &str)>) -> OnComputer<String> {
  OnComputer {
    computer: computer.into(),
    folder: folder.into(),
    origin: origin.map(|(address, path)| Origin {
      address: address.into(),
      path: path.into(),
    }),
  }
}

#[track_caller]
fn are(projects: &[OnComputer<String>], expected: &[(&str, &[usize])]) {
  let found = as_one(projects.to_vec());
  let found: Vec<_> = found.iter().map(|one| (&*one.name, one.places.clone())).collect();
  let expected = expected.iter().map(|(name, places)| {
    let places: Vec<_> = places.iter().map(|at| projects[*at].clone()).collect();
    (*name, places)
  });
  assert_eq!(found, expected.collect::<Vec<_>>());
}

const APP: Option<(&str, &str)> = Some(("github.com/kim/app", ""));

#[test]
fn project_on_two_computers_is_one_where_it_first_stood() {
  let projects = [
    on("mac", "/code/notes", None),
    on("mac", "/code/app", APP),
    on("pc", r"E:\notes", None),
    on("pc", r"E:\app", APP),
    on("mini", "/srv/app/", APP),
    on("mini", "/srv/other", Some(("github.com/kim/other", ""))),
  ];
  are(
    &projects,
    &[("notes", &[0]), ("app", &[1, 3, 4]), ("notes", &[2]), ("other", &[5])],
  );
  are(&[], &[]);
}

#[test]
fn project_of_another_address_or_path_in_it_is_another() {
  let projects = [
    on("mac", "/app", APP),
    on("pc", "/app", Some(("github.com/lee/app", ""))),
    on("mini", "/app", Some(("github.com:8443/kim/app", ""))),
    on("third", "/app", Some(("github.com/kim/app", "web"))),
    on("fourth", "/web", Some(("github.com/kim/app", "web"))),
  ];
  are(
    &projects,
    &[("app", &[0]), ("app", &[1]), ("app", &[2]), ("app", &[3, 4])],
  );
}

#[test]
fn projects_of_one_computer_are_never_one() {
  are(
    &[on("mac", "/one/app", APP), on("mac", "/two/app", APP)],
    &[("app", &[0]), ("app", &[1])],
  );
  let projects = [
    on("mac", "/app", APP),
    on("mac", "/app-old", APP),
    on("pc", "/app-old", APP),
    on("pc", "/app", APP),
    on("pc", "/third", APP),
  ];
  // Otherwise the order in the settings would put `app` and `app-old` together.
  are(&projects, &[("app", &[0, 3]), ("app-old", &[1, 2]), ("third", &[4])]);
}

#[test]
fn project_in_folders_of_different_names_has_that_of_the_repository() {
  let projects = [
    on("mac", "/harness", APP),
    on("pc", r"E:\work", APP),
    on("mini", "/harness", APP),
  ];
  are(&projects, &[("app", &[0, 1, 2])]);
  are(&projects[..1], &[("harness", &[0])]);
}

#[test]
fn origin_from_an_older_computer_is_read() {
  let origin: Origin = serde_json::from_value(json!({"address": "github.com/kim/app"})).unwrap();
  assert_eq!(Some(origin), on("", "", APP).origin);
}
