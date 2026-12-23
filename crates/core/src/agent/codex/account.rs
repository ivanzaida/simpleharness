//! Who is signed in, without asking anybody but the program and its own file. Checked against Codex 0.164.0.

use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::{SIGNED_OUT, because};
use crate::agent::{AgentError, Standing};
use crate::process::Exit;

/// What `codex login status` says, as far as it matters here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
  Out,
  /// With a key, of which Codex shows the beginning and the end.
  Key(String),
  ChatGpt,
  /// With a token or through a company's cloud.
  Other,
}

impl Login {
  /// It says so on stderr, behind warnings.
  pub fn read(exit: &Exit) -> Result<Self, AgentError> {
    for line in exit.errors.lines().rev() {
      if let Some(key) = line.strip_prefix("API key configured - ") {
        return Ok(Self::Key(key.trim().into()));
      }
      match line.trim() {
        "Not logged in" => return Ok(Self::Out),
        "Logged in using ChatGPT" => return Ok(Self::ChatGpt),
        // The folder of an account that nobody has signed in to yet.
        line if line.contains("CODEX_HOME points to") && line.ends_with("does not exist") => return Ok(Self::Out),
        _ => {}
      }
    }
    match exit.code {
      // Codex ends like this only where it has found an account.
      Some(0) => Ok(Self::Other),
      _ => Err(AgentError::Failed(format!(
        "Codex did not say whether it is signed in{}",
        because(exit, None)
      ))),
    }
  }

  /// `home` is Codex's folder. Blocks.
  pub fn standing(self, home: Option<&Path>) -> Result<Standing, AgentError> {
    match self {
      Self::Out => Err(SIGNED_OUT),
      Self::Key(key) => Ok(Standing {
        name: Some(format!("API key {key}")),
        ..Standing::default()
      }),
      Self::ChatGpt => Ok(home.and_then(claimed).unwrap_or_default()),
      Self::Other => Ok(Standing::default()),
    }
  }
}

/// `auth.json`, but only what says who it is. The tokens that open the account are not even read into a field.
#[derive(Deserialize)]
struct Saved {
  tokens: Tokens,
}

#[derive(Deserialize)]
struct Tokens {
  id_token: String,
}

#[derive(Default, Deserialize)]
struct Claims {
  email: Option<String>,
  #[serde(rename = "https://api.openai.com/profile")]
  profile: Option<Profile>,
  #[serde(rename = "https://api.openai.com/auth")]
  auth: Option<Auth>,
}

#[derive(Deserialize)]
struct Profile {
  email: Option<String>,
}

#[derive(Deserialize)]
struct Auth {
  chatgpt_plan_type: Option<String>,
}

/// What stood in the account when Codex last renewed its token. `None` if it cannot be read, which costs only a name.
fn claimed(home: &Path) -> Option<Standing> {
  let saved: Saved = parsed(&std::fs::read(home.join("auth.json")).ok()?)?;
  let claims = saved.tokens.id_token.split('.').nth(1)?.trim_end_matches('=');
  let claims: Claims = parsed(&BASE64_URL_SAFE_NO_PAD.decode(claims).ok()?)?;
  Some(Standing {
    // It stands in one of two places, as Codex knows as well.
    name: claims.email.or_else(|| claims.profile?.email),
    plan: claims.auth.and_then(|auth| auth.chatgpt_plan_type).map(plan),
    version: None,
  })
}

/// Without the error, which could quote what it found.
fn parsed<T: DeserializeOwned>(json: &[u8]) -> Option<T> {
  serde_json::from_slice(json).ok()
}

/// As Codex shows them: the names of these cannot be told from their words, that of `edu_plus` can.
fn plan(word: String) -> String {
  let known = match word.as_str() {
    "prolite" => "Pro",
    "pro" => "Pro (More)",
    "promax" => "Pro (Max)",
    "hc" | "ent26" => "Enterprise",
    "enterprise_cbp_automation" => "Enterprise (Automation)",
    "enterprise_cbp_usage_based" => "Enterprise CBP Usage Based",
    "self_serve_business_prolite" => "Self Serve Business ProLite",
    "education" => "Edu",
    "sci" => "Academic Researchers",
    "sci_plus" => "Academic Researchers Plus",
    _ => {
      let words = word.split('_').map(|word| {
        let (first, rest) = word.split_at(word.chars().next().map_or(0, char::len_utf8));
        first.to_uppercase() + rest
      });
      return words.collect::<Vec<_>>().join(" ");
    }
  };
  known.into()
}
