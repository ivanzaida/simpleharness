use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::local::{self, Pipe, PipeError};
use simpleharness_link::messages::Messages;
use tokio::runtime::Builder;
use tokio::time::timeout;

use super::mover::Mover;
use super::{Means, Work, log, storing};
use crate::process::{Limit, leave_no_crash_report, limit_this_program, show_no_box};
use crate::storage;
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
  // The window looks for the folder once more if there is no runner, and not if one has let it in and refuses it.
  if let Err(why) = storing::is_what_was_moved(means.storage.as_ref(), folder) {
    return failed(why.sentence);
  }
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
  let storage = means.storage.clone();
  let (code, after) = runtime.block_on(serve(&mut pipe, folder, means));
  runtime.shutdown_timeout(FAREWELL);
  match after {
    After::Nothing => {}
    After::Installs(update) => {
      tracing::info!("an update is installed");
      update.installs(folder);
    }
    After::OpensTheApp => _ = opens_the_app(storage.as_ref()),
  }
  tracing::info!("the runner ends");
  // Last of all: the next runner starts now.
  drop(pipe);
  code
}

fn opens_the_app(storage: Option<&storage::Means>) -> bool {
  let Some(storage) = storage else { return false };
  let opened = (storage.opens_the_app)();
  if let Err(error) = &opened {
    tracing::error!(%error, "the app does not open again");
  }
  opened.is_ok()
}

enum After {
  Nothing,
  Installs(Box<Ready>),
  OpensTheApp,
}

async fn serve(pipe: &mut Pipe, folder: &Path, means: Means) -> (ExitCode, After) {
  let storage = means.storage.clone();
  if let Err(why) = storing::is_the_one(storage.as_ref(), folder) {
    local::refuse::<Messages>(pipe, &why).await;
    return (ExitCode::SUCCESS, After::Nothing);
  }
  let work = match Work::open(folder, means).await {
    Ok(work) => Arc::new(work),
    Err(why) => {
      tracing::error!(error = %why, "the runner cannot work");
      storing::goes_back(storage.as_ref(), &why);
      local::refuse::<Messages>(pipe, &why).await;
      return (ExitCode::FAILURE, After::Nothing);
    }
  };
  local::serve(pipe, work.clone()).await;
  let update = work.take_update();
  let ready = work.take_ready_to_move().await;
  if timeout(FAREWELL, work.close()).await.is_err() {
    tracing::warn!("something does not end, and is cut off");
  }
  let Some(ready) = ready else {
    return (
      ExitCode::SUCCESS,
      update.map_or(After::Nothing, |ready| After::Installs(Box::new(ready))),
    );
  };
  // With it the last connection to the database goes.
  drop(work);
  let mover = Mover::begins(ready, opens_the_app(storage.as_ref()));
  local::serve(pipe, mover.clone()).await;
  match mover.opens_the_app() {
    true => (ExitCode::SUCCESS, After::OpensTheApp),
    false => (ExitCode::SUCCESS, After::Nothing),
  }
}
