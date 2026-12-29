use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use simpleharness_link::told;

use super::{SIGNED_OUT, Why, why};
use crate::agent::{AgentError, Standing};
use crate::process::Exit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
  Out,
  /// Codex shows only the beginning and the end of it.
  Key(String),
  ChatGpt,
  Other,
}

impl Login {
  pub fn read(exit: &Exit) -> Result<Self, AgentError> {
    for line in exit.errors.lines().rev() {
      if let Some(key) = line.strip_prefix("API key configured - ") {
        return Ok(Self::Key(key.trim().into()));
      }
      match line.trim() {
        "Not logged in" => return Ok(Self::Out),
        "Logged in using ChatGPT" => return Ok(Self::ChatGpt),
        line if line.contains("CODEX_HOME points to") && line.ends_with("does not exist") => return Ok(Self::Out),
        _ => {}
      }
    }
    match exit.code {
      // Codex ends like this only where it has found an account.
      Some(0) => Ok(Self::Other),
      _ => Err(AgentError::Failed(match why(exit, None) {
        Why::Said(why) => told!("codex.unknown_account_because", why),
        Why::Code(code) => told!("codex.unknown_account_code", code),
        Why::Unknown => told!("codex.unknown_account"),
      })),
    }
  }

  /// Blocks.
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

#[derive(Deserialize)]
struct Saved {
  tokens: Tokens,
}

/// The tokens that open the account are not read on purpose, not even into a field.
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

/// As it was when Codex last renewed its token.
fn claimed(home: &Path) -> Option<Standing> {
  let saved: Saved = parsed(&std::fs::read(home.join("auth.json")).ok()?)?;
  let claims = saved.tokens.id_token.split('.').nth(1)?.trim_end_matches('=');
  let claims: Claims = parsed(&BASE64_URL_SAFE_NO_PAD.decode(claims).ok()?)?;
  Some(Standing {
    name: claims.email.or_else(|| claims.profile?.email),
    plan: claims.auth.and_then(|auth| auth.chatgpt_plan_type).map(plan),
    ..Standing::default()
  })
}

/// The error is left out, for it could quote what it found.
fn parsed<T: DeserializeOwned>(json: &[u8]) -> Option<T> {
  serde_json::from_slice(json).ok()
}

fn plan(word: String) -> String {
  let known = match word.as_str() {
    "prolite" => "Pro",
    "pro" => "Pro (More)",
    "promax" => "Pro (Max)",
    "hc" | "hc_consumption" | "ent26" | "law" | "finserv" => "Enterprise",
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
