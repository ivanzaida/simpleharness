//! One try: a folder with a project for the agents and the data of the runner, and what there is to see in it afterwards.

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

/// How long the runner may take to end, and then what it had started to let go of its files.
const PATIENCE: Duration = Duration::from_secs(30);

pub struct Trial(TempDir);

impl Trial {
  pub fn begin() -> io::Result<Self> {
    let folder = tempfile::Builder::new().prefix("simpleharness-prove-").tempdir()?;
    let trial = Self(folder);
    fs::create_dir(trial.project())?;
    Ok(trial)
  }

  /// Where the agents work. It is empty until the proof puts something there.
  pub fn project(&self) -> PathBuf {
    self.0.path().join("project")
  }

  /// Where the runner keeps its data.
  pub fn data(&self) -> PathBuf {
    self.0.path().join("data")
  }

  /// Every call of a tool in this chat, as far as they are over or begun by now. A line that is cut off is an error, for
  /// it could be the one that matters; while the agents work, the last one can be.
  pub fn log(&self, chat: ChatId) -> io::Result<Vec<Record>> {
    let text = match fs::read_to_string(self.data().join("calls").join(format!("{chat}.jsonl"))) {
      // Nobody has called anything, and the verdict says what that means.
      Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
      text => text?,
    };
    text.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
  }

  /// Ends the runner with all that still works, and removes the folder. The error says what is left.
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
