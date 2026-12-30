use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use simpleharness_link::told;

use super::{Step, Stopped, asks, system};

const GO_BY_THEMSELVES: Duration = Duration::from_secs(15);
const GO_BY_FORCE: Duration = Duration::from_secs(5);
const LOOKS_AGAIN: Duration = Duration::from_millis(200);

/// A browser of the app goes on for a moment after its window, and holds its files as long.
pub fn are_gone(folder: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  if go_within(GO_BY_THEMSELVES, folder, goes_on)? {
    return Ok(());
  }
  tracing::warn!("the browser does not end by itself, and is ended");
  if let Err(error) = system::ends_browsers_in(folder) {
    tracing::warn!(%error, "the browser cannot be ended");
  }
  match go_within(GO_BY_FORCE, folder, goes_on)? {
    true => Ok(()),
    false => Err(told!("storage.browser_stays").into()),
  }
}

fn go_within(patience: Duration, folder: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<bool, Stopped> {
  let begun = Instant::now();
  loop {
    match system::has_browsers_in(folder) {
      Ok(false) => return Ok(true),
      Ok(true) => {}
      Err(error) => tracing::warn!(%error, "nobody knows whether the browser still runs"),
    }
    if begun.elapsed() >= patience {
      return Ok(false);
    }
    asks(goes_on, Step::Waits)?;
    sleep(LOOKS_AGAIN);
  }
}
