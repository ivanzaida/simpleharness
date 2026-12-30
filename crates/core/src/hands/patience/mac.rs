use std::time::Instant;

use super::{AT_ONCE, BEAT, LONGEST_ANSWER};
use crate::hands::mac::ax;
use crate::hands::{Handle, Stop, Trouble, window};

/// `false` if it hangs. One that tells nobody anything passes.
pub fn answers(window: Handle, stop: &Stop) -> Result<bool, Trouble> {
  let ends = Instant::now() + LONGEST_ANSWER;
  loop {
    stop.check()?;
    let process = window::process_of(window);
    if process == 0 {
      return Err(Trouble::Closed);
    }
    if ax::answers(process, AT_ONCE) {
      return Ok(true);
    }
    if Instant::now() >= ends {
      return Ok(false);
    }
    stop.wait(BEAT)?;
  }
}
