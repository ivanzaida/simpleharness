use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_link::data_folder::{HOME, Home, Missing, could_hold_data};
use simpleharness_link::devices::{FILE, FOLDER, PRACTICE, RUNNER};
use simpleharness_link::local::Local;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_ui::keys::IS_A_MAC;
use tokio::task::{JoinError, spawn_blocking};

#[derive(Clone)]
pub struct Data(Arc<Home>);

impl Data {
  pub fn new(home: Home) -> Self {
    Self(Arc::new(home))
  }

  /// Where it lay before it could be moved. What says where it is now lies there, and the way to this window hangs on it.
  pub fn home(&self) -> &Path {
    self.0.folder()
  }

  pub fn folder(&self) -> Result<PathBuf, Missing> {
    match IS_A_MAC {
      true => Ok(self.home().into()),
      false => self.0.find(),
    }
  }
}

pub struct OnThisComputer {
  program: PathBuf,
  data: Data,
}

/// Of the program that keeps the connection to the relay. It lies beside the runner, and starts that for the others.
pub fn keeper(runner: &Path, data: &Data, only_practises: bool) -> Local {
  let program = runner.with_file_name(format!("simpleharness-remote{}", env::consts::EXE_SUFFIX));
  let local = Local::new(program, keeps_in(data));
  let local = local.arg(HOME).arg(data.home()).arg(RUNNER).arg(runner);
  match only_practises {
    true => local.arg(PRACTICE),
    false => local,
  }
}

pub fn keeps_in(data: &Data) -> PathBuf {
  data.home().join(FOLDER)
}

pub fn has_a_relay(data: &Data) -> bool {
  keeps_in(data).join(FILE).exists()
}

impl OnThisComputer {
  pub fn new(program: PathBuf, data: Data) -> Self {
    Self { program, data }
  }

  async fn folder(&self) -> Result<PathBuf, RunnerError> {
    let data = self.data.clone();
    let found = spawn_blocking(move || data.folder()).await;
    let found = found.unwrap_or_else(|error| Err(Missing::File(error.into())));
    found.map_err(|missing| RunnerError::NoData { why: missing.told() })
  }

  fn local(&self, folder: &Path) -> Local {
    let local = Local::new(&self.program, folder);
    match IS_A_MAC {
      true => local,
      false => local.arg(HOME).arg(self.data.home()),
    }
  }
}

impl Runner for OnThisComputer {
  fn name(&self) -> &str {
    Local::NAME
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    Box::pin(async {
      let folder = self.folder().await?;
      let reached = self.local(&folder).reach().await;
      if let Err(RunnerError::NotStarted { .. }) = &reached {
        // It can have gone back to the folder from before the move.
        let now = self.folder().await?;
        if now != folder {
          return self.local(&now).reach().await;
        }
      }
      reached
    })
  }

  fn works_in(&self, folder: PathBuf) -> BoxFuture<'_, Result<(), Told>> {
    let home = self.data.0.clone();
    Box::pin(async move {
      let fault = |error: JoinError| Told::said(error.to_string());
      let chosen = folder.clone();
      let could = spawn_blocking(move || could_hold_data(&chosen).collect::<Vec<_>>()).await;
      for found in could.map_err(fault)? {
        if Local::holds_data(&self.program, &found).await? {
          return spawn_blocking(move || home.choose(&found)).await.map_err(fault)?;
        }
      }
      Err(told!("data_folder.no_data", folder = folder.display().to_string()))
    })
  }
}
