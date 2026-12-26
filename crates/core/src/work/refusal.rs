use simpleharness_link::messages::Refusal;

pub use super::room::refusal::refused;
use super::room::refusal::{of_chat, of_settings};
use crate::agent::AgentError;
use crate::conversation::ChatError;
use crate::event::{Failure, FailureKind};
use crate::mcp::SignInError;
use crate::settings::SettingsError;
use crate::store::StoreError;
use crate::worktrees::WorktreeError;

impl From<ChatError> for Refusal {
  fn from(error: ChatError) -> Self {
    of_chat(error)
  }
}

impl From<SettingsError> for Refusal {
  fn from(error: SettingsError) -> Self {
    of_settings(error)
  }
}

impl From<StoreError> for Refusal {
  fn from(error: StoreError) -> Self {
    refused(error.told())
  }
}

impl From<WorktreeError> for Refusal {
  fn from(error: WorktreeError) -> Self {
    refused(error.told())
  }
}

impl From<AgentError> for Refusal {
  fn from(error: AgentError) -> Self {
    let Failure { kind, told } = (&error).into();
    Self { kind, told }
  }
}

impl From<SignInError> for Refusal {
  fn from(error: SignInError) -> Self {
    let kind = match &error {
      SignInError::Needed => FailureKind::SignedOut,
      SignInError::Failed(_) => FailureKind::Other,
    };
    let told = error.told().whole();
    Self { kind, told }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn runner_says_what_the_person_can_do_about_an_agent() {
    let limit = AgentError::AtLimit {
      agent: "Codex".into(),
      model: None,
      until: None,
    };
    let limit = Refusal::from(limit);
    assert_eq!(limit.kind, FailureKind::AtLimit { until: None });
    assert_eq!(limit.told.sentence, "Codex is at its limit.");
    let signed_out = Refusal::from(SignInError::Needed);
    assert_eq!(signed_out.kind, FailureKind::SignedOut);
    assert_eq!(signed_out.told.sentence, "The server wants you to sign in.");
  }
}
