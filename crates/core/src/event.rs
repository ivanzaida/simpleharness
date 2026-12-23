//! What happens during a turn, the same for every agent.

use std::fmt::Display;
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

/// An error as a sentence of its own: some are the end of one, and some are whole already.
pub(crate) fn sentence(error: &impl Display) -> String {
  let said = error.to_string();
  let mut letters = said.chars();
  let first: String = letters.next().into_iter().flat_map(char::to_uppercase).collect();
  let end = if said.ends_with(['.', '!', '?']) { "" } else { "." };
  format!("{first}{}{end}", letters.as_str())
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
      sentence: sentence(error),
    }
  }
}
