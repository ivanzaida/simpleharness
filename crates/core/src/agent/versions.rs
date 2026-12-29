use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::Trial;
use simpleharness_link::settings::AgentKind;

const FORMAT: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
  format: u64,
  claude_code: OfAgent,
  codex: OfAgent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OfAgent {
  tried: Vec<String>,
  breaks: BTreeMap<String, String>,
}

impl Versions {
  /// `None` also for a list in a later format.
  pub fn read(json: &[u8]) -> Option<Self> {
    let versions: Self = serde_json::from_slice(json).ok()?;
    (versions.format == FORMAT).then_some(versions)
  }

  pub fn trial(&self, agent: &AgentKind, installed: &str) -> Option<Trial> {
    let of_agent = match agent {
      AgentKind::ClaudeCode { .. } => &self.claude_code,
      AgentKind::Codex { .. } => &self.codex,
      AgentKind::Api { .. } => return None,
    };
    let installed = Version::parse(installed).ok()?;
    let is_installed = |version: &str| Version::parse(version).is_ok_and(|version| version == installed);
    if let Some((_, what)) = of_agent.breaks.iter().find(|(version, _)| is_installed(version)) {
      return Some(Trial::Breaks(what.clone()));
    }
    // One that was left out between two others is not said to be new.
    let known = of_agent.tried.iter().chain(of_agent.breaks.keys());
    let newest = known.filter_map(|version| Version::parse(version).ok()).max()?;
    (installed > newest).then_some(Trial::NotTried)
  }
}

#[cfg(test)]
mod tests {
  use simpleharness_link::settings::deepseek;

  use super::*;

  const LIST: &str = r#"{
    "format": 1,
    "claude_code": {"tried": ["2.1.99", "2.1.312"], "breaks": {}},
    "codex": {"tried": ["0.164.0", "0.180.0"], "breaks": {"0.190.0": "Pictures don’t reach it.", "nonsense": "Nothing."}},
    "another": {"tried": []}
  }"#;

  #[test]
  fn versions_say_which_was_not_tried_and_what_breaks() {
    let versions = Versions::read(LIST.as_bytes()).unwrap();
    let claude = AgentKind::ClaudeCode { own_folder: false };
    let codex = AgentKind::Codex { own_folder: true };
    let breaks = || Some(Trial::Breaks("Pictures don’t reach it.".into()));
    for (agent, installed, says) in [
      (&claude, "2.1.312", None),
      (&claude, "2.1.200", None),
      (&claude, "2.1.313", Some(Trial::NotTried)),
      (&claude, "2.2.0", Some(Trial::NotTried)),
      (&claude, "10.0.0", Some(Trial::NotTried)),
      (&claude, "unknown", None),
      (&codex, "0.180.0", None),
      (&codex, "0.185.0", None),
      (&codex, "0.190.0", breaks()),
      (&codex, "0.190.0-alpha.1", None),
      (&codex, "0.190.1", Some(Trial::NotTried)),
      (&codex, "0.191.0-alpha.1", Some(Trial::NotTried)),
      (&deepseek(), "9.0.0", None),
    ] {
      assert_eq!(versions.trial(agent, installed), says, "{installed}");
    }
  }

  #[test]
  fn versions_are_read_only_in_the_format_that_is_known() {
    assert!(Versions::read(LIST.replace(": 1,", ": 2,").as_bytes()).is_none());
    assert!(Versions::read(b"404: Not Found").is_none());
    let empty = r#"{"format": 1, "claude_code": {"tried": [], "breaks": {}}, "codex": {"tried": [], "breaks": {}}}"#;
    let empty = Versions::read(empty.as_bytes()).unwrap();
    assert_eq!(empty.trial(&AgentKind::ClaudeCode { own_folder: false }, "2.2.0"), None);
  }
}
