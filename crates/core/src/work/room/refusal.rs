//! What could not be done, as the person reads it.

use simpleharness_link::messages::Refusal;

use crate::conversation::ChatError;
use crate::event::FailureKind;
pub(crate) use crate::event::sentence;
use crate::settings::SettingsError;

/// With nothing to offer but the sentence.
pub fn refused(sentence: impl Into<String>) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    sentence: sentence.into(),
  }
}

pub fn of_chat(error: ChatError) -> Refusal {
  refused(sentence(&error))
}

pub fn of_settings(error: SettingsError) -> Refusal {
  Refusal {
    kind: match &error {
      SettingsError::KeyGone { .. } => FailureKind::KeyRefused,
      _ => FailureKind::Other,
    },
    sentence: sentence(&error),
  }
}

pub fn fault() -> Refusal {
  refused("A fault in simpleharness kept this from being done. Try again; if it stays, start simpleharness again.")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn room_refuses_in_whole_sentences() {
    for (said, whole) in [
      ("this chat is no longer there", "This chat is no longer there."),
      ("There is no folder `a`.", "There is no folder `a`."),
      ("`a` is gone", "`a` is gone."),
      ("", "."),
    ] {
      assert_eq!(sentence(&said), whole);
    }
    assert!(
      fault()
        .sentence
        .ends_with("Try again; if it stays, start simpleharness again.")
    );
    let gone = SettingsError::KeyGone {
      agent: "DeepSeek".into(),
      account: "Main".into(),
    };
    let gone = of_settings(gone);
    assert_eq!(gone.kind, FailureKind::KeyRefused);
    assert!(
      gone
        .sentence
        .starts_with("The key of DeepSeek, Main, is no longer there")
    );
    assert!(gone.sentence.ends_with("Type it in again."));
  }
}
