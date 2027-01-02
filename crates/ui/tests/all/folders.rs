use std::sync::{Arc, Mutex};

use lurq::core::Signal;
use simpleharness_link::folders::{Places, Subfolder};
use simpleharness_link::settings::Theme;
use simpleharness_ui::folders::{Folders, Opened};
use simpleharness_ui::signals::set;

use crate::controls::Paper;

struct Shown {
  paper: Paper,
  folders: Folders,
  heard: Arc<Mutex<Vec<String>>>,
}

fn opened(path: &str, names: impl IntoIterator<Item = String>) -> Opened {
  let folder = |name| Subfolder {
    name,
    ..Subfolder::default()
  };
  Opened {
    path: path.to_owned(),
    above: Some("/home".to_owned()),
    places: Places {
      home: Some("/home/kim".to_owned()),
      own: vec!["/home/kim/Desktop".to_owned()],
      drives: vec!["/".to_owned()],
    },
    all: Arc::new(names.into_iter().map(folder).collect()),
    left_out: 0,
    trouble: None,
  }
}

impl Shown {
  fn of(now: Opened) -> Self {
    let heard = Arc::<Mutex<Vec<String>>>::default();
    let hears = heard.clone();
    let folders = Folders {
      id: "folders".into(),
      path: Signal::new(now.path.clone()),
      opened: Signal::new(Some(Arc::new(now))),
      is_opening: Signal::new(false),
      chosen: Signal::new(None),
      is_making: Signal::new(false),
      new_name: Signal::new(String::new()),
      on_open: Arc::new(move |path: &str| hears.lock().unwrap().push(path.to_owned())),
    };
    let draws = folders.clone();
    let mut paper = Paper::of(Theme::Dark, move || draws.clone());
    paper.settle();
    Self { paper, folders, heard }
  }

  fn heard(&self) -> Vec<String> {
    std::mem::take(&mut self.heard.lock().unwrap())
  }

  fn keys(&mut self, keys: &str) -> Option<String> {
    for key in keys.split(' ') {
      self.paper.key(key);
    }
    self.paper.settle();
    self.folders.chosen.get_untracked().map(|name| name.to_string())
  }
}

fn names(many: usize) -> impl Iterator<Item = String> {
  (0..many).map(|at| format!("tide-{at:05}"))
}

#[test]
fn folders_are_chosen_and_opened_with_the_keys() {
  let mut shown = Shown::of(opened("/home/kim", ["code", "maps", "tides"].map(str::to_owned)));
  // The focus is in the field of the path.
  assert_eq!(shown.keys("Up").as_deref(), Some("tides"));
  assert_eq!(shown.keys("Up Up Up").as_deref(), Some("code"));
  assert_eq!(shown.keys("Down").as_deref(), Some("maps"));
  shown.keys("Enter");
  assert_eq!(shown.heard(), [] as [String; 0], "this path is open already");
  shown.paper.click("folders-path");
  shown.keys("End");
  shown.paper.write("/code/app ");
  shown.keys("Enter");
  assert_eq!(shown.heard(), ["/home/kim/code/app"]);

  shown.paper.click("folders-in-maps");
  assert_eq!(shown.keys("Right").as_deref(), Some("maps"));
  assert_eq!(shown.heard(), ["/home/kim/maps"]);
  shown.keys("Left");
  assert_eq!(shown.heard(), ["/home"]);
  assert_eq!(shown.keys("End").as_deref(), Some("tides"));
  shown.paper.double_click("folders-in-code");
  assert_eq!(shown.heard(), ["/home/kim/code"]);
  shown.paper.click("folders-place-1");
  assert_eq!(shown.heard(), ["/home/kim/Desktop"]);
  let is_lit = |shown: &mut Shown, at: usize| {
    shown
      .paper
      .said(&format!("folders-place-{at}"), "a11y_selected")
      .is_some()
  };
  assert_eq!([0, 1, 2].map(|at| is_lit(&mut shown, at)), [true, false, false]);
}

#[test]
fn folders_get_a_new_one_with_a_name() {
  let mut shown = Shown::of(opened("/home/kim", ["code".to_owned()]));
  set(&shown.folders.is_making, true);
  shown.paper.settle();
  shown.paper.write("tides");
  assert_eq!(shown.folders.new_name.get_untracked(), "tides");
  shown.keys("Esc");
  assert!(!shown.paper.is_there("folders-new"));
  set(&shown.folders.is_making, true);
  shown.paper.settle();
  shown.paper.click("folders-in-code");
  shown.paper.settle();
  assert!(!shown.paper.is_there("folders-new"), "another one was chosen");
}

#[test]
fn folders_draw_no_more_of_twenty_thousand_than_of_a_hundred() {
  let drawn = |many| {
    let mut shown = Shown::of(opened("/home/kim", names(many)));
    assert_eq!(shown.keys("Up"), names(many).last());
    let rows = shown.paper.ids("folders-in-");
    assert!(
      rows.contains(&format!("folders-in-tide-{:05}", many - 1)),
      "the last one is not in view"
    );
    rows.len()
  };
  assert_eq!(drawn(20_000), drawn(100));
}
