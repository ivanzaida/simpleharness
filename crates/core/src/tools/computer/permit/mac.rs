use std::fs::File;
use std::path::Path;

use crate::hands::mac::bundle;

/// The program in the app, whose signature speaks for the rest of it.
pub fn opened(app: &Path) -> Option<File> {
  let program = bundle::file_in(app);
  File::open(program.as_deref().unwrap_or(app)).ok()
}
