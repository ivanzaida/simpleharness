use std::path::Path;
use std::sync::Arc;

use super::Installer;

pub fn installer() -> Option<Arc<dyn Installer>> {
  None
}

pub fn sweep(_: &Path) {}
