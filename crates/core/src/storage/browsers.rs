use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use simpleharness_link::told;

use super::{Step, Stopped, asks, shown, system};

const GO_BY_THEMSELVES: Duration = Duration::from_secs(15);
const GO_BY_FORCE: Duration = Duration::from_secs(5);
const LOOKS_AGAIN: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Browsers {
  pub is_ours: bool,
  pub is_of_another: bool,
}

/// A browser of the app goes on for a moment after its window, and holds its files as long.
pub fn are_gone(folder: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<(), Stopped> {
  let mut left = left_after(GO_BY_THEMSELVES, folder, goes_on)?;
  if left.is_ours && !left.is_of_another {
    tracing::warn!("the browser does not end by itself, and is ended");
    if let Err(error) = system::ends_our_browser(folder) {
      tracing::warn!(%error, "the browser cannot be ended");
    }
    left = left_after(GO_BY_FORCE, folder, goes_on)?;
  }
  match left {
    Browsers {
      is_of_another: true, ..
    } => Err(told!("storage.in_use", folder = shown(folder)).into()),
    Browsers { is_ours: true, .. } => Err(told!("storage.browser_stays").into()),
    _ => Ok(()),
  }
}

fn left_after(patience: Duration, folder: &Path, goes_on: &dyn Fn(Step) -> bool) -> Result<Browsers, Stopped> {
  let begun = Instant::now();
  loop {
    let left = system::browsers_in(folder).unwrap_or_else(|error| {
      tracing::warn!(%error, "nobody knows whether the browser still runs");
      Browsers {
        is_ours: true,
        is_of_another: false,
      }
    });
    if left == Browsers::default() || begun.elapsed() >= patience {
      return Ok(left);
    }
    asks(goes_on, Step::Waits)?;
    sleep(LOOKS_AGAIN);
  }
}
