use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::local::{self, Pipe, PipeError};
use simpleharness_link::messages::Messages;
use tokio::runtime::Builder;
use tokio::time::timeout;

use super::{Means, Work, log};
use crate::process::{Limit, leave_no_crash_report, limit_this_program, show_no_box};
use crate::update::Ready;

/// A window that comes meanwhile has to wait this long for the next runner.
const FAREWELL: Duration = Duration::from_secs(10);

/// `path` is `Err` if the PATH of the person could not be had, which can be said only once there is a log.
pub fn run(folder: &Path, means: Means, path: Result<(), String>) -> ExitCode {
  show_no_box();
  leave_no_crash_report();
  let failed = |why: String| {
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
  if let Err(error) = path {
    tracing::warn!(%error, "programs that the person has installed may not be found");
  }
  if let Err(error) = limit_this_program(Limit::ChildrenEndWithUs) {
    // Work goes on: only a child that is just being made when we are killed would be left.
    tracing::warn!(%error, "what the runner starts may not end with it");
  }
  let (code, update) = runtime.block_on(serve(&mut pipe, folder, means));
  runtime.shutdown_timeout(FAREWELL);
  if let Some(update) = update {
    tracing::info!("an update is installed");
    update.installs(folder);
  }
  tracing::info!("the runner ends");
  // Last of all: the next runner starts now.
  drop(pipe);
  code
}

async fn serve(pipe: &mut Pipe, folder: &Path, means: Means) -> (ExitCode, Option<Ready>) {
  let work = match Work::open(folder, means).await {
    Ok(work) => Arc::new(work),
    Err(why) => {
      tracing::error!(error = %why, "the runner cannot work");
      local::refuse::<Messages>(pipe, &why).await;
      return (ExitCode::FAILURE, None);
    }
  };
  local::serve(pipe, work.clone()).await;
  let update = work.take_update();
  if timeout(FAREWELL, work.close()).await.is_err() {
    tracing::warn!("something does not end, and is cut off");
  }
  (ExitCode::SUCCESS, update)
}
