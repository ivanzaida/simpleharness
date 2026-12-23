//! What Codex reads from files during a turn, in a folder that goes with this.

use std::io;
use std::path::PathBuf;

use tempfile::TempDir;

use crate::agent::{AgentError, Turns};
use crate::tools::Image;

pub struct Files {
  folder: TempDir,
  pictures: Vec<String>,
}

impl Files {
  /// Blocks. `list` is the list of models, and `instructions` all of what the model is told.
  pub fn write(turns: &Turns, list: &str, instructions: &str, pictures: &[Image]) -> Result<Self, AgentError> {
    let names = pictures
      .iter()
      .zip(1..)
      .map(|(picture, number)| Ok(format!("picture-{number}.{}", ending(&picture.media_type)?)))
      .collect::<Result<Vec<_>, AgentError>>()?;
    let write = || -> io::Result<TempDir> {
      // The model is told the names of the pictures and of this folder, and there is nobody's name in either.
      let folder = turns.begin()?;
      std::fs::write(folder.path().join(LIST), list)?;
      std::fs::write(folder.path().join(INSTRUCTIONS), instructions)?;
      std::fs::create_dir(folder.path().join(EMPTY))?;
      for (name, picture) in names.iter().zip(pictures) {
        std::fs::write(folder.path().join(name), &picture.bytes)?;
      }
      Ok(folder)
    };
    let folder =
      write().map_err(|error| AgentError::Failed(format!("The files for Codex could not be saved: {error}.")))?;
    let within = folder.path().file_name().unwrap_or_default().to_string_lossy();
    let pictures = names.iter().map(|name| format!("{within}/{name}")).collect();
    Ok(Self { folder, pictures })
  }

  pub fn list(&self) -> PathBuf {
    self.folder.path().join(LIST)
  }

  pub fn instructions(&self) -> PathBuf {
    self.folder.path().join(INSTRUCTIONS)
  }

  /// A folder with nothing in it.
  pub fn empty(&self) -> PathBuf {
    self.folder.path().join(EMPTY)
  }

  /// Here is nothing, not even a folder.
  pub fn nowhere(&self) -> PathBuf {
    self.folder.path().join("no-repository")
  }

  /// The pictures as seen from the folder that has all turns in it, [`Turns::path`]. Codex tells the model the path it was
  /// given, and a whole one would hold the name of the person.
  pub fn pictures(&self) -> &[String] {
    &self.pictures
  }
}

const LIST: &str = "models.json";
const INSTRUCTIONS: &str = "instructions.md";
const EMPTY: &str = "empty";

/// Codex looks into the file to see what it is. What it cannot read it leaves out and only tells the model, so the
/// person hears of it here.
fn ending(media_type: &str) -> Result<&'static str, AgentError> {
  match media_type {
    "image/png" => Ok("png"),
    "image/jpeg" => Ok("jpg"),
    "image/gif" => Ok("gif"),
    "image/webp" => Ok("webp"),
    other => Err(AgentError::Failed(format!(
      "Codex cannot look at a picture of the kind `{other}`. It takes PNG, JPEG, GIF and WebP."
    ))),
  }
}
