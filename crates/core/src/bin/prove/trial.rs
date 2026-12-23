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

  pub fn project(&self) -> PathBuf {
    self.0.path().join("project")
  }

  pub fn data(&self) -> PathBuf {
    self.0.path().join("data")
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
    let folder = self.0.path().to_owned();
    let left = |why: String| format!("`{}` could not be removed: {why}", folder.display());
    let last = Instant::now() + PATIENCE;
    let mut stopped = false;
    // Whoever has the place of the runner keeps every other one away from this folder.
    let place = loop {
      match Pipe::claim(&self.data()).await {
        Ok(place) => break place,
        Err(PipeError::Taken { .. }) if Instant::now() < last => {
          stopped = stopped || self.stop_all().await;
        }
        Err(error) => return Err(left(error.to_string())),
      }
    };
    while let Err(error) = fs::remove_dir_all(&folder) {
      if Instant::now() >= last {
        return Err(left(format!("{error}.")));
      }
      sleep(Duration::from_millis(50)).await;
    }
    drop(place);
    Ok(())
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
