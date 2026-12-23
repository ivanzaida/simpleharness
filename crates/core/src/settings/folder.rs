//! What a folder is that the person wants to add or to trust.

use std::path::Path;

use simpleharness_link::project::Folder;

use super::{SettingsError, blocking, refused};
use crate::tools::path::{kind_of, plain};

/// Finds a folder by any of its paths. On a share that can take a while.
pub(crate) async fn find(folder: String) -> Result<Folder, SettingsError> {
  let find = move || {
    let path = Path::new(&folder);
    // A relative one would depend on where the runner was started.
    let found = path.is_absolute().then(|| path.canonicalize().ok());
    match found.flatten().filter(|found| found.is_dir()) {
      Some(found) => Ok(Folder {
        path: plain(&found),
        kind: kind_of(&found),
      }),
      None => refused(format!("There is no folder `{folder}`. Give its whole path.")),
    }
  };
  blocking(find).await
}
