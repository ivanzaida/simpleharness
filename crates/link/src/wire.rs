use std::io;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

use crate::told;
use crate::told::Told;

pub const LONGEST: usize = 64 * MB;
// Taking a message out for editing and putting it back need more room than sending it.
pub const LONGEST_MESSAGE: usize = LONGEST - MB;
const MB: usize = 1024 * 1024;
pub(crate) const HEAD: usize = 4;
/// Windows keeps a whole write to a pipe in a memory of which it has little, so a long message goes in pieces.
const PIECE: usize = 64 * 1024;

/// None of them quotes the message: it can hold a key.
#[derive(Debug, thiserror::Error)]
pub enum WireError {
  #[error("{}", self.told())]
  TooLong { size: usize },
  #[error("{}", self.told())]
  NotJson,
  #[error("{}", self.told())]
  NotUnderstood { place: usize },
  #[error("{}", self.told())]
  Closed,
  #[error(transparent)]
  Way(#[from] io::Error),
}

impl WireError {
  pub fn told(&self) -> Told {
    match self {
      Self::TooLong { size } => told!("wire.too_long", size = size.div_ceil(MB), most = LONGEST / MB),
      Self::NotJson => told!("wire.not_json"),
      Self::NotUnderstood { place } => told!("wire.not_understood", place = place.to_string()),
      Self::Closed => told!("wire.closed"),
      Self::Way(error) => Told::said(error.to_string()),
    }
  }
}

pub(crate) fn pack(message: &impl Serialize) -> Result<Vec<u8>, WireError> {
  let mut packed = vec![0; HEAD];
  serde_json::to_writer(&mut packed, message).map_err(|_| WireError::NotJson)?;
  let size = packed.len() - HEAD;
  let length = u32::try_from(size).ok().filter(|_| size <= LONGEST);
  let length = length.ok_or(WireError::TooLong { size })?;
  packed[..HEAD].copy_from_slice(&length.to_be_bytes());
  Ok(packed)
}

pub(crate) async fn send(to: &mut (impl AsyncWrite + Unpin), packed: &[u8]) -> io::Result<()> {
  for piece in packed.chunks(PIECE) {
    to.write_all(piece).await?;
  }
  to.flush().await
}

/// Gives up on a side that has taken nothing at all for this long. One that is only slow gets all of it.
pub(crate) async fn send_while_taken(
  to: &mut (impl AsyncWrite + Unpin),
  packed: &[u8],
  patience: Duration,
) -> io::Result<()> {
  let mut rest = packed;
  while !rest.is_empty() {
    let taken = timeout(patience, to.write(&rest[..rest.len().min(PIECE)])).await??;
    if taken == 0 {
      return Err(io::ErrorKind::WriteZero.into());
    }
    rest = &rest[taken..];
  }
  timeout(patience, to.flush()).await?
}

/// After an error, or when this is dropped halfway, nothing more can be read from there.
pub(crate) async fn receive<M: DeserializeOwned>(from: &mut (impl AsyncRead + Unpin)) -> Result<(M, usize), WireError> {
  let message = take(from).await?;
  Ok((unpack(&message)?, HEAD + message.len()))
}

pub(crate) fn unpack<M: DeserializeOwned>(message: &[u8]) -> Result<M, WireError> {
  serde_json::from_slice(message).map_err(|error| WireError::NotUnderstood { place: error.column() })
}

/// As with [`receive`], nothing more can be read after an error.
pub(crate) async fn take(from: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>, WireError> {
  let mut length = [0; HEAD];
  from.read_exact(&mut length).await.map_err(|error| match error.kind() {
    io::ErrorKind::UnexpectedEof => WireError::Closed,
    _ => error.into(),
  })?;
  let size = u32::from_be_bytes(length) as usize;
  if size > LONGEST {
    return Err(WireError::TooLong { size });
  }
  // It grows with what arrives and not with what was announced.
  let mut message = Vec::new();
  from.take(size as u64).read_to_end(&mut message).await?;
  if message.len() < size {
    return Err(WireError::Closed);
  }
  Ok(message)
}

/// This, [`Wish`] and [`Fate`] stay as they are for ever: they are all that two versions understand of each other.
#[derive(Serialize, Deserialize)]
pub(crate) struct Hello {
  #[serde(rename = "simpleharness")]
  pub version: String,
  /// Only a runner says this, and then nothing more.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cannot_start: Option<String>,
  /// The same as a [`Told`], which only a window of the same version reads. Another one passes it over.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub told: Option<Value>,
}

impl Hello {
  pub fn new(version: &str) -> Self {
    Self {
      version: version.into(),
      cannot_start: None,
      told: None,
    }
  }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Wish {
  EndIfIdle,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fate {
  Ends,
  Works,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FromWindow<A> {
  Ask {
    id: u64,
    ask: A,
  },
  /// The weight of the news taken since it last said so.
  Took(usize),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FromRunner<R, N> {
  Reply { id: u64, reply: R },
  Unanswered { id: u64, why: Told },
  News(N),
}

pub fn is_newer(version: &str, than: &str) -> bool {
  let numbers = |version: &str| -> Vec<u64> { version.split('.').map_while(|number| number.parse().ok()).collect() };
  numbers(version) > numbers(than)
}

#[cfg(test)]
mod tests {
  use super::is_newer;

  #[test]
  fn runner_compares_versions_as_numbers() {
    assert!(is_newer("0.10.0", "0.9.3"));
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(!is_newer("0.9.3", "0.10.0"));
    assert!(!is_newer("0.9.3", "0.9.3"));
  }
}
