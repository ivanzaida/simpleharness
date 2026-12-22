//! What happens during a turn, the same for every agent.

use std::time::SystemTime;

pub use simpleharness_link::turn::{Ended, Failure, FailureKind, Step, Usage};

use crate::agent::AgentError;
use crate::process::ProcessError;

/// A turn is any number of steps and then exactly one end. [`crate::agent::start`] sees to that.
#[derive(Debug)]
pub enum Event {
  Step(Step),
  End(End),
}

#[derive(Debug)]
pub enum End {
  Done,
  Failed(AgentError),
  Stopped,
}

/// The end as it is saved and shown.
impl From<&End> for Ended {
  fn from(end: &End) -> Self {
    match end {
      End::Done => Self::Done,
      End::Stopped => Self::Stopped,
      End::Failed(error) => Self::Failed(error.into()),
    }
  }
}

/// In milliseconds, as a time is saved and shown.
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
      AgentError::SessionLost { .. } => FailureKind::SessionLost,
      AgentError::Process(_) | AgentError::Failed(_) => FailureKind::Other,
    };
    Self {
      kind,
      sentence: error.to_string(),
    }
  }
}
