//! What went wrong, as the window is told.

use simpleharness_link::messages::Refusal;

use super::room::refusal::{of_chat, of_settings};
pub use super::room::refusal::{refused, sentence};
use crate::agent::AgentError;
use crate::conversation::ChatError;
use crate::event::{Failure, FailureKind};
use crate::mcp::SignInError;
use crate::settings::SettingsError;
use crate::store::StoreError;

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
    refused(sentence(&error))
  }
}

impl From<AgentError> for Refusal {
  fn from(error: AgentError) -> Self {
    let Failure { kind, sentence: why } = (&error).into();
    let sentence = sentence(&why);
    Self { kind, sentence }
  }
}

impl From<SignInError> for Refusal {
  fn from(error: SignInError) -> Self {
    let kind = match &error {
      SignInError::Needed => FailureKind::SignedOut,
      SignInError::Failed(_) => FailureKind::Other,
    };
    let sentence = sentence(&error);
    Self { kind, sentence }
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
    let expected = Refusal {
      kind: FailureKind::AtLimit { until: None },
      sentence: "Codex is at its limit.".into(),
    };
    assert_eq!(Refusal::from(limit), expected);
    let signed_out = Refusal::from(SignInError::Needed);
    assert_eq!(signed_out.kind, FailureKind::SignedOut);
    assert_eq!(signed_out.sentence, "The server wants you to sign in.");
  }
}
