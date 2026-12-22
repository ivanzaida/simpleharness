//! Whole messages over any [`Way`](crate::runner::Way), for both sides: four bytes with the length, the highest first, and
//! then so many bytes of JSON.

use std::io;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

/// The longest message, in bytes.
pub const LONGEST: usize = 64 * MB;
const MB: usize = 1024 * 1024;
/// Bytes of the length.
pub(crate) const HEAD: usize = 4;
/// Windows keeps a whole write to a pipe in a memory of which it has little, so a long message goes in pieces.
const PIECE: usize = 64 * 1024;

/// None of them quotes the message: it can hold a key.
#[derive(Debug, thiserror::Error)]
pub enum WireError {
  #[error("a message of {} MB is too long, {} are the most", size.div_ceil(MB), LONGEST / MB)]
  TooLong { size: usize },
  #[error("a message cannot be written as JSON")]
  NotJson,
  #[error("a message is not understood from byte {place} on")]
  NotUnderstood { place: usize },
  #[error("it has closed the connection")]
  Closed,
  #[error(transparent)]
  Way(#[from] io::Error),
}

/// A message as it is sent. One that is too long ends here, and the connection stays as it is.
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

/// The same, but gives up on a side that has taken nothing at all for this long. One that is only slow gets all of it.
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

/// The next message, and its size as it was sent. After an error, or when this is dropped halfway, nothing more can be read from there.
pub(crate) async fn receive<M: DeserializeOwned>(from: &mut (impl AsyncRead + Unpin)) -> Result<(M, usize), WireError> {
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
  let message = serde_json::from_slice(&message).map_err(|error| WireError::NotUnderstood { place: error.column() })?;
  Ok((message, HEAD + size))
}

/// What each side says first. The window begins.
///
/// This, [`Wish`] and [`Fate`] stay as they are for ever: they are all that two versions understand of each other.
#[derive(Serialize, Deserialize)]
pub(crate) struct Hello {
  #[serde(rename = "simpleharness")]
  pub version: String,
  /// Only a runner says this, and then nothing more: why it cannot work, for the person.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cannot_start: Option<String>,
}

impl Hello {
  pub fn new(version: &str) -> Self {
    Self {
      version: version.into(),
      cannot_start: None,
    }
  }
}

/// What a window says to a runner that is older than itself.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Wish {
  EndIfIdle,
}

/// The runner's answer to it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fate {
  Ends,
  Works,
}

/// What a window says once the versions agree.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FromWindow<A> {
  Ask {
    id: u64,
    ask: A,
  },
  /// News of this weight were taken since it last said so. Without this the runner would only know what has arrived.
  Took(usize),
}

/// What a runner says once the versions agree.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FromRunner<R, N> {
  /// To the ask with this `id`.
  Reply {
    id: u64,
    reply: R,
  },
  /// There will be no reply to this one.
  Unanswered {
    id: u64,
    why: String,
  },
  News(N),
}

/// Whether the first of two versions is the higher one.
pub(crate) fn is_newer(version: &str, than: &str) -> bool {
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
