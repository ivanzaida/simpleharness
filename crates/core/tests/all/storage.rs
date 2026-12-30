#![cfg(windows)]

use std::cell::{Cell, RefCell};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use simpleharness_core::storage::{Step, Stopped, clears, fits, look, moves, settles, size};
use simpleharness_link::data_folder::{DATABASE, FILE, Home};
use tempfile::TempDir;

const LIST: &str = "moved.list";

struct Pc {
  all: TempDir,
  /// The one from before anything could be moved, in which the small file lies as well.
  old: PathBuf,
  new: PathBuf,
}

type Seen = Vec<(String, String)>;

impl Pc {
  fn new() -> Self {
    let all = tempfile::tempdir().unwrap();
    let (old, new) = (all.path().join("old"), all.path().join("disk/simpleharness/data"));
    fs::create_dir_all(all.path().join("disk")).unwrap();
    for (file, text) in [
      (DATABASE, "chats"),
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
    moves(&self.home(), &self.old, &self.new, goes_on)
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
  let real = |folder: PathBuf| fs::canonicalize(folder).unwrap();
  assert_eq!(leads("to the project"), real(pc.all.path().join("project")));
  assert_eq!(leads("to the accounts"), real(pc.new.join("accounts")));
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
  let filled = pc.home().read().unwrap().unwrap().filled.unwrap();
  fs::rename(&pulled_out, &disk).unwrap();
  assert!(clears(&filled));
  assert_eq!(pc.starts(), pc.old);
  pc.only_the_old_one_is_there(&before);
}

#[test]
fn storage_shows_the_whole_path_before_anything_is_made() {
  let pc = Pc::new();
  let disk = pc.all.path().join("disk");
  let real = |folder: &Path| {
    let real = fs::canonicalize(folder).unwrap();
    real.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
  };
  assert_eq!(
    look(&pc.old, &disk, 9).unwrap().folder,
    real(&disk),
    "an empty one is taken as it is"
  );
  fs::write(disk.join("photo.png"), "photo").unwrap();
  let target = look(&pc.old, &disk, 9).unwrap();
  assert_eq!(target.folder, format!(r"{}\simpleharness\data", real(&disk)));
  assert!(target.free > 0 && target.size == 9);
  assert_eq!(fs::read_dir(&disk).unwrap().count(), 1);

  fs::create_dir_all(&pc.new).unwrap();
  fs::write(pc.new.join("else.txt"), "something else").unwrap();
  let target = look(&pc.old, &disk, 9).unwrap();
  assert_eq!(target.folder, format!(r"{}\simpleharness\data 2", real(&disk)));
}

#[test]
fn storage_refuses_a_folder_that_will_not_do() {
  let pc = Pc::new();
  let around = pc.all.path();
  let disk = around.join("disk");
  let why = |chosen: &Path, size: u64| look(&pc.old, chosen, size).unwrap_err().key;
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
  fs::write(pc.new.join(DATABASE), "of another copy").unwrap();
  for chosen in [&disk, &disk.join("simpleharness"), &pc.new] {
    assert_eq!(why(chosen, 0), "storage.other_copy", "{chosen:?}");
  }
  let other = fits(&pc.old, &pc.new.join("deeper"), 0).unwrap_err();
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
