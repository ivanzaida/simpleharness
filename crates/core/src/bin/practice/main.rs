//! A runner whose agents only practise, so that everything in the window can be tried without anybody's account.
//!
//! It is the runner that we ship, started with the same argument: the same tools behind the same door, the same questions,
//! commands, database and link. Made up is only what a model would say. The first word of a message says what the agent
//! does, see [`words`].
//!
//! # Nothing of the person's is in its reach
//!
//! Whatever the environment says, there is no way from here to anybody's sign-ins, keys, skills, settings, browser or
//! chats. That rests on three things, and this file is where all of them happen:
//!
//! - [`means`] is everything that the runner works with outside its data folder, and each of it is ours. The real ones,
//!   `Means::of_this_computer`, `OfSettings` and `WindowsKeys`, are named nowhere in this program.
//! - [`alone::forget_the_person`] is the first thing that happens. After it the environment has nothing of the person's any
//!   more, for us and for every command that is started, and the folder of the user is an empty one of ours.
//! - [`Place::open`] refuses a data folder that somebody else has worked in, so it opens no chats but its own.
//!
//! What an agent says to anybody goes to [`site::Site`], which is on this computer and in this program. Only an MCP server
//! that somebody adds by hand is where they say, and gets what they typed for it.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use simpleharness_core::browser::Options;
use simpleharness_core::work::{Means, program};
use simpleharness_link::local::{self, Pipe};
use simpleharness_link::messages::Messages;
use tokio::runtime::Runtime;

mod accounts;
mod alone;
mod children;
#[path = "../../../tests/all/support/keys.rs"]
#[allow(clippy::unwrap_used, dead_code)]
mod keys;
mod models;
mod place;
mod project;
mod scene;
mod site;
mod start;
mod told;
mod words;

use accounts::Practising;
use keys::MemoryKeys;
use place::{Opened, Place};
use site::{OnlyHere, Site};

/// Before the folder of a project and the data folder: writes a small project there, puts it into the settings, and ends.
const PROJECT: &str = "--project";
/// Alone: is the MCP server that does not work.
const BROKEN_SERVER: &str = "--broken-server";

fn main() -> ExitCode {
  let mut given: Vec<OsString> = env::args_os().skip(1).collect();
  if given == [BROKEN_SERVER] {
    eprintln!("connecting to postgres://localhost:5432/ferries");
    eprintln!("error: connection refused, is the database running?");
    return ExitCode::FAILURE;
  }
  let project = match given.as_slice() {
    [first, _, _] if first == PROJECT => Some(PathBuf::from(given.remove(1))),
    _ => None,
  };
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
        None => run(&folder),
      }
    });
  done.unwrap_or_else(|why| {
    eprintln!("{why}");
    ExitCode::FAILURE
  })
}

/// All that the runner has outside its data folder.
fn means(place: &Place, site: &Site, keys: &Arc<MemoryKeys>) -> Means {
  Means {
    // In the memory, and gone with this program.
    keys: keys.clone(),
    // An empty folder below our data, in which nobody has a skill.
    home: Some(place.home()),
    // They start no program and ask nobody. A real one is never made, also not for an account that is added later.
    agents: Arc::new(Practising {
      place: place.clone(),
      site: site.clone(),
      keys: keys.clone(),
    }),
    // The program that is installed, without a window and with a profile of its own that is empty and removed again. Wherever
    // it wants to go, it comes to our site.
    browser: Options {
      profiles: place.browser(),
      net: Some(Arc::new(OnlyHere(site.port()))),
      ..Options::default()
    },
    // A page of our site.
    engine: site.engine(),
  }
}

/// Works until no window is there and nothing is left to do, like every runner.
fn run(folder: &Path) -> Result<ExitCode, String> {
  let keys = Arc::new(MemoryKeys::default());
  let opened = Place::open(folder).and_then(|opened| {
    let Opened::Ours(place) = opened else { return Ok(None) };
    children::end_with_us().map_err(|error| format!("What the runner starts would not end with it: {error}."))?;
    let site = start::begin(&place, &keys)?;
    Ok(Some((place, site)))
  });
  match opened {
    Ok(Some((place, site))) => Ok(program::run(folder, means(&place, &site, &keys))),
    // As the runner that we ship does it: another one is there already, and that is no fault.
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
      local::refuse::<Messages>(&mut pipe, why).await;
    }
  });
}

/// For `dev.py run`: the next runner for this data folder has the project.
fn prepare(folder: &Path, project: &Path) -> Result<ExitCode, String> {
  let Opened::Ours(place) = Place::open(folder)? else {
    return Err(format!("A runner works in {}. End it first.", folder.display()));
  };
  start::begin(&place, &Arc::default())?;
  project::write(project).map_err(|error| format!("{} cannot be written: {error}.", project.display()))?;
  start::add_project(&place, project)?;
  Ok(ExitCode::SUCCESS)
}
