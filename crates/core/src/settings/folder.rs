use std::path::Path;

use simpleharness_link::project::Folder;
use simpleharness_link::told;

use super::{SettingsError, blocking, refused};
use crate::tools::path::{kind_of, plain};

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
      None => refused(told!("settings.no_folder", folder)),
    }
  };
  blocking(find).await
}
