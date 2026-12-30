use std::path::Path;
use std::process::{Command, Stdio};

use crate::hands::look::at_original_path;
use crate::hands::mac::bundle;
use crate::hands::{App, Program, Trouble};

const OPENS: &str = "/usr/bin/open";

/// macOS starts it itself, so it does not end with us and asks for permissions in its own name.
pub fn start(app: &App) -> Result<(), Trouble> {
  let refused = |why: String| Err(Trouble::Refused(why));
  let Program::File(path) = &app.program else {
    return refused(format!("{} cannot be opened here.", app.name));
  };
  let path = Path::new(path);
  if !bundle::is_one(path) || !path.is_dir() {
    return refused(format!("{} is not installed any more: its program is gone.", app.name));
  }
  if !at_original_path(path) {
    return refused(format!(
      "{} is not at the verified location any more. Open it again.",
      app.name
    ));
  }
  let mut opens = Command::new(OPENS);
  // The person keeps the front.
  opens.arg("-g").arg("-a").arg(path).stdin(Stdio::null());
  match opens.output() {
    Ok(done) if done.status.success() => Ok(()),
    Ok(done) => refused(format!(
      "macOS could not start {}: {}",
      app.name,
      String::from_utf8_lossy(&done.stderr).trim()
    )),
    Err(error) => refused(format!("macOS could not start {}: {error}", app.name)),
  }
}
