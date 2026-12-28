use std::fmt::Display;
use std::path::PathBuf;
use std::time::Duration;
use std::{fs, io};

use simpleharness_core::tools::log::Record;
use simpleharness_link::chat::ChatId;
use simpleharness_link::local::{Pipe, PipeError};
use simpleharness_link::messages::{Ask, Messages};
use simpleharness_link::window::Link;
use tempfile::TempDir;
use tokio::time::{Instant, sleep, timeout};

use super::runner::{StandIns, local};

const PATIENCE: Duration = Duration::from_secs(30);

pub struct Trial(TempDir);

impl Trial {
  pub fn begin() -> io::Result<Self> {
    let folder = tempfile::Builder::new().prefix("simpleharness-prove-").tempdir()?;
    let trial = Self(folder);
    fs::create_dir(trial.project())?;
    Ok(trial)
  }

  #[cfg(windows)]
  /// `TEMP` can be written in short names or lead through a link, and what other programs tell are the real paths.
  pub fn folder(&self) -> io::Result<PathBuf> {
    Ok(simpleharness_core::tools::path::plain(&self.0.path().canonicalize()?).into())
  }

  pub fn project(&self) -> PathBuf {
    self.0.path().join("project")
  }

  pub fn data(&self) -> PathBuf {
    self.0.path().join("data")
  }

  #[cfg(windows)]
  /// Beside the project, so that no agent reads it with its other tools without asking.
  pub fn files(&self) -> io::Result<PathBuf> {
    let folder = self.folder()?.join("files");
    fs::create_dir(&folder)?;
    Ok(folder)
  }

  /// A line that is cut off is an error. While the agents work, the last one can be.
  pub fn log(&self, chat: ChatId) -> io::Result<Vec<Record>> {
    let text = match fs::read_to_string(self.data().join("calls").join(format!("{chat}.jsonl"))) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
      text => text?,
    };
    text.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
  }

  pub async fn end(self) -> Result<(), String> {
    let place = self.stop().await?;
    self.remove(place).await
  }

  /// Whoever has the place of the runner keeps every other one away from this folder.
  pub async fn stop(&self) -> Result<Pipe, String> {
    let last = Instant::now() + PATIENCE;
    let mut stopped = false;
    loop {
      match Pipe::claim(&self.data()).await {
        Ok(place) => return Ok(place),
        Err(PipeError::Taken { .. }) if Instant::now() < last => {
          stopped = stopped || self.stop_all().await;
        }
        Err(error) => return Err(self.left(&error)),
      }
    }
  }

  pub async fn remove(self, place: Pipe) -> Result<(), String> {
    let last = Instant::now() + PATIENCE;
    while let Err(error) = fs::remove_dir_all(self.0.path()) {
      if Instant::now() >= last {
        return Err(self.left(&format!("{error}.")));
      }
      sleep(Duration::from_millis(50)).await;
    }
    drop(place);
    Ok(())
  }

  fn left(&self, why: &dyn Display) -> String {
    format!("`{}` could not be removed: {why}", self.0.path().display())
  }

  /// The runner then ends by itself, a few seconds after its last window.
  async fn stop_all(&self) -> bool {
    let Ok(runner) = local(&self.data(), &StandIns::default()) else {
      return false;
    };
    let stop = async {
      let (link, _heard) = Link::<Messages>::open(&runner).await?;
      link.ask(Ask::StopAll).await
    };
    matches!(timeout(PATIENCE, stop).await, Ok(Ok(_)))
  }
}
