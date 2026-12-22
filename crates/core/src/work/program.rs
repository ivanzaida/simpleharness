//! The runner as a program, from its first step to its last.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::local::{self, Pipe, PipeError};
use simpleharness_link::messages::Messages;
use tokio::runtime::Builder;
use tokio::time::timeout;

use super::{Means, Work, log};

/// How long everything that runs may take to end. A window that comes meanwhile waits for the next runner, and Windows
/// ends the rest together with this program.
const FAREWELL: Duration = Duration::from_secs(10);

/// Does the work for this data folder until no window is there and nothing is left to do. Gives the code with which the
/// program has to end: 0 also if another runner is there already.
pub fn run(folder: &Path, means: Means) -> ExitCode {
  let failed = |why: String| {
    // Only somebody who has started it by hand can see this.
    eprintln!("{why}");
    ExitCode::FAILURE
  };
  let runtime = match Builder::new_multi_thread().enable_all().build() {
    Ok(runtime) => runtime,
    Err(error) => return failed(format!("The runner cannot begin: {error}")),
  };
  // Before anything in the folder is touched, or two runners could work with the same database.
  let mut pipe = match runtime.block_on(Pipe::claim(folder)) {
    Ok(pipe) => pipe,
    Err(PipeError::Taken { .. }) => return ExitCode::SUCCESS,
    Err(error) => return failed(error.to_string()),
  };
  log::keep_in(folder);
  tracing::info!(version = env!("CARGO_PKG_VERSION"), "the runner begins");
  let code = runtime.block_on(serve(&mut pipe, folder, means));
  // Ends every task that is left, and with it what it holds.
  runtime.shutdown_timeout(FAREWELL);
  tracing::info!("the runner ends");
  // Last of all: the next runner starts now.
  drop(pipe);
  code
}

async fn serve(pipe: &mut Pipe, folder: &Path, means: Means) -> ExitCode {
  let work = match Work::open(folder, means).await {
    Ok(work) => Arc::new(work),
    Err(why) => {
      tracing::error!(error = why, "the runner cannot work");
      local::refuse::<Messages>(pipe, &why).await;
      return ExitCode::FAILURE;
    }
  };
  local::serve(pipe, work.clone()).await;
  if timeout(FAREWELL, work.close()).await.is_err() {
    tracing::warn!("something does not end, and is cut off");
  }
  ExitCode::SUCCESS
}
