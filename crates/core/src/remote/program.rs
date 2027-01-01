use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_devices::{Gives, Keeper, Means};
use simpleharness_link::data_folder::{HOME, Home};
#[cfg(debug_assertions)]
use simpleharness_link::devices::PRACTICE;
use simpleharness_link::devices::RUNNER;
use simpleharness_link::local::{self, Local, Pipe, PipeError};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told::Told;
use tokio::runtime::Builder;
use tokio::task::spawn_blocking;
use tokio_util::task::AbortOnDropHandle;

use super::at_sign_in::command;
use super::{AtSignIn, GivesWay, OfSystem, Phones, Pipes, UpdatesHere};
use crate::keys::{Keys, SystemKeys};
use crate::process::{leave_no_crash_report, show_no_box};
use crate::work::log;

pub fn run() -> ExitCode {
  show_no_box();
  leave_no_crash_report();
  let given: Vec<OsString> = env::args_os().skip(1).collect();
  let after = |name: &str| {
    let pair = given.windows(2).find(|pair| pair[0] == name);
    pair.map(|pair| PathBuf::from(&pair[1]))
  };
  let (Some(home), Some(runner), Some(folder)) = (after(HOME), after(RUNNER), given.last().map(PathBuf::from)) else {
    eprintln!("This program of simpleharness is started by its window, or at the sign-in.");
    return ExitCode::from(2);
  };
  match serve(&home, &runner, folder, &given) {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      eprintln!("{error}");
      tracing::error!(%error, "it cannot go on");
      ExitCode::FAILURE
    }
  }
}

fn serve(home: &Path, runner: &Path, folder: PathBuf, given: &[OsString]) -> io::Result<()> {
  let runtime = Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
  runtime.block_on(async {
    let mut pipe = match Pipe::claim(&folder).await {
      Ok(pipe) => pipe,
      Err(PipeError::Taken { .. }) => return Ok(()),
      Err(PipeError::Failed { source, .. }) => return Err(source),
    };
    log::keep_in(&folder);
    tracing::info!(
      version = env!("CARGO_PKG_VERSION"),
      "the connection to the relay begins"
    );
    let at_sign_in = match cfg!(debug_assertions) {
      true => AtSignIn::Never,
      false => {
        let program = env::current_exe()?;
        let (of_home, of_runner) = (Path::new(HOME), Path::new(RUNNER));
        AtSignIn::Starts(command(&[&program, of_home, home, of_runner, runner, &folder])?)
      }
    };
    let runner = GivesWay::new(Arc::new(OfThisComputer {
      program: runner.into(),
      home: home.into(),
    }));
    let (keeper, remote) = Keeper::new(Means {
      safe: Arc::new(OfSystem(keys(given, &folder))),
      gives: Gives::Computer {
        phones: {
          let runner = runner.clone();
          Arc::new(move |phone| Arc::new(Phones::new(runner.clone(), phone)))
        },
        updates: UpdatesHere::new(runner.clone()),
        runner,
      },
      doors: Box::new(Pipes::new(folder.clone())),
      is_there: Box::new(move |is_there| at_sign_in.set(is_there)),
      name: name_of_this_computer(),
      version: env!("CARGO_PKG_VERSION").into(),
      folder,
    })?;
    let keeping = AbortOnDropHandle::new(tokio::spawn(keeper.keep()));
    local::serve(&mut pipe, remote).await;
    drop(keeping);
    tracing::info!("the connection to the relay ends");
    Ok(())
  })
}

fn name_of_this_computer() -> String {
  let told = env::var("COMPUTERNAME").or_else(|_| env::var("HOSTNAME"));
  told.unwrap_or_else(|_| "simpleharness".into())
}

#[cfg(debug_assertions)]
fn keys(given: &[OsString], folder: &Path) -> Arc<dyn Keys> {
  match given.iter().any(|argument| argument == PRACTICE) {
    true => Arc::new(practice::FileKeys(folder.into())),
    false => Arc::new(SystemKeys::default()),
  }
}

#[cfg(not(debug_assertions))]
fn keys(_: &[OsString], _: &Path) -> Arc<dyn Keys> {
  Arc::new(SystemKeys::default())
}

/// The data can move, so it is looked up each time where they lie.
struct OfThisComputer {
  program: PathBuf,
  home: PathBuf,
}

impl Runner for OfThisComputer {
  fn name(&self) -> &str {
    Local::NAME
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let home = self.home.clone();
      let failed = |why: Told| RunnerError::NotStarted {
        name: Local::NAME.into(),
        why,
      };
      if cfg!(target_os = "macos") {
        return Local::new(&self.program, home).reach().await;
      }
      let beside = self.program.parent().filter(|_| !cfg!(debug_assertions));
      let beside = beside.map(Path::to_owned);
      let found = spawn_blocking(move || Home::new(home, beside.as_deref()).find()).await;
      let found = found.map_err(|error| failed(Told::said(error.to_string())))?;
      let folder = found.map_err(|missing| RunnerError::NoData { why: missing.told() })?;
      let local = Local::new(&self.program, folder).arg(HOME).arg(&self.home);
      local.reach().await
    })
  }
}

#[cfg(debug_assertions)]
mod practice {
  use std::path::PathBuf;
  use std::{fs, io};

  use crate::keys::Keys;
  use crate::secret::Secret;

  pub struct FileKeys(pub PathBuf);

  impl Keys for FileKeys {
    fn read(&self, name: &str) -> io::Result<Option<Secret>> {
      match fs::read_to_string(self.0.join(name)) {
        Ok(text) => Ok(Some(Secret::new(text))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
      }
    }

    fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
      fs::create_dir_all(&self.0)?;
      fs::write(self.0.join(name), secret.reveal())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
      match fs::remove_file(self.0.join(name)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
      }
    }
  }
}
