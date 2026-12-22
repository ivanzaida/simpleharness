//! Why something was not done, as the window is told.

use std::fmt::Display;

use simpleharness_link::messages::Refusal;

use crate::agent::AgentError;
use crate::conversation::ChatError;
use crate::event::{Failure, FailureKind};
use crate::mcp::SignInError;
use crate::settings::SettingsError;

pub fn refused(kind: FailureKind, why: impl Display) -> Refusal {
  Refusal {
    kind,
    sentence: whole(why),
  }
}

/// For everything that the window has nothing to offer for.
pub fn other(why: impl Display) -> Refusal {
  refused(FailureKind::Other, why)
}

/// Our errors can stand behind a colon as well. As a sentence they begin with a capital and have an end.
pub fn whole(why: impl Display) -> String {
  let why = why.to_string();
  let mut letters = why.trim().chars();
  let first = letters.next().into_iter().flat_map(char::to_uppercase);
  let mut whole: String = first.chain(letters).collect();
  if !whole.ends_with(['.', '!', '?', '\u{2026}']) {
    whole.push('.');
  }
  whole
}

impl From<ChatError> for Refusal {
  fn from(error: ChatError) -> Self {
    other(error)
  }
}

impl From<SettingsError> for Refusal {
  fn from(error: SettingsError) -> Self {
    let kind = match &error {
      // The person can type it in again.
      SettingsError::KeyGone { .. } => FailureKind::KeyRefused,
      _ => FailureKind::Other,
    };
    refused(kind, error)
  }
}

impl From<AgentError> for Refusal {
  fn from(error: AgentError) -> Self {
    let Failure { kind, sentence } = (&error).into();
    refused(kind, sentence)
  }
}

impl From<SignInError> for Refusal {
  fn from(error: SignInError) -> Self {
    let kind = match &error {
      SignInError::Needed => FailureKind::SignedOut,
      SignInError::Failed(_) => FailureKind::Other,
    };
    refused(kind, error)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn runner_refuses_in_whole_sentences() {
    let gone = Refusal::from(ChatError::Gone);
    assert_eq!(gone.sentence, "This chat is no longer there.");
    let limit = AgentError::AtLimit {
      agent: "\u{dc}bung".into(),
      until: None,
    };
    let limit = Refusal::from(limit);
    assert_eq!(limit.sentence, "\u{dc}bung is at its limit.");
    assert_eq!(limit.kind, FailureKind::AtLimit { until: None });
    let key = SettingsError::KeyGone {
      agent: "DeepSeek".into(),
      account: "Main".into(),
    };
    assert_eq!(Refusal::from(key).kind, FailureKind::KeyRefused);
    let said = SettingsError::Refused("There is no such folder.".into());
    assert_eq!(Refusal::from(said).sentence, "There is no such folder.");
    assert_eq!(whole("  is it? "), "Is it?");
  }
}
