use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::conversation::ChatError;
use crate::event::FailureKind;
use crate::settings::SettingsError;

pub fn refused(told: Told) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: told.whole(),
  }
}

pub fn of_chat(error: ChatError) -> Refusal {
  refused(error.told())
}

pub fn of_settings(error: SettingsError) -> Refusal {
  Refusal {
    kind: match &error {
      SettingsError::KeyGone { .. } => FailureKind::KeyRefused,
      _ => FailureKind::Other,
    },
    told: error.told().whole(),
  }
}

pub fn fault() -> Refusal {
  refused(told!("runner.kept_from_it"))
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
      assert_eq!(Told::said(said).whole().sentence, whole);
    }
    assert!(
      fault()
        .told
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
        .told
        .sentence
        .starts_with("The key of DeepSeek, Main, is no longer there")
    );
    assert!(gone.told.sentence.ends_with("Type it in again."));
  }
}
