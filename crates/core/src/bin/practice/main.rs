//! Nothing of the person's is in its reach: `Means::of_this_computer`, `OfSettings` and `WindowsKeys` are named
//! nowhere. Only a server that somebody adds by hand is where they say, and gets what they typed for it.

use std::env;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Arc;

use simpleharness_core::browser::Options;
use simpleharness_core::imports::Others;
use simpleharness_core::storage;
use simpleharness_core::terminal::Shell;
use simpleharness_core::tools::computer;
use simpleharness_core::tools::computer::Start;
use simpleharness_core::work::notices::Nobody;
use simpleharness_core::work::on_screen::stand_in;
use simpleharness_core::work::usage::NOT_TWICE_WITHIN;
use simpleharness_core::work::{Means, program};
use simpleharness_link::data_folder::HOME;
use simpleharness_link::local::{self, Pipe};
use simpleharness_link::messages::Messages;
use simpleharness_link::told::Told;
use tokio::runtime::Runtime;

mod accounts;
mod alone;
mod clock;
#[path = "../../../tests/all/support/keys.rs"]
#[allow(clippy::unwrap_used, dead_code)]
mod keys;
#[path = "../../../tests/all/support/windows.rs"]
#[allow(clippy::unwrap_used, dead_code)]
mod made_up;
mod models;
mod place;
#[path = "../../../tests/all/support/shell.rs"]
#[allow(clippy::unwrap_used)]
mod played_shell;
mod programs;
mod project;
mod scene;
mod site;
mod skills;
mod start;
mod told;
mod usage;
mod words;

use accounts::Practising;
use clock::AheadClock;
use keys::MemoryKeys;
use place::{Opened, Place};
use site::{OnlyHere, Site};

/// Before the folder of a project and the data folder.
const PROJECT: &str = "--project";
const BROKEN_SERVER: &str = "--broken-server";
const HANDS: &str = "--hands";
/// Before the file into which goes what a screen would show.
const SCREEN: &str = "--screen";
/// By itself, or before the program that it is to play.
const SHELL: &str = "--shell";

fn main() -> ExitCode {
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--decode-picture")) {
    return simpleharness_core::work::decode_picture();
  }
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(simpleharness_link::data_folder::CHECKS)) {
    return simpleharness_core::store::checks(std::env::args_os().nth(2));
  }
  #[cfg(feature = "testing")]
  if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(simpleharness_core::update::ERRANDS)) {
    return simpleharness_core::update::runs_errands(std::env::args_os().skip(2));
  }
  let mut given: Vec<OsString> = env::args_os().skip(1).collect();
  if given == [BROKEN_SERVER] {
    eprintln!("connecting to postgres://localhost:5432/ferries");
    eprintln!("error: connection refused, is the database running?");
    return ExitCode::FAILURE;
  }
  match given.as_slice() {
    [first] if first == HANDS => programs::hands(),
    [first, file] if first == SCREEN => stand_in(Some(Path::new(file))),
    [first] if first == SHELL => played_shell::plays_shell(starts_played, |_, _| false),
    [first, role] if first == SHELL => played_shell::plays(&role.to_string_lossy()),
    _ => {}
  }
  let project = match given.as_slice() {
    [first, _, _] if first == PROJECT => Some(PathBuf::from(given.remove(1))),
    _ => None,
  };
  let home = match given.as_slice() {
    [first, _, _] if first == HOME => Some(PathBuf::from(given.remove(1))),
    _ => None,
  };
  let storage = home.map(|home| storage::Means {
    opens_the_app: opens_the_app(home.clone()),
    home,
  });
  let Some(folder) = given.pop() else {
    eprintln!("Give the folder where this runner keeps its data.");
    return ExitCode::from(2);
  };
  let done = std::path::absolute(folder)
    .map_err(|error| format!("The data folder has no such path: {error}."))
    .and_then(|folder| {
      alone::forget_the_person(&Place::home_in(&folder));
      match project {
        Some(project) => prepare(&folder, &project),
        None => run(&folder, storage),
      }
    });
  done.unwrap_or_else(|why| {
    eprintln!("{why}");
    ExitCode::FAILURE
  })
}

fn means(place: &Place, site: &Site, keys: &Arc<MemoryKeys>, storage: Option<storage::Means>) -> Means {
  Means {
    keys: keys.clone(),
    home: Some(place.home()),
    agents: Arc::new(Practising {
      place: place.clone(),
      site: site.clone(),
      keys: keys.clone(),
    }),
    // It is the program that is installed, but wherever it wants to go, it comes to our site.
    browser: Options {
      profiles: place.browser(),
      net: Some(Arc::new(OnlyHere(site.port()))),
      ..Options::default()
    },
    searchers: None,
    usage_not_twice_within: NOT_TWICE_WITHIN,
    notifier: Arc::new(Nobody),
    clock: Arc::new(AheadClock::begin(place.clock())),
    git: None,
    computer: made_up_programs(place),
    updates: None,
    storage,
    others: Others::in_home(&place.home()),
    reports: None,
    shell: place.has_played_shell().then(|| Shell {
      program: own_program(),
      arguments: vec![SHELL.into()],
      name: "Ferry shell".into(),
    }),
  }
}

fn starts_played(role: &str) -> Child {
  let started = Command::new(own_program()).args([SHELL, role]).spawn();
  started.expect("it is the program that runs already")
}

/// No program of the person is looked at or touched, and nothing is drawn on their screen.
fn made_up_programs(place: &Place) -> computer::Means {
  computer::Means {
    simulated_apps: true,
    hands: Start {
      program: own_program(),
      arguments: vec![HANDS.into()],
    },
    screen: Start {
      program: own_program(),
      arguments: vec![SCREEN.into(), place.screen().into()],
    },
    ..computer::Means::default()
  }
}

/// With what the window was started with, before it is forgotten here. The windows of the tests are in their own programs, and they count here.
fn opens_the_app(home: PathBuf) -> Arc<dyn Fn() -> io::Result<()> + Send + Sync> {
  let given: Vec<_> = env::vars_os().collect();
  let is_driven = env::var_os("SIMPLEHARNESS_DRIVEN").is_some_and(|value| value == "1");
  Arc::new(move || {
    if is_driven {
      let window = env::current_exe()?.with_file_name(format!("simpleharness{}", env::consts::EXE_SUFFIX));
      let nothing = Stdio::null;
      let mut window = Command::new(window);
      window.env_clear().envs(given.clone());
      window.stdin(nothing()).stdout(nothing()).stderr(nothing());
      #[cfg(windows)]
      simpleharness_core::process::let_children_outlive_this_program()?;
      window.spawn()?;
      return Ok(());
    }
    let mut opened = OpenOptions::new().create(true).append(true).open(home.join("opened"))?;
    opened.write_all(b".")
  })
}

fn own_program() -> PathBuf {
  env::current_exe().unwrap_or_default()
}

fn run(folder: &Path, storage: Option<storage::Means>) -> Result<ExitCode, String> {
  let keys = Arc::new(MemoryKeys::default());
  let opened = Place::open(folder).and_then(|opened| {
    let Opened::Ours(place) = opened else { return Ok(None) };
    let site = start::begin(&place, &keys)?;
    Ok(Some((place, site)))
  });
  match opened {
    Ok(Some((place, site))) => Ok(program::run(folder, means(&place, &site, &keys, storage), Ok(()))),
    // Another one is there already, and that is no fault.
    Ok(None) => Ok(ExitCode::SUCCESS),
    Err(why) => {
      tell_the_window(folder, &why);
      Err(why)
    }
  }
}

/// Whoever started us waits for a runner, and would only see that it ended.
fn tell_the_window(folder: &Path, why: &str) {
  let Ok(runtime) = Runtime::new() else { return };
  runtime.block_on(async {
    if let Ok(mut pipe) = Pipe::claim(folder).await {
      local::refuse::<Messages>(&mut pipe, &Told::said(why)).await;
    }
  });
}

fn prepare(folder: &Path, project: &Path) -> Result<ExitCode, String> {
  let Opened::Ours(place) = Place::open(folder)? else {
    return Err(format!("A runner works in {}. End it first.", folder.display()));
  };
  start::begin(&place, &Arc::default())?;
  project::write(project).map_err(|error| format!("{} cannot be written: {error}.", project.display()))?;
  start::add_project(&place, project)?;
  Ok(ExitCode::SUCCESS)
}
