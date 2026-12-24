use std::time::SystemTime;

pub use simpleharness_link::turn::{Ended, Failure, FailureKind, Step, Usage};

use crate::agent::AgentError;
use crate::process::ProcessError;

#[derive(Debug)]
pub enum Event {
  Step(Step),
  /// The agent has got this one of [`crate::agent::Mail`].
  Took(u64),
  End(End),
}

#[derive(Debug)]
pub enum End {
  Done,
  Failed(AgentError),
  Stopped,
}

impl From<&End> for Ended {
  fn from(end: &End) -> Self {
    match end {
      End::Done => Self::Done,
      End::Stopped => Self::Stopped,
      End::Failed(error) => Self::Failed(error.into()),
    }
  }
}

/// In milliseconds.
pub(crate) fn since_1970(time: &SystemTime) -> Option<u64> {
  let since = time.duration_since(SystemTime::UNIX_EPOCH);
  Some(since.ok()?.as_millis() as u64)
}

impl From<&AgentError> for Failure {
  fn from(error: &AgentError) -> Self {
    let kind = match error {
      AgentError::Process(ProcessError::NotFound { .. }) => FailureKind::NotInstalled,
      AgentError::SignedOut { .. } => FailureKind::SignedOut,
      AgentError::KeyRefused { .. } => FailureKind::KeyRefused,
      AgentError::AtLimit { until, .. } => FailureKind::AtLimit {
        until: until.as_ref().and_then(since_1970),
      },
      AgentError::OutOfMoney { .. } => FailureKind::AtLimit { until: None },
      AgentError::SessionLost { .. } => FailureKind::SessionLost,
      AgentError::Process(_) | AgentError::Failed(_) => FailureKind::Other,
    };
    Self {
      kind,
      told: error.told().whole(),
    }
  }
}
