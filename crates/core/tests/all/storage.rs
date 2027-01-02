#![cfg(windows)]

use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use simpleharness_core::storage::{Step, Stopped, WorkedIn, clears, fits, look, moves, settles, size};
use simpleharness_link::data_folder::{DATABASE, FILE, Home, rights};
use tempfile::TempDir;

use crate::paths::raw_junction;
use crate::support::files::link_to_folder;
use crate::support::share::Share;

mod browsers;

const LIST: &str = "moved.list";
const DATA: &str = "SQLite format 3\0............................................\0\0\0\x01 chats";

fn real(folder: &Path) -> PathBuf {
  let real = fs::canonicalize(folder).unwrap();
  real.to_str().unwrap().trim_start_matches(r"\\?\").into()
}

struct Pc {
  all: TempDir,
  /// The one from before anything could be moved, in which the small file lies as well.
  old: PathBuf,
  new: PathBuf,
}

type Seen = Vec<(String, String)>;

impl Pc {
  fn new() -> Self {
    let all = tempfile::tempdir_in(real(&std::env::temp_dir())).unwrap();
    let (old, new) = (all.path().join("old"), all.path().join(r"disk\simpleharness\data"));
    fs::create_dir_all(all.path().join("disk")).unwrap();
    for (file, text) in [
      (DATABASE, DATA),
      ("accounts/main/sign-in.json", "made up"),
      ("web/pages/cookies", "pages"),
      ("runner.log", "log"),
      ("empty.txt", ""),
      ("a name with ä and 船.png", "picture"),
    ] {
      let file = old.join(file);
      fs::create_dir_all(file.parent().unwrap()).unwrap();
      fs::write(file, text).unwrap();
    }
    fs::write(old.join("large"), vec![7; 2_500_000]).unwrap();
    fs::create_dir(old.join("nothing in it")).unwrap();
    let packed = old.join("web/packed");
    fs::write(&packed, "read only").unwrap();
    let mut rights = fs::metadata(&packed).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(&packed, rights).unwrap();
    let project = all.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("own.txt"), "of the person").unwrap();
    junction(&old.join("to the project"), &project);
    junction(&old.join("to the accounts"), &old.join("accounts"));
    let pc = Self { all, old, new };
    assert_eq!(pc.home().find().unwrap(), pc.old);
    pc
  }

  fn home(&self) -> Home {
    Home::new(&self.old, None)
  }

  fn moves(&self, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
    moves(&self.home(), &self.old, &self.new, &[], goes_on)
  }

  /// As the next start does it.
  fn starts(&self) -> PathBuf {
    let folder = self.home().find().unwrap();
    let mut place = self.home().read().unwrap().unwrap();
    place.is_begun = true;
    self.home().write(&place).unwrap();
    assert!(settles(&self.home(), &folder).unwrap());
    let place = self.home().read().unwrap().unwrap();
    assert!(place.before.is_none() && place.filled.is_none(), "{place:?}");
    folder
  }

  fn project_is_whole(&self) {
    let own = self.all.path().join("project/own.txt");
    assert_eq!(fs::read_to_string(own).unwrap(), "of the person");
  }

  #[track_caller]
  fn only_the_old_one_is_there(&self, before: &Seen) {
    assert_eq!(&seen(&self.old), before);
    let disk = self.all.path().join("disk");
    assert_eq!(fs::read_dir(disk).unwrap().count(), 0, "something half copied is left");
    self.project_is_whole();
  }

  #[track_caller]
  fn only_the_new_one_is_there(&self, before: &Seen) {
    assert_eq!(&seen(&self.new), before);
    let left: Vec<_> = fs::read_dir(&self.old)
      .unwrap()
      .map(|own| own.unwrap().file_name())
      .collect();
    assert_eq!(left, [FILE]);
    self.project_is_whole();
  }
}

fn junction(link: &Path, target: &Path) {
  let mut cmd = Command::new("cmd");
  cmd.args(["/d", "/c", "mklink", "/J"]).arg(link).arg(target);
  let made = cmd.output().unwrap();
  assert!(made.status.success(), "{made:?}");
}

/// Of a link only that it is one: where it leads is looked at in a test of its own.
fn seen(folder: &Path) -> Seen {
  let (mut all, mut folders) = (Vec::new(), vec![folder.to_owned()]);
  while let Some(within) = folders.pop() {
    for entry in fs::read_dir(within).unwrap() {
      let path = entry.unwrap().path();
      let found = fs::symlink_metadata(&path).unwrap();
      let what = if found.is_symlink() {
        "a link".to_owned()
      } else if found.is_dir() {
        folders.push(path.clone());
        "a folder".to_owned()
      } else {
        let text = fs::read(&path).unwrap();
        format!("{} {} {text:?}", found.permissions().readonly(), text.len())
      };
      let name = path.strip_prefix(folder).unwrap().to_str().unwrap().to_owned();
      if name != FILE && name != LIST {
        all.push((name, what));
      }
    }
  }
  all.sort();
  all
}

fn steps() -> Vec<Step> {
  let (pc, steps) = (Pc::new(), RefCell::new(Vec::new()));
  let moved = pc.moves(&|step| {
    steps.borrow_mut().push(step);
    true
  });
  moved.unwrap();
  steps.into_inner()
}

#[test]
fn storage_moves_everything_and_deletes_the_old_only_after_the_new_one_was_begun() {
  let pc = Pc::new();
  let before = seen(&pc.old);
  let changed = fs::metadata(pc.old.join(DATABASE)).unwrap().modified().unwrap();
  pc.moves(&|_| true).unwrap();
  assert_eq!(seen(&pc.old), before);
  assert_eq!(seen(&pc.new), before);
  assert_eq!(
    fs::metadata(pc.new.join(DATABASE)).unwrap().modified().unwrap(),
    changed
  );

  let folder = pc.home().find().unwrap();
  assert_eq!(folder, pc.new);
  assert!(settles(&pc.home(), &folder).unwrap());
  assert_eq!(seen(&pc.old), before, "nobody has worked in the new one yet");

  assert_eq!(pc.starts(), pc.new);
  pc.only_the_new_one_is_there(&before);
  assert!(!pc.new.join(LIST).exists());
}

#[test]
fn storage_is_one_whole_folder_wherever_the_move_ends() {
  let steps = steps();
  let written = steps.len() - 1;
  assert_eq!(steps[written], Step::Written);
  assert!(steps.len() > 8, "{steps:?}");
  for (last, step) in steps.iter().enumerate() {
    let ends = |falls: bool| {
      let (pc, count) = (Pc::new(), Cell::new(0));
      let before = seen(&pc.old);
      let goes_on = |_: Step| {
        let is_last = count.replace(count.get() + 1) == last;
        assert!(!(falls && is_last), "the power is gone");
        !is_last
      };
      let ended = catch_unwind(AssertUnwindSafe(|| pc.moves(&goes_on)));
      assert_eq!(ended.is_err(), falls, "{step:?}");
      if let Ok(ended) = ended {
        assert_eq!(ended.is_ok(), last == written, "{step:?}");
        if last < written {
          pc.only_the_old_one_is_there(&before);
          assert!(pc.home().read().unwrap().unwrap().not_moved.is_none());
        }
      }
      let folder = pc.starts();
      if last == written {
        assert_eq!(folder, pc.new);
        pc.only_the_new_one_is_there(&before);
      } else {
        assert_eq!(folder, pc.old, "{step:?}");
        pc.only_the_old_one_is_there(&before);
        let why = pc.home().read().unwrap().unwrap().not_moved;
        assert_eq!(why.map(|why| why.key), falls.then(|| "storage.broken_off".into()));
        pc.moves(&|_| true).unwrap();
        pc.starts();
        pc.only_the_new_one_is_there(&before);
      }
    };
    ends(false);
    ends(true);
  }
}

#[test]
fn storage_links_lead_where_they_led_and_nothing_behind_them_is_touched() {
  let pc = Pc::new();
  assert!(size(&pc.old) < 2_600_000);
  pc.moves(&|_| true).unwrap();
  assert!(!pc.new.join("to the project/own.txt.copy").exists());
  let leads = |link: &str| fs::canonicalize(pc.new.join(link)).unwrap();
  let there = |folder: PathBuf| fs::canonicalize(folder).unwrap();
  assert_eq!(leads("to the project"), there(pc.all.path().join("project")));
  assert_eq!(leads("to the accounts"), there(pc.new.join("accounts")));
  pc.starts();
  pc.project_is_whole();
}

#[test]
fn storage_that_goes_on_changing_is_copied_as_it_is_at_last() {
  let pc = Pc::new();
  let is_first = Cell::new(true);
  let late = pc.old.join("web/late");
  let changes = |step: Step| {
    if matches!(step, Step::Copied { .. }) && is_first.replace(false) {
      fs::write(&late, "came later").unwrap();
      fs::write(pc.old.join("accounts/main/sign-in.json"), "made up anew").unwrap();
      fs::remove_file(pc.old.join("empty.txt")).unwrap();
    }
    true
  };
  pc.moves(&changes).unwrap();
  let after = seen(&pc.old);
  assert_eq!(seen(&pc.new), after);
  pc.starts();
  pc.only_the_new_one_is_there(&after);
}

#[test]
fn storage_leaves_alone_what_somebody_else_has_put_there() {
  let pc = Pc::new();
  let puts = |step: Step| {
    if matches!(step, Step::Compared) {
      fs::write(pc.new.join("mine.txt"), "mine").unwrap();
    }
    !matches!(step, Step::Compared)
  };
  assert!(matches!(pc.moves(&puts), Err(Stopped::Cancelled)));
  assert_eq!(
    seen(&pc.new),
    [("mine.txt".to_owned(), "false 4 [109, 105, 110, 101]".to_owned())]
  );

  let pc = Pc::new();
  pc.moves(&|_| true).unwrap();
  fs::write(pc.old.join("accounts/mine.txt"), "mine").unwrap();
  pc.starts();
  assert_eq!(fs::read_to_string(pc.old.join("accounts/mine.txt")).unwrap(), "mine");
}

#[test]
fn storage_that_is_still_in_use_is_said_and_stays() {
  let pc = Pc::new();
  let before = seen(&pc.old);
  let locked = pc.old.join("accounts/main/sign-in.json");
  let held = RefCell::new(None);
  let holds = |step: Step| {
    if matches!(step, Step::Listed { .. }) {
      use std::os::windows::fs::OpenOptionsExt;
      let file = fs::OpenOptions::new().read(true).share_mode(0).open(&locked);
      held.replace(Some(file.unwrap()));
    }
    true
  };
  let Err(Stopped::Failed(why)) = pc.moves(&holds) else {
    panic!("it moved")
  };
  assert_eq!(why.key, "storage.not_read");
  assert!(why.sentence.contains("sign-in.json"), "{}", why.sentence);
  drop(held);
  assert_eq!(pc.home().read().unwrap().unwrap().not_moved, Some(why));
  pc.only_the_old_one_is_there(&before);
}

#[test]
fn storage_goes_back_if_the_new_folder_is_gone_before_it_was_begun() {
  let pc = Pc::new();
  let before = seen(&pc.old);
  pc.moves(&|_| true).unwrap();
  let disk = pc.all.path().join("disk");
  let pulled_out = pc.all.path().join("pulled out");
  fs::rename(&disk, &pulled_out).unwrap();
  assert_eq!(pc.home().find().unwrap(), pc.old);
  fs::rename(&pulled_out, &disk).unwrap();
  let copied = seen(&pc.new);
  assert_eq!(pc.starts(), pc.old);
  assert_eq!((seen(&pc.old), seen(&pc.new)), (before, copied));
  pc.project_is_whole();
}

#[test]
fn storage_that_was_put_in_place_is_no_longer_ours_to_delete() {
  for is_chosen in [false, true] {
    let pc = Pc::new();
    pc.moves(&|_| true).unwrap();
    let stage = pc.new.join(pc.home().read().unwrap().unwrap().filled.unwrap().stage);
    // As after a loss of power, when the disk did not keep that it was removed.
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("large"), "half").unwrap();
    fs::remove_file(pc.new.join(DATABASE)).unwrap();
    fs::write(pc.new.join("runner.log"), "of somebody else").unwrap();
    if is_chosen {
      pc.home().choose(&pc.old).unwrap();
    }
    assert_eq!(pc.starts(), pc.old);
    assert!(!stage.exists());
    let left = seen(&pc.new);
    assert_eq!(pc.starts(), pc.old);
    assert_eq!(seen(&pc.new), left);
    assert_eq!(
      fs::read_to_string(pc.new.join("runner.log")).unwrap(),
      "of somebody else"
    );
    assert!(pc.new.join("accounts/main/sign-in.json").exists());
    assert!(pc.new.join("large").exists());
  }
}

#[test]
fn storage_never_goes_into_a_project_or_a_folder_that_one_trusts() {
  let pc = Pc::new();
  let all = pc.all.path();
  let project = all.join("project");
  let (inside, link) = (project.join("Pictures"), all.join("link"));
  fs::create_dir(&inside).unwrap();
  junction(&link, &inside);
  let project_by_link = all.join("project by link");
  junction(&project_by_link, &project);
  let before = (seen(&pc.old), seen(&project));
  let chosen = [
    project.clone(),
    inside.clone(),
    link.clone(),
    all.join(r"disk\..\project\Pictures"),
    all.join(r"PROJECT\pictures"),
    Path::new(r"\\?\").join(&inside),
  ];
  let other = WorkedIn::Project(all.join("gone"));
  let spelled = [project.clone(), project_by_link, all.join("Project")];
  let cases = spelled.iter().flat_map(|own| {
    [
      (own, WorkedIn::Project(own.clone()), "storage.in_project"),
      (own, WorkedIn::Trusted(own.clone()), "storage.in_trusted"),
    ]
  });
  for (own, one, key) in cases {
    let worked_in = [other.clone(), one];
    for chosen in &chosen {
      let why = look(&pc.old, chosen, &worked_in, 0).unwrap_err();
      assert_eq!(why.key, key, "{chosen:?} in {own:?}");
      assert!(why.sentence.contains(own.to_str().unwrap()), "{}", why.sentence);
    }
    for to in [&inside, &project.join(r"simpleharness\data")] {
      let moved = moves(&pc.home(), &pc.old, to, &worked_in, &|step| {
        assert_eq!(step, Step::Waits);
        true
      });
      let Err(Stopped::Failed(why)) = moved else {
        panic!("it moved to {to:?}")
      };
      assert_eq!(why.key, key, "{to:?}");
    }
  }
  assert_eq!((seen(&pc.old), seen(&project)), before);
  assert_eq!(pc.home().find().unwrap(), pc.old);

  let to_come = WorkedIn::Project(all.join(r"disk\simpleharness"));
  fs::write(all.join(r"disk\photo.png"), "photo").unwrap();
  let why = look(&pc.old, &all.join("disk"), &[to_come], 0).unwrap_err();
  assert_eq!(why.key, "storage.in_project", "one whose folder is not there now");
}

#[test]
fn storage_goes_beside_and_around_where_agents_work() {
  let pc = Pc::new();
  let all = pc.all.path();
  let (beside, around) = (all.join("project 2"), all.join("around"));
  let worked_in = [
    WorkedIn::Project(all.join("project")),
    WorkedIn::Project(around.join("project")),
    WorkedIn::Trusted(around.join("trusted")),
  ];
  fs::create_dir(&beside).unwrap();
  fs::create_dir_all(around.join("trusted")).unwrap();
  let goes_to = |chosen: &Path| PathBuf::from(look(&pc.old, chosen, &worked_in, 0).unwrap().folder);
  assert_eq!(goes_to(&beside), beside, "its name only begins the same");
  assert_eq!(goes_to(&around), around.join(r"simpleharness\data"));
  let before = seen(&pc.old);
  moves(&pc.home(), &pc.old, &beside, &worked_in, &|_| true).unwrap();
  assert_eq!(seen(&beside), before);
}

#[test]
fn storage_shows_the_whole_path_before_anything_is_made() {
  let pc = Pc::new();
  let disk = pc.all.path().join("disk");
  let shown = disk.display();
  assert_eq!(
    look(&pc.old, &disk, &[], 9).unwrap().folder,
    shown.to_string(),
    "an empty one is taken as it is"
  );
  fs::write(disk.join("photo.png"), "photo").unwrap();
  let target = look(&pc.old, &disk, &[], 9).unwrap();
  assert_eq!(target.folder, format!(r"{shown}\simpleharness\data"));
  assert!(target.free > 0 && target.size == 9);
  assert_eq!(fs::read_dir(&disk).unwrap().count(), 1);

  fs::create_dir_all(&pc.new).unwrap();
  fs::write(pc.new.join("else.txt"), "something else").unwrap();
  let target = look(&pc.old, &disk, &[], 9).unwrap();
  assert_eq!(target.folder, format!(r"{shown}\simpleharness\data 2"));
}

#[test]
fn storage_refuses_a_folder_that_will_not_do() {
  let pc = Pc::new();
  let around = pc.all.path();
  let disk = around.join("disk");
  let why = |chosen: &Path, size: u64| look(&pc.old, chosen, &[], size).unwrap_err().key;
  assert_eq!(why(Path::new(r"\\harbour\ferries"), 0), "storage.network");
  assert_eq!(why(Path::new(r"\\?\UNC\harbour\ferries"), 0), "storage.network");
  assert_eq!(why(&around.join("nowhere"), 0), "storage.not_a_folder");
  assert_eq!(why(Path::new("disk"), 0), "storage.not_a_folder");
  assert_eq!(why(&pc.old, 0), "storage.same");
  assert_eq!(why(&pc.old.join("nothing in it"), 0), "storage.inside");
  assert_eq!(why(&pc.old.join("web"), 0), "storage.inside");
  let link = around.join("link");
  junction(&link, &pc.old.join("nothing in it"));
  assert_eq!(why(&link, 0), "storage.inside");
  assert_eq!(why(&disk, u64::MAX / 2), "storage.no_room");
  fs::create_dir_all(&pc.new).unwrap();
  fs::write(pc.new.join(DATABASE), DATA).unwrap();
  for chosen in [&disk, &disk.join("simpleharness"), &pc.new] {
    assert_eq!(why(chosen, 0), "storage.other_copy", "{chosen:?}");
  }
  let other = fits(&pc.old, &pc.new.join("deeper"), &[], 0).unwrap_err();
  assert_eq!(other.key, "storage.other_copy");

  let locked = around.join("locked");
  fs::create_dir(&locked).unwrap();
  let who = format!("{}:(WD,AD)", std::env::var("USERNAME").unwrap());
  let denies = Command::new("icacls")
    .arg(&locked)
    .args(["/deny", &who])
    .output()
    .unwrap();
  assert!(denies.status.success(), "{denies:?}");
  assert_eq!(why(&locked, 0), "storage.not_writable");
}

#[test]
fn storage_deletes_nothing_in_another_folder_with_the_path_of_the_old_one() {
  let pc = Pc::new();
  let (home, old) = (pc.all.path().join("home"), pc.all.path().join("from"));
  fs::create_dir(&old).unwrap();
  fs::write(old.join(DATABASE), DATA).unwrap();
  let home = Home::new(home, None);
  home.choose(&old).unwrap();
  moves(&home, &old, &pc.new, &[], &|_| true).unwrap();
  let mut place = home.read().unwrap().unwrap();
  place.is_begun = true;
  let mut on_another_disk = place.clone();
  on_another_disk.before.as_mut().unwrap().mark.disk ^= 1;
  home.write(&on_another_disk).unwrap();
  for _ in 0..2 {
    assert!(!settles(&home, &pc.new).unwrap(), "its own disk can come back");
    assert_eq!(fs::read_to_string(old.join(DATABASE)).unwrap(), DATA);
  }

  home.write(&place).unwrap();
  fs::rename(&old, pc.all.path().join("away")).unwrap();
  fs::create_dir(&old).unwrap();
  fs::write(old.join(DATABASE), DATA).unwrap();
  assert!(settles(&home, &pc.new).unwrap());
  assert_eq!(fs::read_to_string(old.join(DATABASE)).unwrap(), DATA);
}

#[test]
fn storage_deletes_nothing_in_another_folder_with_the_path_of_a_half_copy() {
  let pc = Pc::new();
  let falls = |step: Step| {
    assert!(!matches!(step, Step::Copied { .. }), "the power is gone");
    true
  };
  assert!(catch_unwind(AssertUnwindSafe(|| pc.moves(&falls))).is_err());
  let filled = pc.home().read().unwrap().unwrap().filled.unwrap();
  let mut on_another_disk = filled.clone();
  on_another_disk.disk ^= 1;
  on_another_disk.mark.as_mut().unwrap().disk ^= 1;
  let half = seen(&pc.new);
  assert!(!half.is_empty());
  assert!(!clears(&on_another_disk));
  assert_eq!(seen(&pc.new), half);

  let away = pc.new.with_file_name("away");
  fs::rename(&pc.new, &away).unwrap();
  fs::create_dir(&pc.new).unwrap();
  let stage = pc.new.join(&filled.stage);
  fs::create_dir(&stage).unwrap();
  for file in [DATABASE, LIST] {
    fs::copy(away.join(file), pc.new.join(file))
      .unwrap_or_else(|_| fs::write(pc.new.join(file), DATA).map(|()| 0).unwrap());
  }
  assert!(clears(&filled));
  assert_eq!(fs::read_dir(&pc.new).unwrap().count(), 3);
  fs::remove_dir_all(&pc.new).unwrap();
  fs::create_dir(&pc.new).unwrap();
  assert!(clears(&filled) && pc.new.exists());
}

#[test]
fn storage_that_waited_until_the_new_folder_was_filled_touches_nothing_there() {
  let pc = Pc::new();
  let before = seen(&pc.old);
  look(&pc.old, &pc.all.path().join("disk"), &[], 0).unwrap();
  fs::create_dir_all(pc.new.join("accounts")).unwrap();
  for file in ["large", "accounts/mine.txt"] {
    fs::write(pc.new.join(file), "mine").unwrap();
  }
  let there = seen(&pc.new);
  let Err(Stopped::Failed(why)) = pc.moves(&|_| true) else {
    panic!("it moved")
  };
  assert_eq!(why.key, "storage.not_empty");
  assert_eq!(seen(&pc.new), there);
  assert_eq!(pc.starts(), pc.old);
  assert_eq!((seen(&pc.new), seen(&pc.old)), (there, before));
}

#[test]
fn storage_never_writes_into_or_deletes_a_file_that_somebody_puts_there_meanwhile() {
  for at_the_listing in [true, false] {
    let pc = Pc::new();
    let before = seen(&pc.old);
    let is_first = Cell::new(true);
    let theirs = RefCell::new(Vec::new());
    let puts = |step: Step| {
      let is_now = match step {
        Step::Listed { .. } => at_the_listing,
        Step::Copied { .. } => !at_the_listing,
        _ => false,
      };
      if is_now && is_first.replace(false) {
        for (name, what) in &before {
          let there = pc.new.join(name);
          if !there.exists() && !what.starts_with('a') && there.parent().unwrap().is_dir() {
            fs::write(&there, "mine").unwrap();
            theirs.borrow_mut().push(there);
          }
        }
      }
      true
    };
    assert!(matches!(pc.moves(&puts), Err(Stopped::Failed(_))));
    let left = seen(&pc.new);
    let left = left.iter().filter(|(_, what)| what != "a folder").count();
    assert!(left > 0);
    assert_eq!(left, theirs.borrow().len(), "only theirs is left");
    for theirs in theirs.borrow().iter() {
      assert_eq!(fs::read_to_string(theirs).unwrap(), "mine");
    }
    assert_eq!(pc.starts(), pc.old);
    assert_eq!(seen(&pc.old), before);
  }
}

#[test]
fn storage_is_open_only_to_the_person_and_a_folder_gets_its_rights_back() {
  let pc = Pc::new();
  let shared = pc.all.path().join("shared");
  fs::create_dir(&shared).unwrap();
  let everybody = Command::new("icacls")
    .arg(&shared)
    .args(["/grant", "*S-1-1-0:(OI)(CI)F"])
    .output()
    .unwrap();
  assert!(everybody.status.success(), "{everybody:?}");
  let is_open = |path: &Path| rights(path).unwrap().contains(";;;WD)");
  let before = rights(&shared).unwrap();
  assert!(is_open(&shared));
  let goes = |goes_on: &dyn Fn(Step) -> bool| moves(&pc.home(), &pc.old, &shared, &[], goes_on);

  assert!(goes(&|step| !matches!(step, Step::Compared)).is_err());
  assert_eq!(rights(&shared).unwrap(), before);
  let falls = |step: Step| {
    assert!(!matches!(step, Step::Copied { .. }), "the power is gone");
    true
  };
  assert!(catch_unwind(AssertUnwindSafe(|| goes(&falls))).is_err());
  assert!(!is_open(&shared));
  assert_eq!(pc.starts(), pc.old);
  assert_eq!(rights(&shared).unwrap(), before);

  goes(&|_| true).unwrap();
  for own in ["", DATABASE, "accounts/main/sign-in.json"] {
    assert!(!is_open(&shared.join(own)), "{own}");
  }
}

#[test]
fn storage_goes_through_no_link_below_the_chosen_folder() {
  let pc = Pc::new();
  let (disk, elsewhere) = (pc.all.path().join("disk"), pc.all.path().join("elsewhere"));
  fs::create_dir(&elsewhere).unwrap();
  junction(&disk.join("simpleharness"), &elsewhere);
  for (from, to) in [(&disk, None), (&disk.join("simpleharness"), Some(&elsewhere))] {
    match to {
      None => assert_eq!(look(&pc.old, from, &[], 0).unwrap_err().key, "storage.leads_elsewhere"),
      Some(to) => assert_eq!(look(&pc.old, from, &[], 0).unwrap().folder, to.display().to_string()),
    }
  }
  let Err(Stopped::Failed(why)) = pc.moves(&|_| true) else {
    panic!("it moved")
  };
  assert_eq!(why.key, "storage.leads_elsewhere");
  assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// Had anybody asked the server, which does not exist, the folder would be none at all.
#[test]
fn storage_chosen_by_a_link_to_a_share_is_refused_without_following_it() {
  let pc = Pc::new();
  let all = pc.all.path();
  let path = |name: &str| all.join(name).to_str().unwrap().to_owned();
  raw_junction(&path("share"), r"\??\UNC\server.invalid\team");
  raw_junction(&path("twice"), &format!(r"\??\{}", path("share")));
  raw_junction(&path("around"), &format!(r"\??\{}", path("")));
  for chosen in [
    "share",
    "share.",
    r"share\maps",
    "twice",
    r"twice\maps",
    r"around\share\maps",
  ] {
    let why = look(&pc.old, &all.join(chosen), &[], 0).unwrap_err();
    assert_eq!(why.key, "storage.network", "{chosen}");
    assert!(why.sentence.contains(&path(chosen)), "{}", why.sentence);
  }
}

#[tokio::test]
async fn storage_chosen_on_a_share_asks_no_server() {
  let pc = Pc::new();
  let all = pc.all.path();
  let share = Share::open().await;
  let on_it = PathBuf::from(&share.path);
  let mut chosen = vec![on_it.clone(), on_it.join("git")];
  // Windows 11 follows no junction to a share, so only this would show that somebody goes there.
  match link_to_folder(&all.join("link"), &on_it) {
    // ERROR_PRIVILEGE_NOT_HELD
    Err(error) if error.raw_os_error() == Some(1314) => {
      eprintln!("skipped: Windows does not let this account make symbolic links");
    }
    made => {
      made.unwrap();
      raw_junction(all.join("around").to_str().unwrap(), &format!(r"\??\{}", all.display()));
      chosen.extend(["link", r"link\git", r"around\link\git"].map(|name| all.join(name)));
    }
  }
  for chosen in chosen {
    let why = look(&pc.old, &chosen, &[], 0).unwrap_err();
    assert_eq!(why.key, "storage.network", "{chosen:?}");
  }
  // A pipe lets in only one until its server listens again, and that has had no turn since.
  for file in [on_it.join("git"), on_it] {
    let opened = File::open(&file);
    assert!(opened.is_ok(), "somebody was at {file:?} before: {opened:?}");
  }
}

#[test]
fn storage_chosen_by_a_link_within_this_computer_goes_where_it_leads() {
  let pc = Pc::new();
  let all = pc.all.path();
  let path = |name: &str| all.join(name).to_str().unwrap().to_owned();
  let disk = path("disk");
  let (drive, rest) = disk.split_at(3);
  let volume = Command::new("mountvol").args([drive, "/L"]).output().unwrap();
  let volume = String::from_utf8(volume.stdout)
    .unwrap()
    .trim()
    .replacen(r"\\?\", r"\??\", 1);
  junction(&all.join("link"), &all.join("disk"));
  raw_junction(&path("twice"), &format!(r"\??\{}", path("link")));
  raw_junction(&path("by volume"), &format!("{volume}{rest}"));
  for chosen in ["link", "twice", "by volume"] {
    let target = look(&pc.old, &all.join(chosen), &[], 0).unwrap();
    assert_eq!(target.folder, path("disk"), "{chosen}");
  }
}

#[test]
fn storage_that_is_cut_off_deletes_nothing_that_was_restored_before_the_next_start() {
  let steps = steps();
  let copying = steps
    .iter()
    .position(|step| matches!(step, Step::Copied { .. }))
    .unwrap();
  let placing = steps
    .iter()
    .position(|step| matches!(step, Step::Placed { .. }))
    .unwrap();
  assert!(steps.contains(&Step::Placed { count: 5 }));
  for last in [copying, placing - 1, placing, placing + 2, placing + 4] {
    let (pc, count) = (Pc::new(), Cell::new(0));
    let before = seen(&pc.old);
    let falls = |_: Step| {
      assert!(count.replace(count.get() + 1) < last, "the power is gone");
      true
    };
    assert!(catch_unwind(AssertUnwindSafe(|| pc.moves(&falls))).is_err());
    let filled = pc.home().read().unwrap().unwrap().filled.unwrap();
    assert!(pc.new.join(&filled.stage).exists(), "{last}");
    let mut restored = Vec::new();
    for (name, what) in &before {
      let there = pc.new.join(name);
      let is_file = !what.starts_with('a');
      if is_file && !name.contains('\\') && !there.exists() {
        fs::write(&there, "restored").unwrap();
        restored.push(name.clone());
      }
    }
    assert!(!restored.is_empty());
    assert_eq!(pc.starts(), pc.old);
    assert_eq!(seen(&pc.old), before);
    let mut left: Vec<_> = seen(&pc.new).into_iter().map(|(name, _)| name).collect();
    restored.sort();
    left.sort();
    assert_eq!(left, restored, "{last}");
    for name in restored {
      assert_eq!(fs::read_to_string(pc.new.join(name)).unwrap(), "restored");
    }
  }
}
