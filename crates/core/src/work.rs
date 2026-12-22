//! What the runner does for its windows: every message of theirs is answered here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_link::messages::{Ask, Messages, Refusal, Reply};
use simpleharness_link::serve::{Service, Window};

use crate::browser;
use crate::keys::Keys;
use crate::tools::web_search::Engine;
use room::Agents;

pub mod room;

/// What the runner works with outside its own folder. Tests and `prove` put something else there, so that nothing of the
/// person's is touched.
pub struct Means {
  pub keys: Arc<dyn Keys>,
  /// The person's own folder, where they keep skills for all projects.
  pub home: Option<PathBuf>,
  pub agents: Arc<dyn Agents>,
  pub browser: browser::Options,
  pub engine: Engine,
}

impl Means {
  /// Those of the person who runs it.
  pub fn of_this_computer() -> Self {
    unimplemented!("task 20 of modules/finish-core.md")
  }
}

/// All that the runner does. Dropping it ends everything that runs.
pub struct Work;

impl Work {
  /// `folder` is where the runner has its data, and nobody else may use it meanwhile. The error is for the person, in whole
  /// sentences.
  pub async fn open(_folder: &Path, _means: Means) -> Result<Self, String> {
    unimplemented!("task 20 of modules/finish-core.md")
  }

  /// Ends what runs and waits until it is gone, also the browser.
  pub async fn close(&self) {
    unimplemented!("task 20 of modules/finish-core.md")
  }
}

impl Service for Work {
  type Talk = Messages;

  fn answer<'a>(&'a self, _window: &'a Window<Messages>, _ask: Ask) -> BoxFuture<'a, Result<Reply, Refusal>> {
    unimplemented!("task 20 of modules/finish-core.md")
  }

  fn works(&self) -> bool {
    unimplemented!("task 20 of modules/finish-core.md")
  }
}
